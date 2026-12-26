use super::Run;
use std::fs::{self, DirBuilder};
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::MutexGuard;
use std::time::{Duration, Instant};

pub(super) const FAILED: &str = "The local CLI could not complete the request.";
pub(super) const STOPPED: &str = "The request was stopped.";
const TIMED_OUT: &str = "The local CLI timed out.";
const TOO_LARGE: &str = "The local CLI output exceeded the limit.";

pub(super) struct NeutralDirectory(PathBuf);

impl NeutralDirectory {
    pub(super) fn create() -> Result<Self, &'static str> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        for _ in 0..32 {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("code-stack-chat-{}-{n}", std::process::id());
            let path = Path::new("/tmp").join(name);
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(FAILED),
            }
        }
        Err(FAILED)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for NeutralDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

// Socket pairs keep all three parent endpoints nonblocking, so even a CLI that
// never reads stdin or leaves pipes open in a descendant cannot stall Stop.
fn pipe() -> Result<(UnixStream, Stdio), &'static str> {
    let (parent, child) = UnixStream::pair().map_err(|_| FAILED)?;
    parent.set_nonblocking(true).map_err(|_| FAILED)?;
    Ok((parent, Stdio::from(OwnedFd::from(child))))
}

fn read_pipe(
    stream: &mut Option<UnixStream>,
    bytes: &mut Vec<u8>,
    limit: usize,
) -> Result<(), &'static str> {
    let Some(input) = stream else { return Ok(()) };
    let mut chunk = [0; 16384];
    match input.read(&mut chunk) {
        Ok(0) => *stream = None,
        Ok(n) if n <= limit.saturating_sub(bytes.len()) => bytes.extend_from_slice(&chunk[..n]),
        Ok(_) => return Err(TOO_LARGE),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) => {}
        Err(_) => return Err(FAILED),
    }
    Ok(())
}

impl Run {
    fn slot(&self) -> MutexGuard<'_, Option<Child>> {
        self.child.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn kill_child(&self) {
        if let Some(child) = self.slot().as_mut() {
            // SAFETY: spawn assigns the child its own process group. The slot
            // holds its unreaped leader until try_wait and removal under lock.
            // POSIX kill(-pgid, SIGKILL) includes helpers holding our pipes.
            extern "C" {
                fn kill(pid: i32, sig: i32) -> i32;
            }
            unsafe { kill(-(child.id() as i32), 9) };
            let _ = child.kill();
        }
    }

    pub(super) fn execute(
        &self,
        mut command: Command,
        mut input: &[u8],
        timeout: Duration,
        limit: usize,
        read_stderr: bool,
    ) -> Result<Output, &'static str> {
        let (writer, stdin) = pipe()?;
        let (reader, stdout) = pipe()?;
        let (mut errors, stderr) = if read_stderr {
            let (reader, stderr) = pipe()?;
            (Some(reader), stderr)
        } else {
            (None, Stdio::null())
        };
        command
            .stdin(stdin)
            .stdout(stdout)
            .stderr(stderr)
            .process_group(0);
        {
            let mut slot = self.slot();
            if self.cancelled() {
                return Err(STOPPED);
            }
            if slot.is_some() {
                return Err(FAILED);
            }
            *slot = Some(command.spawn().map_err(|_| FAILED)?);
        }
        // Command retains its configured descriptors for subsequent spawns.
        drop(command);
        let mut writer = Some(writer);
        let mut reader = Some(reader);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let started = Instant::now();
        let result = (|| loop {
            if self.cancelled() {
                return Err(STOPPED);
            }
            if started.elapsed() >= timeout {
                return Err(TIMED_OUT);
            }
            if input.is_empty() {
                writer.take();
            } else if let Some(stream) = &mut writer {
                match stream.write(input) {
                    Ok(0) => return Err(FAILED),
                    Ok(n) => input = &input[n..],
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => return Err(FAILED),
                }
            }
            read_pipe(&mut reader, &mut out, limit)?;
            read_pipe(&mut errors, &mut err, limit)?;
            if reader.is_none() && errors.is_none() {
                let mut slot = self.slot();
                if let Some(status) = slot
                    .as_mut()
                    .ok_or(FAILED)?
                    .try_wait()
                    .map_err(|_| FAILED)?
                {
                    slot.take();
                    if self.cancelled() {
                        return Err(STOPPED);
                    }
                    if !input.is_empty() {
                        return Err(FAILED);
                    }
                    return Ok(Output {
                        status,
                        stdout: out,
                        stderr: err,
                    });
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        })();
        if result.is_err() {
            self.kill_child();
            if let Some(mut child) = self.slot().take() {
                let _ = child.wait();
            }
        }
        result
    }
}
