//! example.env and .env: setting names, explanations and values.
//!
//! .env, your own file, is read the way .envrc reads it: bash sources it,
//! so quoting and `$VAR` expansion behave exactly as they do in your shell.
//! example.env, which comes with the repo, is never run: see Example.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::exit;

/// A setting name: a letter or underscore, then letters, digits, underscores.
pub fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// NAME of a `NAME=...` line, as example.env writes them.
pub fn line_name(line: &str) -> Option<&str> {
    let (name, _) = line.split_once('=')?;
    is_name(name).then_some(name)
}

/// NAME of a `NAME=...` or `export NAME=...` line, as .env may write them.
pub fn assigned_name(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("export")
        .filter(|r| r.starts_with([' ', '\t']))
        .map(str::trim_start)
        .unwrap_or(line);
    line_name(rest)
}

/// Names assigned in TEXT, in file order, without repeats.
pub fn assigned_names(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    text.lines()
        .filter_map(assigned_name)
        .filter(|n| seen.insert(*n))
        .map(String::from)
        .collect()
}

/// Shell-quote VALUE in single quotes, like jq's @sh.
pub fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Whether C needs no quotes in a shell assignment.
pub fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-./:@+,%=".contains(c)
}

/// The value TEXT gives a setting in example.env, where VAR gives a
/// variable's value. Only what a shell reads as one literal word is allowed:
///
///   plain text    letters, digits and _-./:@+,%=
///   '...'         anything but '
///   "..."         anything but " ` \ and $ other than a reference
///   $NAME ${NAME} the variable's value, outside quotes or in "..."
///
/// and after a space, a `# comment`. Everything else is an error (Err says
/// what): command substitution, `${NAME:-...}`, backslashes, a space that
/// would start a command, `~`. So bash gives the same value when it sources
/// the line, and neither it nor this runs anything.
fn default_value(text: &str, var: &dyn Fn(&str) -> String) -> std::result::Result<String, String> {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next() {
                    Some('\'') => break,
                    Some(c) => out.push(c),
                    None => return Err("a ' without its closing '".into()),
                }
            },
            '"' => loop {
                match chars.next() {
                    Some('"') => break,
                    Some('$') => out.push_str(&var(&reference(&mut chars)?)),
                    Some(c @ ('`' | '\\')) => return Err(format!("{c} inside \"...\"")),
                    Some(c) => out.push(c),
                    None => return Err("a \" without its closing \"".into()),
                }
            },
            '$' => out.push_str(&var(&reference(&mut chars)?)),
            ' ' | '\t' => {
                let rest: String = chars.collect();
                let rest = rest.trim_start();
                if rest.is_empty() || rest.starts_with('#') {
                    break;
                }
                return Err("a space outside quotes".into());
            }
            c if is_plain(c) || (!c.is_ascii() && c.is_alphanumeric()) => out.push(c),
            c => return Err(format!("{c} outside quotes")),
        }
    }
    Ok(out)
}

/// The NAME of a `$NAME` or `${NAME}` reference, after its `$`.
fn reference(
    chars: &mut std::iter::Peekable<std::str::Chars>,
) -> std::result::Result<String, String> {
    let mut name = String::new();
    let braces = chars.next_if_eq(&'{').is_some();
    while let Some(c) = chars.next_if(|c| *c == '_' || c.is_ascii_alphanumeric()) {
        name.push(c);
    }
    if !is_name(&name) || (braces && chars.next() != Some('}')) {
        return Err("a $ that isn't $NAME or ${NAME}".into());
    }
    Ok(name)
}

/// The committed list of settings, each explained by the comment above it.
///
/// example.env comes from the repo, so from anyone who can change it: a
/// pull request, a branch you check out. `secrets` reads it itself and never
/// has a shell run it, and refuses a file that isn't only comments, blank
/// lines and `NAME=VALUE` lines whose values a shell would read the same way
/// (see default_value). The file method copies its lines into the settings
/// file, which bash does source: the same check keeps those safe.
pub struct Example {
    pub path: PathBuf,
    text: String,
    /// Each setting's default value, in file order; a repeated name's last
    defaults: Vec<(String, String)>,
}

impl Example {
    pub fn load(path: PathBuf) -> Result<Self> {
        let text = fs::read_to_string(&path)
            .map_err(|e| exit(1, format!("Can't read {}: {e}", path.display())))?;
        Self::parse(path, text, &|name| std::env::var(name).ok())
    }

    /// ENV gives the value of an environment variable, for `$NAME` in a
    /// value that names no setting.
    fn parse(path: PathBuf, text: String, env: &dyn Fn(&str) -> Option<String>) -> Result<Self> {
        let names: HashSet<&str> = text.lines().filter_map(line_name).collect();
        let mut defaults: Vec<(String, String)> = Vec::new();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let value = match line.split_once('=') {
                Some((name, value)) if is_name(name) => {
                    // As in a shell: a setting above, else (unless it's a
                    // setting below, not yet set) the environment
                    let var = |n: &str| match defaults.iter().rfind(|(d, _)| d == n) {
                        Some((_, v)) => v.clone(),
                        None if names.contains(n) => String::new(),
                        None => env(n).unwrap_or_default(),
                    };
                    default_value(value, &var).map(|v| (name.to_string(), v))
                }
                _ => Err("not a comment or a NAME=VALUE line".to_string()),
            };
            match value {
                Ok((name, value)) => {
                    defaults.retain(|(d, _)| *d != name);
                    defaults.push((name, value));
                }
                Err(why) => {
                    return Err(exit(
                        1,
                        format!(
                            "{} line {}: {why}\n\
                             A line is a comment, blank, or NAME=VALUE. secrets reads the file itself and\n\
                             never runs it, so a value is plain text, '...' or \"...\", and may use $NAME\n\
                             or ${{NAME}}: no commands, no other shell syntax.",
                            path.display(),
                            i + 1
                        ),
                    ));
                }
            }
        }
        Ok(Self {
            path,
            text,
            defaults,
        })
    }

    /// Each setting's default value.
    pub fn defaults(&self) -> HashMap<String, String> {
        self.defaults.iter().cloned().collect()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Setting names, in file order. Commented-out settings are skipped.
    pub fn names(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.text
            .lines()
            .filter_map(line_name)
            .filter(|n| seen.insert(*n))
            .map(String::from)
            .collect()
    }

    pub fn has(&self, name: &str) -> bool {
        self.text.lines().filter_map(line_name).any(|n| n == name)
    }

    /// The comment that explains NAME, without the `# `. A comment covers
    /// the settings below it, up to the next blank line or comment.
    pub fn comment(&self, name: &str) -> String {
        #[derive(PartialEq)]
        enum Prev {
            Other,
            Comment,
            Setting,
        }
        let mut buf = String::new();
        let mut prev = Prev::Other;
        for line in self.text.lines() {
            if let Some(rest) = line.strip_prefix('#') {
                if prev == Prev::Setting {
                    buf.clear();
                }
                buf.push_str(rest.strip_prefix(' ').unwrap_or(rest));
                buf.push('\n');
                prev = Prev::Comment;
            } else if line.trim().is_empty() {
                buf.clear();
                prev = Prev::Other;
            } else if let Some(n) = line_name(line) {
                if n == name {
                    return buf;
                }
                prev = Prev::Setting;
            } else {
                buf.clear();
                prev = Prev::Other;
            }
        }
        String::new()
    }

    /// First line of NAME's explanation.
    pub fn summary(&self, name: &str) -> String {
        self.comment(name).lines().next().unwrap_or("").to_string()
    }
}

/// The project this runs in: the directory with example.env, the nearest
/// one from the current directory up to the top of the git repo. A repo may
/// hold several projects, in subdirectories.
pub struct Project {
    /// The project's directory
    pub top: PathBuf,
    /// The repo's top directory
    pub repo: PathBuf,
    /// The project's directory relative to the repo's top: empty at the top
    pub rel: PathBuf,
    pub example: Example,
}

impl Project {
    pub fn find() -> Result<Self> {
        let repo = git(&["rev-parse", "--show-toplevel"])
            .map_err(|_| exit(1, "Run inside the git repo"))?;
        let repo = fs::canonicalize(&repo)?;
        let cwd = fs::canonicalize(std::env::current_dir()?)?;
        let top = cwd
            .ancestors()
            .take_while(|dir| dir.starts_with(&repo))
            .find(|dir| dir.join("example.env").exists())
            .map(Path::to_path_buf);
        let Some(top) = top else {
            let place = if cwd == repo {
                format!("{}", repo.display())
            } else {
                format!("{}, or a directory above it in the repo", cwd.display())
            };
            return Err(exit(
                1,
                format!(
                    "No example.env in {place}.\n\
                     Create it first, listing each setting as a NAME= line below a comment that\n\
                     explains it. Then run `secrets import`."
                ),
            ));
        };
        let rel = top.strip_prefix(&repo)?.to_path_buf();
        let example = Example::load(top.join("example.env"))?;
        Ok(Self {
            top,
            repo,
            rel,
            example,
        })
    }

    /// The name of the project's document or Environment when none is given:
    /// the repo's directory name, then for a project in a subdirectory, its
    /// path in the repo, joined with `-` (myrepo-web-api).
    pub fn default_name(&self) -> String {
        let mut parts: Vec<String> = self
            .repo
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .into_iter()
            .collect();
        parts.extend(self.rel.iter().map(|c| c.to_string_lossy().into_owned()));
        if parts.is_empty() {
            "settings".into()
        } else {
            parts.join("-")
        }
    }

    /// ./.env: the file (method 1) or the values `import` copies to 1Password.
    pub fn dotenv(&self) -> PathBuf {
        self.top.join(".env")
    }

    /// Where the file method's settings live, and the stamp direnv watches,
    /// in the location $SECRETS_LOCATION chooses. Not created here.
    pub fn store_paths(&self) -> Result<StorePaths> {
        self.store_paths_in(Location::from_env()?)
    }

    /// Where the file method's settings live in LOCATION:
    ///
    /// git: <git common dir>/secrets_/<project dir in the repo>/.env and
    /// .../changed. In a worktree .git is a file, hence the common dir.
    ///
    /// home: <state dir>/<name>-<hash>.env and .changed, where the state dir
    /// is $XDG_STATE_HOME/secrets (default ~/.local/state/secrets). One
    /// directory serves every repo; files are named for the main repo (the
    /// common dir's parent), so its worktrees share them. NAME is the repo's
    /// directory name, then the project's directory in the repo, joined with
    /// `-`; HASH is the first 32 hex digits of the SHA-256 of the project's
    /// path in the main repo.
    pub fn store_paths_in(&self, location: Location) -> Result<StorePaths> {
        if location == Location::Git {
            let dir = self.git_common_dir()?.join("secrets_").join(&self.rel);
            return Ok(StorePaths {
                env_file: dir.join(".env"),
                stamp: dir.join("changed"),
                dir,
            });
        }
        let dir = state_dir()?;
        let base = self.file_name()?;
        Ok(StorePaths {
            env_file: dir.join(format!("{base}.env")),
            stamp: dir.join(format!("{base}.changed")),
            dir,
        })
    }

    fn git_common_dir(&self) -> Result<PathBuf> {
        Ok(PathBuf::from(git(&[
            "-C",
            &self.top.to_string_lossy(),
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ])?))
    }

    /// NAME-HASH: the name of this project's files outside the repo, unique
    /// to the project and shared by the main repo's worktrees (see
    /// store_paths_in). `secrets location --name` prints it, for scripts that
    /// keep their own files per project, such as a cache.
    pub fn file_name(&self) -> Result<String> {
        let common = self.git_common_dir()?;
        let main_repo = common.parent().context("git common dir has no parent")?;
        let mut project = main_repo.to_string_lossy().into_owned();
        let mut name: Vec<String> = main_repo
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .into_iter()
            .collect();
        for part in self.rel.iter() {
            let part = part.to_string_lossy();
            project = format!("{project}/{part}");
            name.push(part.into_owned());
        }
        let hash: String = Sha256::digest(project.as_bytes())
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(format!("{}-{hash}", name.join("-")))
    }

    /// A file `set` and `import` rewrite after changing a setting, so direnv
    /// (watching it: `secrets env --direnv`) reloads. 1Password has no file
    /// to watch. Holds no secrets.
    pub fn stamp(&self) -> Result<PathBuf> {
        Ok(self.store_paths()?.stamp)
    }

    pub fn touch_stamp(&self) -> Result<()> {
        let stamp = self.stamp()?;
        create_private_dir(stamp.parent().context("no parent directory")?)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        fs::write(&stamp, format!("{now}\n"))
            .with_context(|| format!("Can't write {}", stamp.display()))
    }
}

/// Where the file method keeps its settings: $SECRETS_LOCATION, `git` (the
/// default, also when empty) or `home`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Location {
    /// Inside the repo's .git directory
    Git,
    /// In your home directory's state directory (see state_dir)
    Home,
}

impl Location {
    pub fn from_env() -> Result<Self> {
        Self::parse(&std::env::var("SECRETS_LOCATION").unwrap_or_default())
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "" | "git" => Ok(Self::Git),
            "home" => Ok(Self::Home),
            other => Err(exit(
                2,
                format!("SECRETS_LOCATION is {other:?}: use git (the default) or home"),
            )),
        }
    }

    /// The other location, where settings may be left after a change.
    pub fn other(self) -> Self {
        match self {
            Self::Git => Self::Home,
            Self::Home => Self::Git,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Home => "home",
        }
    }
}

/// $XDG_STATE_HOME/secrets, or ~/.local/state/secrets when XDG_STATE_HOME
/// is unset, empty or relative (the XDG spec says to ignore relative paths).
fn state_dir() -> Result<PathBuf> {
    let xdg = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute());
    let base = match xdg {
        Some(d) => d,
        None => std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|h| h.is_absolute())
            .ok_or_else(|| exit(1, "SECRETS_LOCATION=home, but HOME isn't set"))?
            .join(".local/state"),
    };
    Ok(base.join("secrets"))
}

/// See Project::store_paths.
pub struct StorePaths {
    /// The directory holding both files
    pub dir: PathBuf,
    /// The file method's settings file
    pub env_file: PathBuf,
    /// Rewritten after changes, for direnv
    pub stamp: PathBuf,
}

/// Create DIR, and any missing parents, with mode 700.
pub fn create_private_dir(dir: &Path) -> Result<()> {
    if !dir.is_dir() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(dir)
            .with_context(|| format!("Can't create {}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// Run git; return its output, trimmed.
pub fn git(args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .stderr(Stdio::null())
        .output()
        .context("git required")?;
    if !out.status.success() {
        bail!("git {} failed", args.join(" "));
    }
    Ok(String::from_utf8(out.stdout)?
        .trim_end_matches('\n')
        .to_string())
}

/// Source FILES in bash, in order (later files win), with `set -a +u` like
/// .envrc, and return the values of NAMES. Names unset by the files get "".
/// Values come back through a pipe, never through arguments or temp files.
pub fn source_values(files: &[&Path], names: &[String]) -> Result<HashMap<String, String>> {
    if names.is_empty() {
        return Ok(HashMap::new());
    }
    const SCRIPT: &str = r#"
        __names=($1); shift
        for __n in "${__names[@]}"; do unset "$__n"; done
        set -a +u
        for __f; do source "$__f" >&2; done
        set +a
        for __n in "${__names[@]}"; do printf '%s=%s\0' "$__n" "${!__n-}"; done
    "#;
    let mut cmd = Command::new("bash");
    cmd.args([
        "--noprofile",
        "--norc",
        "-c",
        SCRIPT,
        "bash",
        &names.join(" "),
    ]);
    for f in files {
        // source searches PATH for a bare name: always pass a path with a slash
        let f = std::path::absolute(f)?;
        cmd.arg(f);
    }
    let out = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::inherit())
        .output()
        .context("bash required")?;
    if !out.status.success() {
        bail!("bash couldn't read the settings files");
    }
    let mut values = HashMap::new();
    for entry in out.stdout.split(|&b| b == 0).filter(|e| !e.is_empty()) {
        let entry = String::from_utf8(entry.to_vec()).context("setting isn't UTF-8")?;
        if let Some((name, value)) = entry.split_once('=') {
            values.insert(name.to_string(), value.to_string());
        }
    }
    Ok(values)
}

/// Write TEXT to PATH with mode 600, replacing it atomically: a new file in
/// the same directory, renamed over the old one.
pub fn write_private(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().context("no parent directory")?;
    let name = path.file_name().context("no file name")?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.new-{}", std::process::id()));
    let result = (|| {
        let mut f = private_options().open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("Can't write {}", path.display()))
}

/// Options that create a new file, writable, mode 600 on Unix.
pub fn private_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

/// Set PATH to mode 600 (Unix only; Windows has no mode bits).
pub fn set_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "# Header\n\n# Token A\nA=\n\n# Pair\n# second line\nB=\nC=x\n# About D\nD=ask\n#E=\n\nF=\n";

    fn parse(text: &str) -> Result<Example> {
        let env = |name: &str| (name == "HOME").then(|| "/home/me".to_string());
        Example::parse(PathBuf::from("example.env"), text.into(), &env)
    }

    fn example() -> Example {
        parse(EXAMPLE).unwrap()
    }

    #[test]
    fn defaults_are_read_like_a_shell() {
        let text = "A=plain-1.2/x:y@z,%=\nB='it is $A `x` \\ \"q\"'\nC=\"a b $A ${A}c\"\n\
                    D=$HOME/.ssh/${F}id\nE=x   # a comment\nF=later\nG=${NOT_SET}é\nA=again$A\n\
                    H=a'b c'\"d e\"\nI=\n  # indented comment\n";
        let d = parse(text).unwrap().defaults();
        let get = |n: &str| d[n].as_str();
        assert_eq!(get("B"), "it is $A `x` \\ \"q\"");
        assert_eq!(get("C"), "a b plain-1.2/x:y@z,%= plain-1.2/x:y@z,%=c");
        // F is a setting below: not yet set, and never from the environment
        assert_eq!(get("D"), "/home/me/.ssh/id");
        assert_eq!(get("E"), "x");
        assert_eq!(get("F"), "later");
        assert_eq!(get("G"), "é");
        assert_eq!(get("A"), "againplain-1.2/x:y@z,%=");
        assert_eq!(get("H"), "ab cd e");
        assert_eq!(get("I"), "");
    }

    #[test]
    fn example_env_is_never_code() {
        for bad in [
            "A=$(touch x)",
            "A=`touch x`",
            "A=\"$(touch x)\"",
            "A=\"`touch x`\"",
            "A=${B:-$(touch x)}",
            "A=${B@P}",
            "A=$((1+1))",
            "A=x touch y",
            "A=x; touch y",
            "A=x && touch y",
            "A=x | touch y",
            "A=x > y",
            "A=<(touch x)",
            "A=~/x",
            "A=a\\ b",
            "A=\"a\\\"b\"",
            "A='unclosed",
            "A=\"unclosed",
            "A=$1",
            "A=$",
            "A=${B",
            "A=$'\\x41'",
            "A=x #c; B=1\ntouch x",
            "touch x",
            "export A=1",
            " A=1",
            "A =1",
            "A+=1",
            "source other.env",
        ] {
            let err = parse(bad)
                .err()
                .unwrap_or_else(|| panic!("accepted: {bad}"));
            assert!(err.to_string().contains("example.env line "), "{bad}");
        }
        assert!(
            parse("A=1\n\nB=$(x)\n")
                .err()
                .unwrap()
                .to_string()
                .starts_with("example.env line 3: a $ that isn't")
        );
    }

    #[test]
    fn location_values() {
        assert_eq!(Location::parse("").unwrap(), Location::Git);
        assert_eq!(Location::parse("git").unwrap(), Location::Git);
        assert_eq!(Location::parse("home").unwrap(), Location::Home);
        assert!(Location::parse("~/secrets").is_err());
        assert_eq!(Location::Git.other(), Location::Home);
    }

    #[test]
    fn names_skip_comments() {
        assert_eq!(example().names(), ["A", "B", "C", "D", "F"]);
    }

    #[test]
    fn comments_cover_following_settings() {
        let ex = example();
        assert_eq!(ex.comment("A"), "Token A\n");
        assert_eq!(ex.comment("B"), "Pair\nsecond line\n");
        assert_eq!(ex.comment("C"), "Pair\nsecond line\n");
        assert_eq!(ex.comment("D"), "About D\n");
        assert_eq!(ex.comment("F"), "");
        assert_eq!(ex.summary("B"), "Pair");
    }

    #[test]
    fn export_lines() {
        assert_eq!(assigned_name("export  X=1"), Some("X"));
        assert_eq!(assigned_name("exportX=1"), Some("exportX"));
        assert_eq!(assigned_name(" X=1"), None);
        assert_eq!(assigned_name("1X=1"), None);
    }

    #[test]
    fn quoting() {
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
