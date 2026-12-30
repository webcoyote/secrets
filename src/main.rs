//! secrets: manage a project's settings and secrets with one of three
//! methods (see README.md), chosen by --method or $SECRETS_METHOD:
//!
//!   file         .git/secrets_/.env, or with SECRETS_LOCATION=home,
//!                ~/.local/state/secrets/<repo>-<hash>.env (plain text, mode 600)
//!   environment  a 1Password Environment, one secret per setting
//!   document     a 1Password document, one concealed field per setting
//!
//! example.env lists every setting and explains each one, whichever method
//! stores the values. Secret values never appear in command arguments or
//! temporary files: they travel through pipes.

mod agent;
mod cache;
mod config;
mod document;
mod environment;
mod file;
mod settings;
mod store;
mod ui;

use std::collections::HashSet;
use std::io::IsTerminal;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

use crate::settings::{Project, is_name, sh_quote, source_values};
use crate::store::Store;

#[derive(Parser)]
#[command(
    version,
    about = "Manage this project's settings and secrets, as defined in example.env",
    disable_help_subcommand = true
)]
struct Cli {
    /// file, environment or document [$SECRETS_METHOD; default: file]
    #[arg(
        short,
        long,
        env = "SECRETS_METHOD",
        default_value = "file",
        global = true,
        hide_env = true,
        hide_default_value = true,
        hide_possible_values = true
    )]
    method: Method,

    /// 1Password Environment, name or ID [$ONEPASSWORD_ENVIRONMENT]
    #[arg(
        short,
        long,
        value_name = "ENV",
        env = "ONEPASSWORD_ENVIRONMENT",
        global = true,
        hide_env = true
    )]
    environment: Option<String>,

    /// 1Password vault holding the document [$ONEPASSWORD_VAULT]
    #[arg(short, long, env = "ONEPASSWORD_VAULT", global = true, hide_env = true)]
    vault: Option<String>,

    /// 1Password document [$ONEPASSWORD_DOCUMENT]
    #[arg(
        short,
        long,
        value_name = "DOC",
        env = "ONEPASSWORD_DOCUMENT",
        global = true,
        hide_env = true
    )]
    document: Option<String>,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Method {
    /// .git/secrets_/.env, a plain file inside .git [$SECRETS_LOCATION=home: ~/.local/state/secrets]
    File,
    /// 1Password Environment $ONEPASSWORD_ENVIRONMENT
    #[value(alias = "env")]
    Environment,
    /// 1Password document $ONEPASSWORD_DOCUMENT in $ONEPASSWORD_VAULT
    #[value(alias = "doc")]
    Document,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create the store from example.env, or add its new settings
    #[command(
        visible_alias = "setup",
        after_help = "\
file: create .git/secrets_/.env from example.env (mode 600); a plain .env is
  moved there, never overwritten. Lists settings still empty.
environment, document: copy each setting to 1Password, from .env if there is
  one, else example.env's defaults. Settings already there are kept."
    )]
    Import {
        /// Overwrite stored settings with the values .env assigns (1Password)
        #[arg(short, long)]
        force: bool,
    },

    /// List settings: set, empty, missing or extra (never values)
    #[command(after_help = "\
missing: in example.env but not stored (import or set it)
extra:   stored but not in example.env
invalid: stored under a name that isn't a setting name; env and run refuse
         to load until it's renamed or deleted")]
    List,

    /// Show a setting's explanation and whether it has a value
    Get {
        /// Setting name; without it, pick one
        name: Option<String>,
        /// Print only the value, for scripts
        #[arg(short, long)]
        reveal: bool,
    },

    /// Set a setting, after showing its explanation
    #[command(after_help = "\
Reads the value from a hidden prompt, or stdin: pbpaste | secrets set NAME
file and document accept only settings in example.env; environment, any name.")]
    Set {
        /// Setting name; without it, pick one
        name: Option<String>,
    },

    /// Print `export` lines: eval "$(secrets env)"
    #[command(after_help = "\
Unstored settings get example.env's default. Won't print to a terminal.
--refs is for op run: op run --env-file=<(secrets env --refs) -- COMMAND")]
    Env {
        /// Print example.env with op:// references (document only; no secrets)
        #[arg(short, long, conflicts_with = "direnv")]
        refs: bool,

        /// For .envrc: first print `watch_file`, so direnv reloads on changes
        #[arg(short = 'D', long)]
        direnv: bool,
    },

    /// Run COMMAND with the settings in its environment
    Run {
        #[arg(
            required = true,
            trailing_var_arg = true,
            allow_hyphen_values = true,
            value_name = "COMMAND"
        )]
        command: Vec<String>,
    },

    /// Pick a setting and print its name
    Pick {
        /// Also allow typing a name that isn't listed
        #[arg(short, long)]
        new: bool,
    },

    /// Print a setting's explanation
    Describe { name: String },

    /// Print the settings file's path, or nothing if there's none
    #[command(after_help = "\
file method: the settings file in the location SECRETS_LOCATION chooses
  (git or home), if it exists. Prints nothing when it doesn't, and for the
  1Password methods, which have no file. Never prints values.
--name: for scripts that keep their own files per project, such as a cache:
  REPO-HASH, or REPO-DIR-HASH for a project in subdirectory DIR, as the
  settings files in home are named.
--watch: for a cache, so it can tell when it's out of date: example.env,
  the file `secrets set` and `secrets import` rewrite after a change, and
  with the file method, the settings file.")]
    Location {
        /// Print the name of this project's files: REPO-HASH (any method)
        #[arg(short, long, conflicts_with = "watch")]
        name: bool,
        /// Print the files `secrets env --direnv` watches, one per line
        #[arg(short, long)]
        watch: bool,
    },

    /// Keep 1Password values in memory for a while: see SECRETS_CACHE
    #[command(after_help = "\
With SECRETS_CACHE=remote (when OP_BIOMETRIC_UNLOCK_ENABLED=0) or always,
`secrets env` and `secrets run` keep the 1Password methods' values in this
agent, in memory, and use them until they expire: after SECRETS_CACHE_IDLE
without use (default 30m), or SECRETS_CACHE_MAX after they were fetched
(default 2h). secrets starts the agent when needed; it stops when it holds
nothing.")]
    Agent {
        #[command(subcommand)]
        action: AgentCmd,
    },

    /// Print a .envrc block that loads the settings: secrets envrc >> .envrc
    #[command(after_help = "\
Uses -m and the 1Password names given, or set in the environment. The
document or Environment name defaults to the repo's directory name, then
for a project in a subdirectory, its path in the repo: myrepo-web-api.
--scope shell: every program started from the shell gets the settings.
--scope command: the block only configures secrets; give the settings to
  one command at a time with `secrets run -- COMMAND`.")]
    Envrc {
        /// Who gets the settings: the shell, or only `secrets run` commands
        #[arg(short, long, value_enum, default_value = "shell")]
        scope: Scope,
    },

    /// List the variables secrets reads, with their values
    #[command(after_help = "\
Every environment variable secrets reads that you can set: its value, or
default, and what it does. None holds a secret. Set them in .envrc.local,
your shell profile, or for one command: SECRETS_CACHE=off secrets env")]
    Config,

    /// Print a sample .envrc.local, for settings kept out of git: secrets local > .envrc.local
    #[command(after_help = "\
The block `secrets envrc` prints loads .envrc.local, if there is one, after
its own settings. The sample sets OP_ACCOUNT, the 1Password account op uses,
to $OP_ACCOUNT, else my.1password.com. Keep the file out of git: a
.gitignore line `.env*` covers it.")]
    Local,
}

#[derive(Subcommand)]
enum AgentCmd {
    /// Show what the agent holds (never values)
    Status,
    /// Drop every value and stop the agent
    Stop,
    /// Run the agent (secrets starts it when needed)
    #[command(hide = true)]
    Serve,
}

/// Which processes `secrets envrc`'s block gives the settings to.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Scope {
    /// The shell, and every program started from it
    Shell,
    /// Only commands run with `secrets run -- COMMAND`
    Command,
}

/// An error that ends the program with CODE, printing MESSAGE (if any).
#[derive(Debug)]
pub struct Exit {
    code: i32,
    message: String,
}

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Exit {}

pub fn exit(code: i32, message: impl Into<String>) -> anyhow::Error {
    Exit {
        code,
        message: message.into(),
    }
    .into()
}

fn main() {
    // Rust ignores SIGPIPE, so printing to a closed pipe (secrets list |
    // head -1) panics. Restore the default: exit quietly, like other tools.
    #[cfg(unix)]
    // SAFETY: called first, before any other thread exists
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    let cli = Cli::parse();
    if let Err(e) = run(cli) {
        match e.downcast_ref::<Exit>() {
            Some(Exit { code, message }) => {
                if !message.is_empty() {
                    eprintln!("{message}");
                }
                std::process::exit(*code);
            }
            None => {
                eprintln!("secrets: {e:#}");
                std::process::exit(1);
            }
        }
    }
}

fn required(value: Option<String>, var: &str, flag: &str) -> Result<String> {
    value
        .filter(|v| !v.is_empty())
        .ok_or_else(|| exit(2, format!("{var} not set (see .envrc), or pass {flag}")))
}

fn open_store<'a>(cli: &Cli, project: &'a Project) -> Result<Box<dyn Store + 'a>> {
    Ok(match cli.method {
        Method::File => Box::new(file::FileStore { project }),
        Method::Environment => Box::new(environment::EnvironmentStore {
            project,
            environment: required(
                cli.environment.clone(),
                "ONEPASSWORD_ENVIRONMENT",
                "--environment",
            )?,
        }),
        Method::Document => Box::new(document::DocumentStore {
            project,
            vault: required(cli.vault.clone(), "ONEPASSWORD_VAULT", "--vault")?,
            document: required(cli.document.clone(), "ONEPASSWORD_DOCUMENT", "--document")?,
        }),
    })
}

/// The part of `secrets envrc`'s block that loads .envrc.local
/// (source_env_if_exists also watches it, so direnv reloads on changes).
const LOCAL_BLOCK: &str = "
# .envrc.local contains personal settings for this computer, for example
# SECRETS_LOCATION or OP_ACCOUNT. To create .envrc.local use `secrets local`.
source_env_if_exists .envrc.local

";

/// The sample .envrc.local `secrets local` prints. ACCOUNT is $OP_ACCOUNT.
fn local(account: Option<String>) -> String {
    let account = account
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "my.1password.com".into());
    format!(
        "# The command `secrets local` created this file. It contains personal settings\n\
         # for this computer which override .envrc. Do not store this file in git.\n\
         \n\
         # OP_ACCOUNT is the 1Password account that `op` uses. Set it if you sign in to\n\
         # more than one account. The value is a sign-in address, an account UUID or\n\
         # a user ID. To show these values, use `op account list`. Individual and\n\
         # family accounts use my.1password.com. A business account has a different\n\
         # address, for example yourco.1password.com.\n\
         export OP_ACCOUNT={}\n\
         \n\
         # SECRETS_LOCATION selects where the file method keeps the settings:\n\
         #   git    in the .git directory of the repo (default)\n\
         #   home   in $XDG_STATE_HOME/secrets (default: ~/.local/state/secrets).\n\
         # If you change SECRETS_LOCATION, the secrets tool does not move the\n\
         # settings. Until you move the settings, secrets commands stop and show the\n\
         # mv command that moves them.\n\
         # export SECRETS_LOCATION=home\n\
         \n\
         # SECRETS_CACHE selects when the 1Password methods keep the values in memory\n\
         # (in `secrets agent`), so that 1Password does not ask for each load:\n\
         #   off     never (default)\n\
         #   remote  when Touch ID cannot reach you (OP_BIOMETRIC_UNLOCK_ENABLED=0)\n\
         #   always  always\n\
         # The values expire after SECRETS_CACHE_IDLE without use (default 30m), or\n\
         # SECRETS_CACHE_MAX after secrets got them (default 2h).\n\
         # export SECRETS_CACHE=remote\n",
        file::quote_value(&account)
    )
}

/// The .envrc block `secrets envrc` prints.
fn envrc(cli: &Cli, project: &Project, scope: Scope) -> Result<String> {
    let given = |v: &Option<String>| v.clone().filter(|v| !v.is_empty());
    let repo = project.default_name();
    let set = |name: &str, value: &str| format!("export {name}={}\n", file::quote_value(value));
    let mut out = String::from(match scope {
        Scope::Shell => {
            "# The command `secrets envrc` created this file. direnv uses this script to\n\
             # load secrets into the shell environment. example.env describes each setting.\n"
        }
        Scope::Command => {
            "# The command `secrets envrc --scope command` created this file. direnv uses\n\
             # this script to configure the secrets tool, but does not load secrets into\n\
             # the shell environment. example.env describes each setting.\n"
        }
    });
    match cli.method {
        Method::File => out.push_str(&set("SECRETS_METHOD", "file")),
        Method::Environment => {
            out.push_str(&set("SECRETS_METHOD", "environment"));
            let env = given(&cli.environment).unwrap_or(repo);
            out.push_str(&set("ONEPASSWORD_ENVIRONMENT", &env));
        }
        Method::Document => {
            out.push_str(&set("SECRETS_METHOD", "document"));
            let vault = given(&cli.vault).ok_or_else(|| {
                exit(
                    2,
                    "Which 1Password vault holds the document? Pass --vault (or set ONEPASSWORD_VAULT)",
                )
            })?;
            out.push_str(&set("ONEPASSWORD_VAULT", &vault));
            let doc = given(&cli.document).unwrap_or(repo);
            out.push_str(&set("ONEPASSWORD_DOCUMENT", &doc));
        }
    }
    out.push_str(LOCAL_BLOCK);
    match scope {
        Scope::Shell => {
            out.push_str(
                "if ! has secrets; then\n\
                 \x20   log_error \"secrets not found: install it to load this project's settings\"\n\
                 \x20   return 0\n\
                 fi\n\
                 \n\
                 # With SECRETS_CACHE=remote, reload when OP_BIOMETRIC_UNLOCK_ENABLED switches\n\
                 # between the Mac and a phone. The secrets repo's docs/is-remote.lua sets it in\n\
                 # this file for the Rex terminal; direnv sources the file before .envrc.\n\
                 if [[ \"${SECRETS_CACHE:-}\" == \"remote\" ]]; then\n\
                 \x20   watch_file \"${XDG_CONFIG_HOME:-$HOME/.config}/direnv/lib/is-remote.sh\"\n\
                 fi\n\
                 \n",
            );
            out.push_str(if matches!(cli.method, Method::File) {
                "# Load the settings into this shell. direnv loads the settings again when\n\
                 # you change the settings file, or after `secrets set` or `secrets import`.\n"
            } else {
                "# Load the settings into this shell. With SECRETS_CACHE=remote in .envrc.local,\n\
                 # when you work from a phone (OP_BIOMETRIC_UNLOCK_ENABLED=0) secrets asks for\n\
                 # the 1Password password once, then keeps the values in memory (secrets agent)\n\
                 # until they expire. direnv loads the settings again after `secrets set` or\n\
                 # `secrets import`, and when the values expire. If you change a value in the\n\
                 # 1Password app, use `direnv reload`.\n"
            });
            out.push_str("eval \"$(secrets env --direnv)\"\n");
        }
        // secrets run reads fresh values every time: no watch_file, no reload
        Scope::Command => out.push_str(
            "# This file does not load the settings into this shell. Programs that you\n\
             # start from this shell cannot read the settings. Examples are editors,\n\
             # install scripts and AI agents. To give the settings to one command, use:\n\
             #   secrets run -- COMMAND ARGS...\n\
             if ! has secrets; then\n\
             \x20   log_error \"secrets not found: install it to run commands with this project's settings\"\n\
             fi\n",
        ),
    }
    Ok(out)
}

/// The files `secrets env --direnv` watches: example.env, the stamp `set`
/// and `import` rewrite, and the method's own (the file method's settings
/// file). Reads no values.
fn watch_files(cli: &Cli, project: &Project) -> Result<Vec<std::path::PathBuf>> {
    let mut files = vec![project.example.path.clone(), project.stamp()?];
    if let Method::File = cli.method {
        files.extend(file::FileStore { project }.watch_files());
    }
    Ok(files)
}

/// After `set` or `import` changes STORE, drop the agent's copy of its
/// values, so the next load fetches them again.
fn forget_cached(project: &Project, store: &dyn Store) {
    if let Ok(key) = cache::key(project, store) {
        agent::forget(&key);
    }
}

fn check_name(name: &str) -> Result<()> {
    if is_name(name) {
        Ok(())
    } else {
        Err(exit(2, format!("Invalid setting name: {name}")))
    }
}

/// example.env's names, then stored names it doesn't list.
fn all_names(project: &Project, stored: &[(String, String)]) -> Vec<String> {
    let mut names = project.example.names();
    let listed: HashSet<String> = names.iter().cloned().collect();
    names.extend(
        stored
            .iter()
            .map(|(n, _)| n)
            .filter(|n| !listed.contains(*n))
            .cloned(),
    );
    names
}

/// Refuses STORED if a setting's name isn't valid. A 1Password field's
/// label, or a name `secrets agent` was given, can be any text: printed as
/// `export NAME=...` for the shell to eval, it would run as a command.
/// Nothing loads until it's fixed, so it can't go unnoticed.
fn check_stored_names(stored: &[(String, String)]) -> Result<()> {
    let invalid: Vec<String> = stored
        .iter()
        .filter(|(name, _)| !is_name(name))
        .map(|(name, _)| format!("{name:?}"))
        .collect();
    if invalid.is_empty() {
        return Ok(());
    }
    Err(exit(
        1,
        format!(
            "Stored under a name that isn't a setting name: {}\n\
             A name is letters, digits and _, and doesn't start with a digit. Rename or\n\
             delete it where it's stored; no settings load until then.",
            invalid.join(", ")
        ),
    ))
}

/// Every setting with its value: the stored value, else example.env's default.
/// An error if a stored setting's name isn't valid (see check_stored_names).
fn resolve(project: &Project, stored: Vec<(String, String)>) -> Result<Vec<(String, String)>> {
    check_stored_names(&stored)?;
    let names = all_names(project, &stored);
    let mut defaults = source_values(&[&project.example.path], &project.example.names())?;
    Ok(names
        .into_iter()
        .map(|n| {
            let v = match stored.iter().find(|(s, _)| *s == n) {
                Some((_, v)) => v.clone(),
                None => defaults.remove(&n).unwrap_or_default(),
            };
            (n, v)
        })
        .collect())
}

/// What `env` and `run` load: resolve, with the stored values from the
/// agent when SECRETS_CACHE says so (see cache::stored). Values that are
/// refused aren't left in the agent, or fixing the store wouldn't help
/// until they expired.
fn load(project: &Project, store: &dyn Store, is_file: bool) -> Result<Vec<(String, String)>> {
    let stored = cache::stored(project, store, is_file)?;
    resolve(project, stored).inspect_err(|_| forget_cached(project, store))
}

fn run(cli: Cli) -> Result<()> {
    // Needs no project: it may be printed anywhere
    if let Cmd::Local = &cli.command {
        print!("{}", local(std::env::var("OP_ACCOUNT").ok()));
        return Ok(());
    }
    if let Cmd::Config = &cli.command {
        config::print();
        return Ok(());
    }
    if let Cmd::Agent { action } = &cli.command {
        return match action {
            AgentCmd::Status => agent::status(),
            AgentCmd::Stop => agent::stop(),
            AgentCmd::Serve => agent::serve(),
        };
    }
    let project = Project::find()?;
    if let Cmd::Describe { name } = &cli.command {
        print!("{}", project.example.comment(name));
        return Ok(());
    }
    if let Cmd::Envrc { scope } = &cli.command {
        print!("{}", envrc(&cli, &project, *scope)?);
        return Ok(());
    }
    if let Cmd::Location { name: true, .. } = &cli.command {
        println!("{}", project.file_name()?);
        return Ok(());
    }
    if let Cmd::Location { watch: true, .. } = &cli.command {
        for file in watch_files(&cli, &project)? {
            println!("{}", file.display());
        }
        return Ok(());
    }
    if let Cmd::Location { .. } = &cli.command {
        if let Method::File = cli.method {
            let env_file = project.store_paths()?.env_file;
            if env_file.is_file() {
                println!("{}", env_file.display());
            }
        }
        return Ok(());
    }
    let store = open_store(&cli, &project)?;
    let is_file = matches!(cli.method, Method::File);

    match &cli.command {
        Cmd::Import { force } => {
            store.import(*force)?;
            project.touch_stamp()?;
            forget_cached(&project, store.as_ref());
        }

        Cmd::List => {
            let stored = store.stored()?;
            for name in all_names(&project, &stored) {
                let status = match stored.iter().find(|(n, _)| *n == name) {
                    // Quoted: it may hold anything, even terminal escapes
                    _ if !is_name(&name) => {
                        println!("{:<28} invalid  rename or delete it", format!("{name:?}"));
                        continue;
                    }
                    _ if !project.example.has(&name) => "extra",
                    None => "missing",
                    Some((_, v)) if v.is_empty() => "empty",
                    Some(_) => "set",
                };
                println!("{name:<28} {status:<8} {}", project.example.summary(&name));
            }
        }

        Cmd::Get { name, reveal } => {
            let stored = store.stored()?;
            let name = match name {
                Some(n) => n.clone(),
                None => ui::pick(&project.example, &all_names(&project, &stored), false)?,
            };
            check_name(&name)?;
            let value = stored.iter().find(|(n, _)| *n == name).map(|(_, v)| v);
            if value.is_none() && !project.example.has(&name) {
                return Err(exit(
                    1,
                    format!("{name} isn't in example.env or {}", store.label()),
                ));
            }
            if *reveal {
                let value = value.ok_or_else(|| {
                    exit(
                        1,
                        format!(
                            "{name} isn't in {}: run `secrets import`, or `secrets set {name}`",
                            store.label()
                        ),
                    )
                })?;
                print!("{value}");
            } else {
                for line in project.example.comment(&name).lines() {
                    println!("# {line}");
                }
                let status = match value {
                    None => "(missing; `secrets import` or `secrets set` adds it)",
                    Some(v) if v.is_empty() => "(empty)",
                    Some(_) => "(set; --reveal shows it)",
                };
                println!("{name}={status}");
            }
        }

        Cmd::Set { name } => {
            let name = match name {
                Some(n) => n.clone(),
                None => {
                    let names = if store.allows_new_names() {
                        all_names(&project, &store.stored()?)
                    } else {
                        project.example.names()
                    };
                    ui::pick(&project.example, &names, store.allows_new_names())?
                }
            };
            check_name(&name)?;
            if !store.allows_new_names() && !project.example.has(&name) {
                return Err(exit(
                    2,
                    format!("{name} isn't in example.env: add it there, with a comment, first"),
                ));
            }
            let comment = project.example.comment(&name);
            store.set(&name, &mut || ui::read_value(&name, &comment))?;
            project.touch_stamp()?;
            forget_cached(&project, store.as_ref());
        }

        Cmd::Env { refs: true, .. } => print!("{}", store.refs()?),
        Cmd::Env {
            refs: false,
            direnv,
        } => {
            if std::io::stdout().is_terminal() {
                return Err(exit(
                    2,
                    "Not printing secret values to the terminal. Use eval \"$(secrets env)\" in .envrc,\n\
                     `secrets run -- COMMAND`, or `secrets list` to see what's set.",
                ));
            }
            if *direnv {
                let files: Vec<String> = watch_files(&cli, &project)?
                    .iter()
                    .map(|f| sh_quote(&f.to_string_lossy()))
                    .collect();
                println!("watch_file {}", files.join(" "));
                std::io::Write::flush(&mut std::io::stdout())?;
            }
            // Every value is read before any is printed: all or nothing
            let values = load(&project, store.as_ref(), is_file)?;
            for (name, value) in values {
                println!("export {name}={}", sh_quote(&value));
            }
        }

        Cmd::Run { command } => {
            let values = load(&project, store.as_ref(), is_file)?;
            let mut cmd = std::process::Command::new(&command[0]);
            cmd.args(&command[1..]).envs(values);
            #[cfg(unix)]
            let err = {
                use std::os::unix::process::CommandExt;
                cmd.exec()
            };
            #[cfg(not(unix))]
            let err = match cmd.status() {
                Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                Err(err) => err,
            };
            return Err(exit(127, format!("{}: {err}", command[0])));
        }

        Cmd::Pick { new } => {
            let names = all_names(&project, &store.stored()?);
            println!("{}", ui::pick(&project.example, &names, *new)?);
        }

        Cmd::Agent { .. }
        | Cmd::Config
        | Cmd::Describe { .. }
        | Cmd::Envrc { .. }
        | Cmd::Local
        | Cmd::Location { .. } => {
            unreachable!("handled above")
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_stored_names_are_refused() {
        let pair = |n: &str| (n.to_string(), "v".to_string());
        assert!(check_stored_names(&[pair("GOOD"), pair("_OK2")]).is_ok());
        for bad in ["A=1; touch /tmp/x; export B", "API key", "", "1A"] {
            let err = check_stored_names(&[pair("GOOD"), pair(bad)]).unwrap_err();
            assert!(err.to_string().contains(&format!("{bad:?}")), "{bad}");
        }
    }
}
