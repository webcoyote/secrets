//! What an untrusted store or example.env can't do, end to end, with a fake
//! `op` that serves a 1Password document from a file.

#![cfg(unix)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const FAKE_OP: &str = r##"#!/bin/bash
case "$1 $2" in
    "item get") cat "$OP_ITEM" ;;
    "item edit") cat > "$OP_ITEM" ;;
    *) exit 1 ;;
esac
"##;

/// A repo with EXAMPLE as its example.env, and a fake op.
struct Fixture {
    root: PathBuf,
    repo: PathBuf,
    env: Vec<(String, String)>,
}

impl Fixture {
    fn new(name: &str, example: &str) -> Self {
        let id = format!("{name}-{}", std::process::id());
        let root = std::env::temp_dir().join(format!("secrets-sec-{id}"));
        let _ = fs::remove_dir_all(&root);
        let (repo, bin, home) = (root.join("repo"), root.join("bin"), root.join("home"));
        for dir in [&repo, &bin, &home] {
            fs::create_dir_all(dir).unwrap();
        }
        let op = bin.join("op");
        fs::write(&op, FAKE_OP).unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&op, executable).unwrap();
        fs::write(repo.join("example.env"), example).unwrap();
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
            ("OP_ITEM", root.join("item.json").display().to_string()),
            ("MARKER", root.join("marker").display().to_string()),
            ("ONEPASSWORD_VAULT", "V".into()),
            ("ONEPASSWORD_DOCUMENT", "D".into()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        Fixture { root, repo, env }
    }

    /// The document, as 1Password would return it, with FIELDS (label,
    /// value) and TAGS.
    fn set_item(&self, fields: &[(&str, &str)], tags: &[&str]) {
        let fields: Vec<_> = fields
            .iter()
            .map(|(label, value)| {
                serde_json::json!({ "id": label, "label": label, "type": "CONCEALED", "value": value })
            })
            .collect();
        let item = serde_json::json!({ "id": "item1", "tags": tags, "fields": fields });
        fs::write(self.root.join("item.json"), item.to_string()).unwrap();
    }

    /// A file that commands in the tests try to create.
    fn marker(&self) -> PathBuf {
        self.root.join("marker")
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_secrets"))
            .args(args)
            .current_dir(&self.repo)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_field_label_cant_run_a_command() {
    let f = Fixture::new("label", "# A token\nTOKEN=\n");
    f.set_item(
        &[
            ("TOKEN", "v1"),
            ("A=1; touch \"$MARKER\"; export B", "x"),
            ("API key", "y"),
        ],
        &["op-doc"],
    );
    // Nothing loads, not even the valid settings
    for args in [
        &["-m", "doc", "env"][..],
        &["-m", "doc", "run", "--", "/usr/bin/env"],
    ] {
        let out = f.run(args, "");
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(text(&out.stdout).is_empty(), "{args:?}");
        let stderr = text(&out.stderr);
        assert!(stderr.contains("isn't a setting name"), "{stderr}");
        assert!(stderr.contains("\"API key\""), "{stderr}");
    }
    assert!(!f.marker().exists());

    let out = f.run(&["-m", "doc", "list"], "");
    assert!(text(&out.stdout).contains("\"API key\""));
    assert!(text(&out.stdout).contains("invalid"));

    // Once they're gone, the settings load
    f.set_item(&[("TOKEN", "v1")], &["op-doc"]);
    let out = f.run(&["-m", "doc", "env"], "");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "export TOKEN='v1'\n");
}
