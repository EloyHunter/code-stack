//! Local CLI sign-ins for Code Stack chat. No prompts or provider output are logged.
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(unix)]
mod local;
#[cfg(unix)]
mod models;
#[cfg(unix)]
mod process;
#[cfg(all(test, unix))]
mod tests;

#[derive(Serialize)]
pub struct Agent {
    pub id: String,
    pub state: String,
    pub hint: String,
    pub login: String,
    pub models: Vec<String>,
}

#[derive(Default)]
pub struct Run {
    stopped: AtomicBool,
    #[cfg(unix)]
    child: std::sync::Mutex<Option<std::process::Child>>,
}

#[derive(Clone, Copy)]
pub(crate) enum Target {
    New,
    Fork(uuid::Uuid),
}

impl Run {
    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        self.kill_child();
    }

    pub fn cancelled(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub fn reply(
        &self,
        agent: &str,
        model: Option<&str>,
        prompt: &str,
        verify: impl FnOnce() -> Result<Target, String>,
    ) -> Result<String, String> {
        #[cfg(unix)]
        {
            local::reply(self, agent, model, prompt, verify)
        }
        #[cfg(not(unix))]
        {
            let _ = (agent, model, prompt, verify);
            Err("Local CLI chat is unavailable on this platform.".into())
        }
    }
}

pub fn agents() -> Vec<Agent> {
    #[cfg(unix)]
    {
        local::agents()
    }
    #[cfg(not(unix))]
    {
        ["codex", "opus"]
            .into_iter()
            .map(|id| Agent {
                id: id.into(),
                state: "missing".into(),
                hint: "Local CLI chat is unavailable on this platform.".into(),
                login: String::new(),
                models: Vec::new(),
            })
            .collect()
    }
}
