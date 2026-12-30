//! Keeping the 1Password methods' values in memory, in `secrets agent`, so
//! loading them doesn't ask 1Password each time: for when Touch ID can't
//! reach you and the password is hard to type (SECRETS_CACHE=remote), or to
//! save prompts altogether (always). Off by default. Values are never
//! written to disk.
//!
//! An entry expires after SECRETS_CACHE_IDLE without use, or SECRETS_CACHE_MAX
//! after it was fetched, whichever is first. Idle expiry only drops it: shells
//! that loaded the values keep them. The maximum also rewrites the project's
//! stamp, which direnv watches, so every shell reloads and asks again.

use std::time::Duration;

use anyhow::Result;

use crate::exit;
use crate::settings::Project;
use crate::store::{Store, Values};

const IDLE_DEFAULT: Duration = Duration::from_secs(30 * 60);
const MAX_DEFAULT: Duration = Duration::from_secs(2 * 60 * 60);

/// $SECRETS_CACHE: when `secrets env` and `secrets run` use the agent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Never (the default; also unset or empty)
    Off,
    /// When Touch ID can't reach you: OP_BIOMETRIC_UNLOCK_ENABLED=0
    Remote,
    Always,
}

impl Mode {
    pub fn from_env() -> Result<Self> {
        Self::parse(&std::env::var("SECRETS_CACHE").unwrap_or_default())
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "" | "off" => Ok(Self::Off),
            "remote" => Ok(Self::Remote),
            "always" => Ok(Self::Always),
            other => Err(exit(
                2,
                format!("SECRETS_CACHE is {other:?}: use off (the default), remote or always"),
            )),
        }
    }
}

/// Whether Touch ID can't reach the user, as 1Password's op reads it.
fn is_remote() -> bool {
    std::env::var("OP_BIOMETRIC_UNLOCK_ENABLED").as_deref() == Ok("0")
}

/// A duration such as 90s, 30m, 2h, 1d or 1h30m. Zero isn't allowed.
pub fn parse_duration(var: &str, text: &str) -> Result<Duration> {
    let bad = || {
        exit(
            2,
            format!("{var} is {text:?}: use a duration such as 30m, 2h or 1h30m"),
        )
    };
    let mut total = 0u64;
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 60 * 60,
            'd' => 24 * 60 * 60,
            _ => return Err(bad()),
        };
        let n: u64 = number.parse().map_err(|_| bad())?;
        total = n
            .checked_mul(unit)
            .and_then(|s| total.checked_add(s))
            .ok_or_else(bad)?;
        number.clear();
    }
    if !number.is_empty() || total == 0 {
        return Err(bad());
    }
    Ok(Duration::from_secs(total))
}

fn duration_from_env(var: &str, default: Duration) -> Result<Duration> {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => parse_duration(var, &v),
        _ => Ok(default),
    }
}

/// The agent's name for this project's values in STORE: the project's file
/// name (unique per project, shared by worktrees), and the store, so another
/// vault, document or Environment is another entry. Holds no secrets.
pub fn key(project: &Project, store: &dyn Store) -> Result<String> {
    Ok(format!("{} {}", project.file_name()?, store.label()))
}

/// STORE's values (as Store::stored), from the agent when SECRETS_CACHE says
/// to use it and it has them. Otherwise from STORE, and then given to the
/// agent. FILE is whether
/// the method is the file method, which is never cached: it has no sign-in to
/// save. The agent failing never stops the values from loading.
pub fn stored(project: &Project, store: &dyn Store, file: bool) -> Result<Values> {
    let mode = Mode::from_env()?;
    if file || mode == Mode::Off {
        return store.stored();
    }
    let key = key(project, store)?;
    if mode == Mode::Remote && !is_remote() {
        // Back where Touch ID works: don't keep the copy
        crate::agent::forget(&key);
        return store.stored();
    }
    let idle = duration_from_env("SECRETS_CACHE_IDLE", IDLE_DEFAULT)?;
    let max = duration_from_env("SECRETS_CACHE_MAX", MAX_DEFAULT)?;
    crate::agent::check_supported()?;
    if let Some(values) = crate::agent::get(&key) {
        return Ok(values);
    }
    // Signs in with the password first, when remote (see store::op)
    let values = store.stored()?;
    crate::agent::put(&key, &values, idle, max, &project.stamp()?);
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes() {
        assert_eq!(Mode::parse("").unwrap(), Mode::Off);
        assert_eq!(Mode::parse("off").unwrap(), Mode::Off);
        assert_eq!(Mode::parse("remote").unwrap(), Mode::Remote);
        assert_eq!(Mode::parse("always").unwrap(), Mode::Always);
        assert!(Mode::parse("on").is_err());
    }

    #[test]
    fn durations() {
        let d = |s| parse_duration("X", s).map(|d| d.as_secs()).ok();
        assert_eq!(d("90s"), Some(90));
        assert_eq!(d("30m"), Some(1800));
        assert_eq!(d("2h"), Some(7200));
        assert_eq!(d("1h30m"), Some(5400));
        assert_eq!(d("1d"), Some(86400));
        for bad in ["", "0m", "30", "m", "2x", "-1h", "1.5h"] {
            assert_eq!(d(bad), None, "{bad}");
        }
    }
}
