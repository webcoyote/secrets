//! Method 1: a plain .env file inside .git (<git common dir>/secrets_/.env,
//! mode 600), with ./.env a relative link to it. `git clean -fxd` can't
//! delete it, every worktree shares it, and git can't commit it.

use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};

use crate::exit;
use crate::settings::{
    Project, assigned_name, assigned_names, git, sh_quote, source_values, write_private,
};
use crate::store::{Store, ValueSource};

pub struct FileStore<'a> {
    pub project: &'a Project,
}

impl FileStore<'_> {
    /// <git common dir>/secrets_ (in a worktree .git is a file, hence the
    /// common dir), created if needed.
    fn secrets_dir(&self) -> Result<PathBuf> {
        let common = git(&[
            "-C",
            &self.project.top.to_string_lossy(),
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ])?;
        let dir = PathBuf::from(common).join("secrets_");
        if !dir.is_dir() {
            fs::create_dir_all(&dir)?;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(fs::canonicalize(dir)?)
    }
}

impl Store for FileStore<'_> {
    fn label(&self) -> String {
        ".env".into()
    }

    /// Settings assigned in ./.env, with their values. No .env: none.
    fn stored(&self) -> Result<Vec<(String, String)>> {
        let dotenv = self.project.dotenv();
        let Ok(text) = fs::read_to_string(&dotenv) else {
            return Ok(Vec::new());
        };
        let names = assigned_names(&text);
        let mut values = source_values(&[&dotenv], &names)?;
        Ok(names
            .into_iter()
            .map(|n| {
                let v = values.remove(&n).unwrap_or_default();
                (n, v)
            })
            .collect())
    }

    /// Replace NAME's line in the real file (never the link: that would
    /// turn ./.env into a plain copy), or append one.
    fn set(&self, name: &str, value: ValueSource) -> Result<()> {
        let dotenv = self.project.dotenv();
        if !dotenv.exists() {
            return Err(exit(1, "No .env: run `secrets import` first"));
        }
        let target = fs::canonicalize(&dotenv)?;
        let text = fs::read_to_string(&target)?;
        let mut lines: Vec<String> = text.lines().map(String::from).collect();
        let found = lines.iter().rposition(|l| assigned_name(l) == Some(name));
        if let Some(i) = found {
            let old = lines[i].split_once('=').map(|(_, v)| v).unwrap_or("");
            if continues_on_next_line(old) {
                return Err(exit(
                    1,
                    format!("{name}'s value in .env spans several lines: edit .env by hand"),
                ));
            }
        }

        let value = value()?;
        let assignment = format!("{name}={}", quote_value(&value));
        match found {
            Some(i) => {
                let export = if lines[i].starts_with("export") {
                    "export "
                } else {
                    ""
                };
                lines[i] = format!("{export}{assignment}");
            }
            None => lines.push(assignment),
        }
        let mut new = lines.join("\n");
        new.push('\n');
        write_private(&target, &new)
    }

    /// Create or update the settings file: see `setup` in README.md.
    fn import(&self, force: bool) -> Result<()> {
        if force {
            return Err(exit(
                2,
                "--force is for the 1Password methods: edit .env directly",
            ));
        }
        let example = &self.project.example;
        let root = fs::canonicalize(&self.project.top)?;
        let dotenv = root.join(".env");
        let env_file = self.secrets_dir()?.join(".env");

        // A plain ./.env made by hand is moved into place, never overwritten
        if let Ok(meta) = fs::symlink_metadata(&dotenv)
            && meta.is_file()
        {
            if !env_file.exists() {
                fs::rename(&dotenv, &env_file).context("Can't move .env")?;
                println!(
                    "Moved .env to {} (safe from git clean).",
                    env_file.display()
                );
            } else if fs::read(&dotenv)? == fs::read(&env_file)? {
                fs::remove_file(&dotenv)?; // same content is already stored
            } else {
                return Err(exit(
                    1,
                    format!(
                        "Both .env and {} exist and differ.\nMerge them into {}, delete .env, and run again.",
                        env_file.display(),
                        env_file.display()
                    ),
                ));
            }
        }
        if !env_file.is_file() {
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&env_file)?;
            std::io::Write::write_all(&mut f, example.text().as_bytes())?;
            println!("Created {} from example.env.", env_file.display());
        }
        fs::set_permissions(&env_file, fs::Permissions::from_mode(0o600))?;

        // (Re)link: fixes missing, broken, or absolute links. A relative link
        // keeps working when the repo moves.
        if fs::symlink_metadata(&dotenv).is_ok() {
            fs::remove_file(&dotenv)?;
        }
        std::os::unix::fs::symlink(relative(&env_file, &root), &dotenv)
            .context("Can't link .env")?;

        // Append settings that example.env has and the file lacks
        let mut text = fs::read_to_string(&env_file)?;
        let mut have = assigned_names(&text);
        let mut added = Vec::new();
        for line in example.text().lines() {
            if let Some(name) = crate::settings::line_name(line)
                && !have.iter().any(|h| h == name)
            {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(line);
                text.push('\n');
                have.push(name.to_string());
                added.push(name.to_string());
            }
        }
        if !added.is_empty() {
            write_private(&env_file, &text)?;
            println!("Added to .env from example.env: {}", added.join(" "));
        }

        // Settings with no value (NAME=, NAME="" or NAME=''). Names only.
        let empty: Vec<&str> = text
            .lines()
            .filter_map(|l| {
                let (name, v) = l.split_once('=')?;
                (crate::settings::is_name(name) && matches!(v, "" | "\"\"" | "''")).then_some(name)
            })
            .collect();
        if !empty.is_empty() {
            println!("⚠️  Fill in .env: {}", empty.join(" "));
        }
        Ok(())
    }
}

/// Write VALUE bare when the shell reads it back unchanged, else quoted.
fn quote_value(value: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./:@+,%=".contains(c);
    if value.chars().all(plain) {
        value.to_string()
    } else {
        sh_quote(value)
    }
}

/// Whether a quoted value opens on this line and closes on a later one.
fn continues_on_next_line(value: &str) -> bool {
    let v = value.trim_end();
    match v.chars().next() {
        Some(q @ ('\'' | '"')) => v.len() < 2 || !v.ends_with(q),
        _ => false,
    }
}

/// TARGET relative to BASE (both absolute and canonical).
fn relative(target: &Path, base: &Path) -> PathBuf {
    let t: Vec<Component> = target.components().collect();
    let b: Vec<Component> = base.components().collect();
    let common = t.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut path = PathBuf::new();
    for _ in common..b.len() {
        path.push("..");
    }
    for c in &t[common..] {
        path.push(c);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths() {
        assert_eq!(
            relative(Path::new("/r/.git/secrets_/.env"), Path::new("/r")),
            PathBuf::from(".git/secrets_/.env")
        );
        assert_eq!(
            relative(Path::new("/r/.git/secrets_/.env"), Path::new("/r/wt/a")),
            PathBuf::from("../../.git/secrets_/.env")
        );
    }

    #[test]
    fn quoting_and_continuation() {
        assert_eq!(quote_value("abc-123"), "abc-123");
        assert_eq!(quote_value(""), "");
        assert_eq!(quote_value("a b"), "'a b'");
        assert!(continues_on_next_line("'abc"));
        assert!(continues_on_next_line("\""));
        assert!(!continues_on_next_line("'abc'"));
        assert!(!continues_on_next_line("abc"));
    }
}
