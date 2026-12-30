//! Method 1: a plain .env file inside .git (<git common dir>/secrets_/.env,
//! mode 600), read and written there directly. `git clean -fxd` can't
//! delete it, every worktree shares it, and git can't commit it. Nothing
//! makes ./.env; a plain one (which other tools would read in its place) is
//! refused until `import` moves it into place. SECRETS_LOCATION=home
//! keeps it in ~/.local/state/secrets in place of <git common
//! dir>/secrets_ (see Project::store_paths_in).

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::exit;
use crate::settings::{
    Location, Project, assigned_name, assigned_names, create_private_dir, private_options,
    set_private, sh_quote, source_values, write_private,
};
use crate::store::{Store, ValueSource, report_extra};

pub struct FileStore<'a> {
    pub project: &'a Project,
}

impl FileStore<'_> {
    /// The settings file (see Project::store_paths), its directory created
    /// if needed, with that directory's symbolic links resolved. The
    /// directory is made private (mode 700) even if it was there already,
    /// with other permissions.
    fn created_env_file(&self) -> Result<PathBuf> {
        let paths = self.project.store_paths()?;
        create_private_dir(&paths.dir)?;
        let dir = fs::canonicalize(&paths.dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                .with_context(|| format!("Can't make {} private", dir.display()))?;
        }
        let name = paths.env_file.file_name().context("no file name")?;
        Ok(dir.join(name))
    }

    /// Refuses when there's no settings file in the location
    /// $SECRETS_LOCATION chooses but there is one in the other: changing the
    /// location doesn't move settings, and starting over empty would hide
    /// them.
    fn check_left_behind(&self) -> Result<()> {
        let location = Location::from_env()?;
        let here = self.project.store_paths_in(location)?.env_file;
        if here.exists() {
            return Ok(());
        }
        let other = location.other();
        let there = self.project.store_paths_in(other)?.env_file;
        if !there.is_file() {
            return Ok(());
        }
        let dir = here.parent().context("no parent directory")?;
        Err(exit(
            1,
            format!(
                "This project's settings are in {}, but SECRETS_LOCATION={} keeps them in {}.\n\
                 Move them there:\n  mkdir -m 700 -p {} && mv {} {}\n\
                 or set SECRETS_LOCATION={} to keep them where they are.",
                there.display(),
                location.name(),
                here.display(),
                sh_quote(&dir.to_string_lossy()),
                sh_quote(&there.to_string_lossy()),
                sh_quote(&here.to_string_lossy()),
                other.name(),
            ),
        ))
    }

    /// The settings file (see Project::store_paths).
    /// Refuses when ./.env is anything but a link to it: other tools would
    /// read ./.env in its place.
    fn env_file(&self) -> Result<PathBuf> {
        self.check_left_behind()?;
        let env_file = self.project.store_paths()?.env_file;
        let dotenv = self.project.dotenv();
        let Ok(meta) = fs::symlink_metadata(&dotenv) else {
            return Ok(env_file);
        };
        let same = match (fs::canonicalize(&dotenv), fs::canonicalize(&env_file)) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if same {
            Ok(env_file)
        } else if meta.is_file() {
            Err(exit(
                1,
                format!(
                    "{} is a plain file: run `secrets import` to move it to {}",
                    dotenv.display(),
                    env_file.display()
                ),
            ))
        } else {
            Err(exit(
                1,
                format!(
                    "{} isn't {}: delete it",
                    dotenv.display(),
                    env_file.display()
                ),
            ))
        }
    }
}

impl Store for FileStore<'_> {
    fn label(&self) -> String {
        ".env".into()
    }

    fn watch_files(&self) -> Vec<PathBuf> {
        self.project
            .store_paths()
            .map(|p| vec![p.env_file])
            .unwrap_or_default()
    }

    /// Settings assigned in the settings file, with their values. No file:
    /// none.
    fn stored(&self) -> Result<Vec<(String, String)>> {
        let env_file = self.env_file()?;
        let Ok(text) = fs::read_to_string(&env_file) else {
            return Ok(Vec::new());
        };
        let names = assigned_names(&text);
        let mut values = source_values(&[&env_file], &names)?;
        Ok(names
            .into_iter()
            .map(|n| {
                let v = values.remove(&n).unwrap_or_default();
                (n, v)
            })
            .collect())
    }

    /// Replace NAME's line in the settings file, or append one.
    fn set(&self, name: &str, value: ValueSource) -> Result<()> {
        let target = self.env_file()?;
        if !target.is_file() {
            return Err(exit(1, "No .env: run `secrets import` first"));
        }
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
        self.check_left_behind()?;
        let example = &self.project.example;
        let dotenv = self.project.dotenv();
        let env_file = self.created_env_file()?;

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
        self.env_file()?; // a link to it is fine; anything else isn't
        if !env_file.is_file() {
            let mut f = private_options().open(&env_file)?;
            std::io::Write::write_all(&mut f, example.text().as_bytes())?;
            println!("Created {} from example.env.", env_file.display());
        }
        set_private(&env_file)?;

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
        let extra: Vec<String> = assigned_names(&text)
            .into_iter()
            .filter(|n| !example.has(n))
            .collect();
        report_extra(&extra, ".env has", false);
        Ok(())
    }
}

/// Write VALUE bare when the shell reads it back unchanged, else quoted.
/// A value with line breaks is written on one line, as $'...\n...': the
/// settings file is edited a line at a time, so a value spread over several
/// could have one of its lines taken for another setting's and replaced.
pub fn quote_value(value: &str) -> String {
    if value.chars().all(crate::settings::is_plain) {
        value.to_string()
    } else if value.contains(['\n', '\r']) {
        let mut out = String::from("$'");
        for c in value.chars() {
            match c {
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\'' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                c => out.push(c),
            }
        }
        out.push('\'');
        out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_and_continuation() {
        assert_eq!(quote_value("abc-123"), "abc-123");
        assert_eq!(quote_value(""), "");
        assert_eq!(quote_value("a b"), "'a b'");
        assert_eq!(quote_value("it's"), r"'it'\''s'");
        assert_eq!(quote_value("a\nB=1'\\\r\n"), r"$'a\nB=1\'\\\r\n'");
        assert!(continues_on_next_line("'abc"));
        assert!(continues_on_next_line("\""));
        assert!(!continues_on_next_line("'abc'"));
        assert!(!continues_on_next_line("abc"));
    }
}
