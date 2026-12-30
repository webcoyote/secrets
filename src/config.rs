//! `secrets config`: every environment variable secrets reads that you can
//! set, with its value and what it does. Set them in .envrc.local, a shell
//! profile, or for one command (SECRETS_CACHE=off secrets env).

use anyhow::Result;

/// A variable secrets reads.
struct Var {
    name: &'static str,
    /// What it is when unset, as shown; "" for nothing
    default: &'static str,
    about: &'static str,
    /// Checks a value, as secrets would when it reads it
    check: Option<fn(&str) -> Result<()>>,
}

/// Every variable, by what it's for. A test checks that each one the source
/// reads is listed.
const GROUPS: &[(&str, &[Var])] = &[
    (
        "Where the values are stored (flags override these)",
        &[
            Var {
                name: "SECRETS_METHOD",
                default: "file",
                about: "file, environment or document (-m)",
                check: None,
            },
            Var {
                name: "ONEPASSWORD_VAULT",
                default: "",
                about: "document: the vault holding the document (-v)",
                check: None,
            },
            Var {
                name: "ONEPASSWORD_DOCUMENT",
                default: "",
                about: "document: the document's name (-d)",
                check: None,
            },
            Var {
                name: "ONEPASSWORD_ENVIRONMENT",
                default: "",
                about: "environment: the Environment's name or ID (-e)",
                check: None,
            },
            Var {
                name: "OP_ACCOUNT",
                default: "",
                about: "The 1Password account op uses, if you have more than one",
                check: None,
            },
        ],
    ),
    (
        "The file method",
        &[
            Var {
                name: "SECRETS_LOCATION",
                default: "git",
                about: "git (in .git/secrets_) or home (in $XDG_STATE_HOME/secrets)",
                check: Some(|v| crate::settings::Location::parse(v).map(drop)),
            },
            Var {
                name: "XDG_STATE_HOME",
                default: "~/.local/state",
                about: "Holds secrets/, for SECRETS_LOCATION=home",
                check: None,
            },
        ],
    ),
    (
        "Keeping 1Password values in memory (secrets agent)",
        &[
            Var {
                name: "SECRETS_CACHE",
                default: "off",
                about: "off, remote (when OP_BIOMETRIC_UNLOCK_ENABLED=0) or always",
                check: Some(|v| crate::cache::Mode::parse(v).map(drop)),
            },
            Var {
                name: "SECRETS_CACHE_IDLE",
                default: "30m",
                about: "A copy expires after this long without use",
                check: Some(|v| crate::cache::parse_duration("SECRETS_CACHE_IDLE", v).map(drop)),
            },
            Var {
                name: "SECRETS_CACHE_MAX",
                default: "2h",
                about: "A copy expires this long after it was fetched",
                check: Some(|v| crate::cache::parse_duration("SECRETS_CACHE_MAX", v).map(drop)),
            },
            Var {
                name: "OP_BIOMETRIC_UNLOCK_ENABLED",
                default: "",
                about: "0 when Touch ID can't reach you: secrets signs in with the password",
                check: None,
            },
            Var {
                name: "XDG_RUNTIME_DIR",
                default: "$TMPDIR, else /tmp",
                about: "Holds the agent's socket, in secrets-agent-UID/",
                check: None,
            },
            Var {
                name: "TMPDIR",
                default: "",
                about: "Holds the agent's socket when XDG_RUNTIME_DIR isn't set",
                check: None,
            },
        ],
    ),
    (
        "Output",
        &[Var {
            name: "NO_COLOR",
            default: "",
            about: "Set to anything to print without color",
            check: None,
        }],
    ),
];

/// Print every variable: its value (or default) and what it does. None
/// holds a secret.
pub fn print() {
    let width = GROUPS
        .iter()
        .flat_map(|(_, vars)| vars.iter())
        .map(|v| v.name.len())
        .max()
        .unwrap_or(0);
    println!(
        "Variables secrets reads. Set them in .envrc.local, your shell profile, or for\n\
         one command."
    );
    for (title, vars) in GROUPS {
        println!("\n{title}");
        for var in *vars {
            let value = std::env::var(var.name).unwrap_or_default();
            let error = match var.check {
                Some(check) if !value.is_empty() => check(&value).err(),
                _ => None,
            };
            let shown = match (value.is_empty(), var.default, &error) {
                (true, "", _) => "(not set)".to_string(),
                (true, default, _) => format!("{default} (default)"),
                (false, _, Some(_)) => format!("{value} (invalid)"),
                (false, _, None) => value,
            };
            println!("  {:width$}  {shown}", var.name);
            println!("  {:width$}  {}", "", var.about);
            if let Some(e) = error {
                println!("  {:width$}  ⚠️  {e}", "");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every variable the source reads is listed: string literals that
    /// look like one of secrets' variables.
    #[test]
    fn every_variable_is_listed() {
        let sources = [
            include_str!("agent.rs"),
            include_str!("cache.rs"),
            include_str!("document.rs"),
            include_str!("environment.rs"),
            include_str!("file.rs"),
            include_str!("main.rs"),
            include_str!("settings.rs"),
            include_str!("store.rs"),
            include_str!("ui.rs"),
        ];
        let listed: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, vars)| vars.iter().map(|v| v.name))
            .collect();
        let prefixes = [
            "SECRETS_",
            "ONEPASSWORD_",
            "OP_",
            "XDG_",
            "TMPDIR",
            "NO_COLOR",
        ];
        // Not settings you choose: op's session, which secrets makes itself
        let internal = ["OP_SESSION_"];
        for source in sources {
            for literal in source.split('"').skip(1).step_by(2) {
                let looks_like_var = prefixes.iter().any(|p| literal.starts_with(p))
                    && literal
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                if looks_like_var && !internal.iter().any(|i| literal.starts_with(i)) {
                    assert!(listed.contains(&literal), "{literal} isn't in GROUPS");
                }
            }
        }
    }

    #[test]
    fn defaults_are_valid() {
        for var in GROUPS.iter().flat_map(|(_, vars)| vars.iter()) {
            if let (Some(check), false) = (var.check, var.default.is_empty()) {
                check(var.default).unwrap();
            }
        }
    }
}
