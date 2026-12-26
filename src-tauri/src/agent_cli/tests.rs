use super::local::{bundled_claude, classify, command, dispatch, extract, Provider};
use super::process::{Output, STOPPED};
use super::Run;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn model_cache(home: &Path, entries: &[(&str, &str, bool)]) {
    let dir = home.join(".codex");
    fs::create_dir_all(&dir).unwrap();
    let rows: Vec<_> = entries
        .iter()
        .map(|(slug, visibility, supported)| {
            serde_json::json!({"slug": slug, "visibility": visibility, "supported_in_api": supported})
        })
        .collect();
    fs::write(
        dir.join("models_cache.json"),
        serde_json::json!({"models": rows}).to_string(),
    )
    .unwrap();
}

#[test]
fn picker_reads_distinct_visible_subscription_models_from_a_bounded_cache() {
    let home = tempfile::tempdir().unwrap();
    let models = || Provider::Codex.models(home.path());
    assert!(models().is_empty());
    model_cache(
        home.path(),
        &[
            ("gpt-fixture-a", "list", true),
            ("gpt-fixture-hidden", "hide", true),
            ("gpt-fixture-b", "list", true),
            ("gpt-fixture-a", "list", true),
            ("gpt-fixture-subscription", "list", false),
            ("--wrong-option", "list", true),
            ("gpt-fixture\nargument", "list", true),
        ],
    );
    assert_eq!(
        models(),
        ["gpt-fixture-a", "gpt-fixture-b", "gpt-fixture-subscription"]
    );
    assert_eq!(Provider::Opus.models(home.path()), ["opus"]);
    let cache = home.path().join(".codex/models_cache.json");
    let mut oversized = fs::read(&cache).unwrap();
    oversized.resize(8 * 1024 * 1024, b' ');
    fs::write(&cache, oversized).unwrap();
    assert!(models().is_empty());
    fs::write(cache, "{").unwrap();
    assert!(models().is_empty());
}

#[test]
fn status_ignores_account_details_and_distinguishes_subscription_login() {
    let status = |code: i32, stdout: &str, stderr: &str| Output {
        status: ExitStatus::from_raw(code << 8),
        stdout: stdout.as_bytes().into(),
        stderr: stderr.as_bytes().into(),
    };
    for (p, output, expected) in [
        (
            Provider::Codex,
            status(0, "", "Logged in using ChatGPT\n"),
            "ready",
        ),
        (
            Provider::Codex,
            status(1, "", "Not logged in"),
            "signed_out",
        ),
        (
            Provider::Codex,
            status(0, "", "Logged in using an API key - synthetic"),
            "signed_out",
        ),
        (
            Provider::Codex,
            status(0, "", "unexpected synthetic account metadata"),
            "unknown",
        ),
        (
            Provider::Opus,
            status(1, r#"{"loggedIn":false}"#, ""),
            "signed_out",
        ),
        (
            Provider::Opus,
            status(
                0,
                r#"{"loggedIn":true,"authMethod":"claude.ai","email":"fixture@example.test"}"#,
                "",
            ),
            "ready",
        ),
        (
            Provider::Opus,
            status(0, r#"{"loggedIn":true,"authMethod":"api_key"}"#, ""),
            "signed_out",
        ),
        (Provider::Opus, status(0, "{", ""), "unknown"),
    ] {
        assert_eq!(classify(p, &output), expected);
    }
}

#[test]
fn parses_only_completed_assistant_text() {
    let data = br#"{"type":"item.completed","item":{"type":"reasoning","text":"private fixture"}}
{"type":"item.completed","item":{"type":"agent_message","phase":"commentary","text":"wait"}}
{"type":"item.completed","item":{"type":"command_execution","aggregated_output":"fixture tool"}}
{"type":"item.completed","item":{"type":"agent_message","text":"final fixture"}}
{"type":"turn.completed","usage":{}}
"#;
    assert_eq!(extract(Provider::Codex, data), Ok("final fixture".into()));
    assert!(extract(
        Provider::Codex,
        &data[..data.iter().rposition(|&b| b == b'{').unwrap()]
    )
    .is_err());
    for data in [
        r#"{"type":"result","subtype":"error","result":"synthetic secret","is_error":true}"#,
        r#"{"type":"result","subtype":"success","result":"","is_error":false}"#,
        "malformed synthetic secret",
    ] {
        let err = extract(Provider::Opus, data.as_bytes()).unwrap_err();
        assert!(!err.contains("synthetic"));
    }
}

#[test]
fn versioned_bundle_discovery_prefers_latest_numeric_then_fixed() {
    let home = tempfile::tempdir().unwrap();
    assert!(bundled_claude(home.path()).is_none());
    let base = home.path().join("Library/Application Support/Claude");
    let install = |suffix: &str| {
        let path = base.join(suffix).join("claude.app/Contents/MacOS/claude");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        script(&path, "exit 1");
        path
    };
    install("claude-code/2.1.9/aaaa");
    let latest = install("claude-code/2.1.10/bbbb");
    install("claude-code/2.1.11/unsafe'component");
    assert_eq!(bundled_claude(home.path()), Some(latest));
    let fixed = install("claude-code-fixed/a");
    assert_eq!(bundled_claude(home.path()).as_ref(), Some(&fixed));
    let target = home.path().join("local binary's version");
    fs::rename(&fixed, &target).unwrap();
    std::os::unix::fs::symlink(target, &fixed).unwrap();
    assert_eq!(bundled_claude(home.path()), Some(fixed));
}

#[cfg(target_os = "macos")]
#[test]
fn cli_status_skips_external_auth_and_configuration_links_before_launch() {
    for (provider, relative) in [
        (Provider::Codex, ".codex"),
        (Provider::Codex, ".codex/auth.json"),
        (Provider::Codex, ".codex/config.toml"),
        (Provider::Opus, ".claude"),
        (Provider::Opus, ".claude/.credentials.json"),
        (Provider::Opus, ".claude/settings.json"),
        (Provider::Opus, ".claude.json"),
    ] {
        let home = tempfile::tempdir().unwrap();
        let cli = home.path().join("fixture");
        script(&cli, "touch started; exit 1");
        let link = home.path().join(relative);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("/Volumes/code-stack-fixture/absent", link).unwrap();
        let result = dispatch(
            &Run::default(),
            provider,
            home.path(),
            home.path(),
            &cli,
            None,
            "fixture",
            || panic!("a blocked status must stop before sending"),
        );
        assert_eq!(
            result.unwrap_err(),
            "The CLI sign-in or configuration files are inaccessible or on an external volume."
        );
        assert!(!home.path().join("started").exists(), "{relative}");
    }
}

#[test]
fn cli_status_and_reply_preserve_the_installed_alias_name() {
    let home = tempfile::tempdir().unwrap();
    let target = home.path().join("shared-shim");
    let alias = home.path().join("codex");
    script(
        &target,
        r#"printf '%s\n' "${0##*/}" >> invoked
case "$1" in
    login) echo 'Logged in using ChatGPT' ;;
    exec) cat > /dev/null
          echo '{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}'
          echo '{"type":"turn.completed"}' ;;
    *) exit 1 ;;
esac"#,
    );
    std::os::unix::fs::symlink(target, &alias).unwrap();
    let answer = dispatch(
        &Run::default(),
        Provider::Codex,
        home.path(),
        home.path(),
        &alias,
        None,
        "fixture",
        || Ok(()),
    );
    assert_eq!(answer, Ok("ok".into()));
    let invocations = fs::read_to_string(home.path().join("invoked")).unwrap();
    assert_eq!(invocations, "codex\ncodex\n");
}

#[test]
fn explicit_dispatch_uses_clean_environment_stdin_and_discussion_flags() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let path = home.path().join("fixture");
    script(
        &path,
        r#"
case "$*" in
    "login status") echo 'Logged in using ChatGPT' >&2; exit 0 ;;
    *"auth status --json") echo '{"loggedIn":true,"authMethod":"claude.ai"}'; exit 0 ;;
esac
printf '%s\n' "$@" > args
printf '%s' "$HOME" > home
pwd -P > workdir
/usr/bin/env > environment
/bin/cat > input
case "$1" in
    exec)
        echo '{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}'
        echo '{"type":"turn.completed"}' ;;
    -p)
        echo '{"type":"result","is_error":false,"subtype":"success","result":"ok"}' ;;
    *) exit 1 ;;
esac"#,
    );
    let prompt = "synthetic private draft\n; echo unexpected";
    model_cache(home.path(), &[("gpt-fixture", "list", false)]);
    for (p, model, required) in [
        (
            Provider::Codex,
            None,
            &[
                "--ephemeral",
                "--ignore-user-config",
                "--no-subagents",
                "--disable\nmulti_agent_v2",
                "approval_policy=\"never\"",
                "shell_tool",
                "unified_exec",
                "read-only",
                "mcp_servers={}",
            ][..],
        ),
        (
            Provider::Opus,
            None,
            &[
                "--model\nopus",
                "--no-session-persistence",
                "--safe-mode",
                "--strict-mcp-config",
                "--tools\n\n",
                "--permission-mode\ndontAsk",
            ][..],
        ),
        (Provider::Codex, Some("gpt-fixture"), &["read-only"][..]),
        (Provider::Opus, Some("opus"), &["--safe-mode"][..]),
    ] {
        assert_eq!(
            dispatch(
                &Run::default(),
                p,
                home.path(),
                cwd.path(),
                &path,
                model,
                prompt,
                || Ok(())
            ),
            Ok("ok".into())
        );
        let read = |name: &str| fs::read_to_string(cwd.path().join(name)).unwrap();
        assert_eq!(read("input"), prompt);
        assert_eq!(read("home"), home.path().to_str().unwrap());
        assert_eq!(
            Path::new(read("workdir").trim_end()),
            cwd.path().canonicalize().unwrap()
        );
        let args = read("args");
        let args_list: Vec<_> = args.lines().collect();
        let selected: Vec<_> = args_list
            .windows(2)
            .filter_map(|pair| (pair[0] == "--model").then_some(pair[1]))
            .collect();
        if p == Provider::Opus {
            assert_eq!(selected, ["opus"]);
        } else {
            assert_eq!(selected, model.into_iter().collect::<Vec<_>>());
            assert_eq!(args_list.last(), Some(&"-"));
        }
        assert!(!args.contains("synthetic"));
        assert!(required.iter().all(|arg| args.contains(*arg)));
        for line in read("environment").lines() {
            let key = line.split('=').next().unwrap();
            assert!(matches!(
                key,
                "HOME" | "PATH" | "LANG" | "DISABLE_AUTOUPDATER" | "PWD" | "SHLVL" | "_"
            ));
        }
    }
    script(
        &path,
        r#"case "$*" in *"auth status --json") echo '{"loggedIn":false}'; exit 1 ;; esac
touch attempted"#,
    );
    assert!(dispatch(
        &Run::default(),
        Provider::Opus,
        home.path(),
        cwd.path(),
        &path,
        None,
        prompt,
        || panic!("signed-out status must stop dispatch")
    )
    .is_err());
    assert!(!cwd.path().join("attempted").exists());
}

#[test]
fn dispatch_rechecks_the_current_inventory_and_rejects_foreign_models() {
    let home = tempfile::tempdir().unwrap();
    let cwd = tempfile::tempdir().unwrap();
    let path = home.path().join("fixture");
    script(
        &path,
        r#"case "$*" in
    "login status") echo 'Logged in using ChatGPT'; exit 0 ;;
    *"auth status --json") echo '{"loggedIn":true,"authMethod":"claude.ai"}'; exit 0 ;;
esac
touch attempted"#,
    );
    model_cache(home.path(), &[("gpt-fixture-old", "list", true)]);
    let selections = Provider::Codex.models(home.path());
    model_cache(home.path(), &[("gpt-fixture-current", "list", true)]);
    for (provider, id) in [
        (Provider::Codex, selections[0].as_str()),
        (Provider::Codex, "--wrong-option"),
        (Provider::Codex, "opus"),
        (Provider::Opus, "gpt-fixture-current"),
    ] {
        let error = dispatch(
            &Run::default(),
            provider,
            home.path(),
            cwd.path(),
            &path,
            Some(id),
            "fixture",
            || Ok(()),
        )
        .unwrap_err();
        assert!(error.contains("model"));
        assert!(!cwd.path().join("attempted").exists());
    }
}

#[test]
fn stalled_or_excessive_output_and_cli_failures_return_sanitized_errors() {
    let cwd = tempfile::tempdir().unwrap();
    let path = cwd.path().join("fixture");
    let run = Run::default();
    let invoke = |timeout| {
        run.execute(
            command(cwd.path(), cwd.path(), &path),
            b"",
            timeout,
            64,
            true,
        )
    };
    script(&path, "exec /bin/sleep 20");
    assert_eq!(
        invoke(Duration::from_millis(100)).err(),
        Some("The local CLI timed out.")
    );
    script(&path, "while :; do echo 'synthetic private data' >&2; done");
    assert_eq!(
        invoke(Duration::from_secs(3)).err(),
        Some("The local CLI output exceeded the limit.")
    );
    script(&path, "case \"$*\" in 'login status') echo 'Logged in using ChatGPT'; exit 0 ;; esac\necho 'synthetic private error' >&2; exit 2");
    let error = dispatch(
        &run,
        Provider::Codex,
        cwd.path(),
        cwd.path(),
        &path,
        None,
        "fixture",
        || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error, "The local CLI could not complete the request.");
}

#[test]
fn stop_terminates_a_running_process_group_even_with_blocked_stdin() {
    let cwd = tempfile::tempdir().unwrap();
    let path = cwd.path().join("fixture");
    script(
        &path,
        "( /bin/sleep 1; touch escaped ) &\ntouch started\nwait",
    );
    let run = Arc::new(Run::default());
    let worker = Arc::clone(&run);
    let cmd = command(cwd.path(), cwd.path(), &path);
    let handle = std::thread::spawn(move || {
        worker
            .execute(
                cmd,
                &vec![42; 1024 * 1024],
                Duration::from_secs(10),
                64,
                false,
            )
            .err()
    });
    let deadline = Instant::now() + Duration::from_secs(4);
    while !cwd.path().join("started").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(cwd.path().join("started").exists());
    run.cancel();
    assert_eq!(handle.join().unwrap(), Some(STOPPED));
    std::thread::sleep(Duration::from_millis(1100));
    assert!(!cwd.path().join("escaped").exists());
    let cmd = command(cwd.path(), cwd.path(), &path);
    assert_eq!(
        run.execute(cmd, &[], Duration::from_secs(1), 64, false)
            .err(),
        Some(STOPPED)
    );
}

#[test]
fn preflight_blocks_unverified_sign_in_changed_scope_and_cancellation() {
    let cwd = tempfile::tempdir().unwrap();
    let path = cwd.path().join("fixture");
    let status_file = cwd.path().join("status-response");
    let checked = cwd.path().join("checked");
    let attempted = cwd.path().join("attempted");
    script(
        &path,
        r#"
if [ "$*" = "login status" ]; then
    touch checked
    cat status-response
    exit 0
fi
touch attempted
"#,
    );
    let run = Run::default();
    fs::write(&status_file, "Unrecognized fixture status").unwrap();
    let denied = dispatch(
        &run,
        Provider::Codex,
        cwd.path(),
        cwd.path(),
        &path,
        None,
        "draft",
        || panic!("unknown auth must stop before scope verification"),
    );
    assert!(denied.unwrap_err().contains("Recheck"));
    assert!(checked.exists());
    assert!(!attempted.exists());

    fs::remove_file(&checked).unwrap();
    fs::write(&status_file, "Logged in using ChatGPT").unwrap();
    let denied = dispatch(
        &run,
        Provider::Codex,
        cwd.path(),
        cwd.path(),
        &path,
        None,
        "draft",
        || {
            assert!(checked.exists());
            Err("The active profile changed.".into())
        },
    );
    assert_eq!(denied.unwrap_err(), "The active profile changed.");
    assert!(!attempted.exists());

    let denied = dispatch(
        &run,
        Provider::Codex,
        cwd.path(),
        cwd.path(),
        &path,
        None,
        "draft",
        || {
            run.cancel();
            Ok(())
        },
    );
    assert_eq!(denied.unwrap_err(), STOPPED);
    assert!(!attempted.exists());
}
