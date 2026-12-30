//! secrets agent end to end, with a fake `op` that serves a 1Password
//! document from a file and logs each call, so no 1Password account is
//! needed.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

/// A repo using the document method, a fake op, and a private agent
/// directory. Stops the agent when dropped.
struct Fixture {
    root: PathBuf,
    repo: PathBuf,
    /// Short, for the socket path's length limit (104 bytes on macOS)
    runtime: PathBuf,
    env: Vec<(String, String)>,
}

const FAKE_OP: &str = r##"#!/bin/bash
echo "$*" >> "$OP_LOG"
case "$1 $2" in
    "signin "*)
        echo 'export OP_SESSION_test="tok"'
        echo "# This command is meant to be used with your shell's eval function."
        ;;
    "item get")
        echo "session=${OP_SESSION_test:-none}" >> "$OP_LOG"
        cat "$OP_ITEM"
        ;;
    "item edit")
        cat > "$OP_ITEM"
        ;;
    *)
        exit 1
        ;;
esac
"##;

impl Fixture {
    fn new(name: &str) -> Self {
        let id = format!("{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(format!("secrets-test-{id}"));
        let runtime = PathBuf::from(format!("/tmp/sa-{id}"));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&runtime);
        let (repo, bin, home) = (root.join("repo"), root.join("bin"), root.join("home"));
        for dir in [&repo, &bin, &home, &runtime] {
            fs::create_dir_all(dir).unwrap();
        }
        let op = bin.join("op");
        fs::write(&op, FAKE_OP).unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&op, executable).unwrap();
        fs::write(repo.join("example.env"), "# A token\nTOKEN=\n").unwrap();
        let git = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap();
        assert!(git.success());
        let path = format!("{}:/usr/bin:/bin:/usr/local/bin", bin.display());
        let env = [
            ("PATH", path),
            ("HOME", home.display().to_string()),
            ("XDG_RUNTIME_DIR", runtime.display().to_string()),
            ("OP_LOG", root.join("op.log").display().to_string()),
            ("OP_ITEM", root.join("item.json").display().to_string()),
            ("SECRETS_METHOD", "document".into()),
            ("ONEPASSWORD_VAULT", "V".into()),
            ("ONEPASSWORD_DOCUMENT", "D".into()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let fixture = Fixture {
            root,
            repo,
            runtime,
            env,
        };
        fixture.set_item("v1");
        fixture
    }

    /// The document's TOKEN, as 1Password would return it.
    fn set_item(&self, token: &str) {
        let item = serde_json::json!({
            "id": "item1",
            "tags": ["op-doc"],
            "fields": [{ "id": "TOKEN", "label": "TOKEN", "type": "CONCEALED", "value": token }],
        });
        fs::write(self.root.join("item.json"), item.to_string()).unwrap();
    }

    /// Run secrets ARGS with the fixture's environment plus EXTRA.
    fn run(&self, args: &[&str], extra: &[(&str, &str)], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_secrets"))
            .args(args)
            .current_dir(&self.repo)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .envs(extra.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    fn env_output(&self, extra: &[(&str, &str)]) -> String {
        let out = self.run(&["env"], extra, "");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn status(&self) -> String {
        let out = self.run(&["agent", "status"], &[], "");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    /// The op calls so far, one per line.
    fn op_log(&self) -> String {
        fs::read_to_string(self.root.join("op.log")).unwrap_or_default()
    }

    fn item_gets(&self) -> usize {
        self.op_log().matches("item get").count()
    }

    fn stamp(&self) -> Option<String> {
        fs::read_to_string(self.repo.join(".git/secrets_/changed")).ok()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.run(&["agent", "stop"], &[], "");
        let _ = fs::remove_dir_all(&self.root);
        let _ = fs::remove_dir_all(&self.runtime);
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..100 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn caches_until_set_changes_a_value() {
    let f = Fixture::new("always");
    let always = [("SECRETS_CACHE", "always")];

    assert!(f.env_output(&always).contains("export TOKEN='v1'"));
    assert_eq!(f.item_gets(), 1);
    assert!(f.status().contains("1 settings"), "{}", f.status());

    // A hit: 1Password isn't asked, even though its value changed
    f.set_item("v2");
    assert!(f.env_output(&always).contains("export TOKEN='v1'"));
    assert_eq!(f.item_gets(), 1);

    // Without SECRETS_CACHE, nothing changes: 1Password every time
    assert!(f.env_output(&[]).contains("export TOKEN='v2'"));
    assert_eq!(f.item_gets(), 2);

    // `set` drops the copy, so the next load fetches the new value
    let out = f.run(&["set", "TOKEN"], &always, "v3");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(f.env_output(&always).contains("export TOKEN='v3'"));

    let out = f.run(&["agent", "stop"], &[], "");
    assert!(String::from_utf8_lossy(&out.stdout).contains("Stopped"));
    assert!(f.status().contains("isn't running"));
}

#[test]
fn remote_signs_in_and_expires() {
    let f = Fixture::new("remote");
    let remote = [
        ("SECRETS_CACHE", "remote"),
        ("OP_BIOMETRIC_UNLOCK_ENABLED", "0"),
        ("SECRETS_CACHE_MAX", "2s"),
    ];

    // A miss signs in with the password, and only op gets the session
    let out = f.env_output(&remote);
    assert!(out.contains("export TOKEN='v1'"));
    assert!(!out.contains("OP_SESSION"));
    let log = f.op_log();
    assert!(log.starts_with("signin"), "{log}");
    assert!(log.contains("session=tok"), "{log}");

    // At the maximum, the copy goes and the stamp direnv watches changes
    let before = f.stamp();
    wait_for("the stamp to change", || f.stamp() != before);
    assert!(f.status().contains("Holding nothing") || f.status().contains("isn't running"));
    f.env_output(&remote);
    assert_eq!(f.item_gets(), 2);

    // Back where Touch ID works: the copy is dropped, and not used
    let local = [
        ("SECRETS_CACHE", "remote"),
        ("OP_BIOMETRIC_UNLOCK_ENABLED", "1"),
    ];
    f.env_output(&local);
    assert_eq!(f.item_gets(), 3);
    let status = f.status();
    assert!(
        status.contains("Holding nothing") || status.contains("isn't running"),
        "{status}"
    );
}

#[test]
fn idle_expiry_leaves_the_stamp_alone() {
    let f = Fixture::new("idle");
    let idle = [("SECRETS_CACHE", "always"), ("SECRETS_CACHE_IDLE", "1s")];
    f.env_output(&idle);
    let before = f.stamp();
    wait_for("the copy to expire", || {
        f.status().contains("Holding nothing")
    });
    assert_eq!(f.stamp(), before);
    f.env_output(&idle);
    assert_eq!(f.item_gets(), 2);
}

#[test]
fn bad_settings_are_errors() {
    let f = Fixture::new("bad");
    let out = f.run(&["env"], &[("SECRETS_CACHE", "on")], "");
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("SECRETS_CACHE"));
    let out = f.run(
        &["env"],
        &[("SECRETS_CACHE", "always"), ("SECRETS_CACHE_MAX", "2")],
        "",
    );
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(f.item_gets(), 0);
}

#[test]
fn file_method_is_never_cached() {
    let f = Fixture::new("file");
    let file = [("SECRETS_METHOD", "file"), ("SECRETS_CACHE", "always")];
    let out = f.run(&["import"], &file, "");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    f.env_output(&file);
    assert!(f.status().contains("isn't running"));
}

#[test]
fn remote_commands_sign_in_without_the_cache() {
    let f = Fixture::new("signin");
    let out = f.run(&["list"], &[("OP_BIOMETRIC_UNLOCK_ENABLED", "0")], "");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = f.op_log();
    assert!(log.starts_with("signin"), "{log}");
    assert!(log.contains("session=tok"), "{log}");
    assert!(f.status().contains("isn't running"));
}

#[test]
fn set_clears_every_protocols_agent() {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    let f = Fixture::new("protocols");
    let always = [("SECRETS_CACHE", "always")];
    f.env_output(&always);

    // Another protocol's agent, which records what it's asked
    let uid = fs::metadata(&f.root).unwrap().uid();
    let socket = f
        .runtime
        .join(format!("secrets-agent-{uid}"))
        .join("agent-v0.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    {
        let requests = Arc::clone(&requests);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                requests.lock().unwrap().push(line);
                (&stream).write_all(b"{\"ok\":true}\n").unwrap();
            }
        });
    }

    let out = f.run(&["set", "TOKEN"], &always, "v2");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let requests = requests.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|r| r.contains("\"op\":\"drop\"") && r.contains("1Password document D in V")),
        "{requests:?}"
    );
    // This protocol's agent dropped its copy too
    assert!(f.status().contains("Holding nothing"), "{}", f.status());
    fs::remove_file(&socket).unwrap();
}
