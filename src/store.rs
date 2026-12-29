//! What every method provides, and the `op` (1Password CLI) runner the
//! 1Password methods share.

use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Result, bail};

use crate::exit;

/// Reads the value to store. Called only once the store is ready for it, so
/// nobody types a secret that can't be saved.
pub type ValueSource<'a> = &'a mut dyn FnMut() -> Result<String>;

pub trait Store {
    /// Where the settings live, for messages.
    fn label(&self) -> String;
    /// Every setting stored, in order, with its value.
    fn stored(&self) -> Result<Vec<(String, String)>>;
    /// Store NAME's value, creating the setting if needed.
    fn set(&self, name: &str, value: ValueSource) -> Result<()>;
    /// Create the store from example.env and .env, or add new settings.
    fn import(&self, force: bool) -> Result<()>;
    /// example.env with op:// references in place of values.
    fn refs(&self) -> Result<String> {
        Err(exit(
            2,
            format!(
                "--refs needs a 1Password document; {} has no op:// references",
                self.label()
            ),
        ))
    }
    /// Files that hold the values, for direnv to watch.
    fn watch_files(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    /// Whether `set` accepts names that example.env doesn't list.
    fn allows_new_names(&self) -> bool {
        false
    }
}

/// Run `op ARGS`, piping INPUT (JSON, which may hold secrets) to its stdin;
/// return its stdout. Secrets never go in ARGS, where `ps` would show them.
/// QUIET hides op's error messages, for calls that are allowed to fail.
pub fn op(args: &[&str], input: Option<&[u8]>, quiet: bool) -> Result<Vec<u8>> {
    let mut child = Command::new("op")
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .stdout(Stdio::piped())
        .stderr(if quiet {
            Stdio::null()
        } else {
            Stdio::inherit()
        })
        .spawn()
        .map_err(spawn_error)?;
    if let Some(input) = input {
        let mut stdin = child.stdin.take().expect("piped");
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!(
            "op {} failed",
            args.iter().take(3).copied().collect::<Vec<_>>().join(" ")
        );
    }
    Ok(out.stdout)
}

fn spawn_error(e: std::io::Error) -> anyhow::Error {
    match e.kind() {
        std::io::ErrorKind::NotFound => exit(1, "op (1Password CLI) required"),
        _ => e.into(),
    }
}

/// Run `op ARGS`, keeping its error messages: Ok(stdout), or Err(stderr) if
/// it fails, for callers that may explain the failure better than op.
pub fn op_or_stderr(args: &[&str]) -> Result<std::result::Result<Vec<u8>, Vec<u8>>> {
    let out = Command::new("op")
        .args(args)
        .stdin(Stdio::inherit())
        .output()
        .map_err(spawn_error)?;
    Ok(if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(out.stderr)
    })
}

/// `op ARGS` output parsed as JSON.
pub fn op_json(args: &[&str], quiet: bool) -> Result<serde_json::Value> {
    Ok(serde_json::from_slice(&op(args, None, quiet)?)?)
}

/// Report what `import` did.
pub fn report_import(added: &[String], overwrote: &[String], kept: &[String], force: bool) {
    println!(
        "Added: {}",
        if added.is_empty() {
            "none".into()
        } else {
            added.join(" ")
        }
    );
    if !overwrote.is_empty() {
        println!("Overwrote from .env: {}", overwrote.join(" "));
    }
    if !kept.is_empty() {
        let why = if force {
            "not in .env"
        } else {
            "--force overwrites"
        };
        println!("Kept (already in 1Password; {why}): {}", kept.join(" "));
    }
}

/// Settings with their values, in order.
pub type Values = Vec<(String, String)>;

/// What `import` copies to 1Password: example.env's settings, with their
/// defaults, then .env's values when there is one. With EXTRA, also the
/// settings .env assigns that example.env doesn't list, after the others.
pub struct Import {
    /// Settings with their values, in order.
    pub values: Values,
    /// Names `--force` may overwrite: those .env assigns, never ones that
    /// only have a default.
    pub overwrite: Vec<String>,
    /// Names .env assigns that example.env doesn't list.
    pub extra: Vec<String>,
}

pub fn import_values(
    project: &crate::settings::Project,
    force: bool,
    extra: bool,
) -> Result<Import> {
    let mut names = project.example.names();
    if names.is_empty() {
        return Err(exit(
            1,
            format!("No settings in {}", project.example.path.display()),
        ));
    }
    let dotenv = project.dotenv();
    let (mut values, overwrite, extras) = if dotenv.exists() {
        let text = std::fs::read_to_string(&dotenv)?;
        let assigned = crate::settings::assigned_names(&text);
        let extras: Vec<String> = assigned
            .iter()
            .filter(|n| !project.example.has(n))
            .cloned()
            .collect();
        if extra {
            names.extend(extras.iter().cloned());
        }
        let overwrite = if force { assigned } else { Vec::new() };
        (
            crate::settings::source_values(&[&project.example.path, &dotenv], &names)?,
            overwrite,
            extras,
        )
    } else {
        eprintln!("No .env: using the defaults in example.env");
        (
            crate::settings::source_values(&[&project.example.path], &names)?,
            Vec::new(),
            Vec::new(),
        )
    };
    let values = names
        .into_iter()
        .map(|n| {
            let v = values.remove(&n).unwrap_or_default();
            (n, v)
        })
        .collect();
    Ok(Import {
        values,
        overwrite,
        extra: extras,
    })
}

/// Warn about EXTRA, the settings .env has that example.env doesn't list.
/// WHAT says what `import` did with them; RERUN, that it must run again
/// once example.env lists them.
pub fn report_extra(extra: &[String], what: &str, rerun: bool) {
    if extra.is_empty() {
        return;
    }
    let names = extra.join(" ");
    let names = if use_color() {
        format!("\x1b[33m{names}\x1b[0m")
    } else {
        names
    };
    println!("⚠️  {what} settings that example.env doesn't list: {names}");
    println!(
        "   Add each one to example.env, with a comment saying what it's for.{}",
        if rerun { " Then import again." } else { "" }
    );
}

/// Whether to color output: stdout is a terminal and NO_COLOR is unset
/// (https://no-color.org).
fn use_color() -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}

/// report_extra for the 1Password methods: IMPORTED says whether `import`
/// copied the settings anyway.
pub fn report_extra_import(extra: &[String], imported: bool) {
    if imported {
        report_extra(extra, "Imported", false);
    } else {
        report_extra(extra, "Skipped", true);
    }
}
