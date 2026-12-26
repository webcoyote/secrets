//! secrets: manage a project's settings and secrets with one of three
//! methods (see README.md), chosen by --method or $SECRETS_METHOD:
//!
//!   file         .env, a link to .git/secrets_/.env (plain text, mode 600)
//!   environment  a 1Password Environment, one secret per setting
//!   document     a 1Password document, one concealed field per setting
//!
//! example.env lists every setting and explains each one, whichever method
//! stores the values. Secret values never appear in command arguments or
//! temporary files: they travel through pipes.

mod document;
mod environment;
mod file;
mod settings;
mod store;
mod ui;

use std::collections::HashSet;
use std::io::IsTerminal;
use std::os::unix::process::CommandExt;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

use crate::settings::{Project, is_name, sh_quote, source_values};
use crate::store::Store;

#[derive(Parser)]
#[command(
    version,
    about = "Manage this project's settings and secrets: a .env file inside .git, a 1Password Environment, or a 1Password document"
)]
#[command(
    after_help = "example.env lists every setting and explains each one, whichever method stores the values."
)]
struct Cli {
    #[arg(
        short,
        long,
        env = "SECRETS_METHOD",
        default_value = "file",
        global = true,
        hide_possible_values = true,
        help = "file, environment (env) or document (doc)",
        long_help = "\
- file:        .env, a link to .git/secrets_/.env
- environment: 1Password Environment $ONEPASSWORD_ENVIRONMENT (or env)
- document:    1Password document $ONEPASSWORD_DOCUMENT in $ONEPASSWORD_VAULT (or doc)"
    )]
    method: Method,

    /// 1Password Environment, by name or ID (method environment)
    #[arg(
        short,
        long,
        env = "ONEPASSWORD_ENVIRONMENT",
        global = true,
        hide_env_values = true
    )]
    environment: Option<String>,

    /// 1Password vault holding the document (method document)
    #[arg(
        short,
        long,
        env = "ONEPASSWORD_VAULT",
        global = true,
        hide_env_values = true
    )]
    vault: Option<String>,

    /// 1Password document holding the settings (method document)
    #[arg(
        short,
        long,
        env = "ONEPASSWORD_DOCUMENT",
        global = true,
        hide_env_values = true
    )]
    document: Option<String>,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Method {
    /// .env, a link to .git/secrets_/.env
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
    /// Create the store from example.env, or add settings new to example.env
    ///
    /// file: create .git/secrets_/.env from example.env (mode 600), link
    /// ./.env to it, append settings new to example.env, and list the ones
    /// still empty. A plain ./.env is moved into place, never overwritten.
    ///
    /// environment, document: copy each setting into 1Password, taking values
    /// from .env if there is one, otherwise from example.env's defaults.
    /// Settings already in 1Password are kept.
    #[command(visible_alias = "setup")]
    Import {
        /// Overwrite settings already in 1Password with the values .env
        /// assigns (1Password methods only)
        #[arg(short, long)]
        force: bool,
    },

    /// List every setting: set, empty, missing or extra, with the first line
    /// of its explanation. Never prints values
    ///
    /// missing: in example.env but not stored (run import, or set it).
    /// extra: stored but not in example.env.
    List,

    /// Show a setting's explanation and whether it has a value
    Get {
        /// Setting name; without it, pick one
        name: Option<String>,
        /// Print only the value, for scripts: token="$(secrets get NAME --reveal)"
        #[arg(short, long)]
        reveal: bool,
    },

    /// Set a setting, after showing its explanation
    ///
    /// The value is read from a hidden prompt, or from stdin when piped, so
    /// it stays out of shell history and `ps`:
    ///     pbpaste | secrets set HOSTING_API_TOKEN
    ///
    /// file and document accept only settings listed in example.env (add
    /// new ones there, with a comment, first); environment accepts any name.
    Set {
        /// Setting name; without it, pick one
        name: Option<String>,
    },

    /// Print `export` lines for every setting, for .envrc: eval "$(secrets env)"
    ///
    /// Settings that aren't stored get their example.env default. Output
    /// holds secret values, so it won't print to a terminal.
    Env {
        /// Print example.env with op:// references in place of values (no
        /// secrets), for `op run --env-file=<(secrets env --refs) -- COMMAND`
        /// (method document only)
        #[arg(short, long, conflicts_with = "direnv")]
        refs: bool,

        /// For .envrc: eval "$(secrets env --direnv)". Also prints a
        /// `watch_file` line, so direnv reloads when example.env or .env
        /// changes, or `secrets set` or `secrets import` changes a setting.
        /// It comes first, so it still takes effect if loading fails.
        #[arg(short = 'D', long)]
        direnv: bool,
    },

    /// Run COMMAND with the settings in its environment (and only its)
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

    /// Print a setting's explanation from example.env
    Describe { name: String },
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

/// Every setting with its value: the stored value, else example.env's default.
fn resolve(project: &Project, store: &dyn Store) -> Result<Vec<(String, String)>> {
    let stored = store.stored()?;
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

fn run(cli: Cli) -> Result<()> {
    let project = Project::find()?;
    if let Cmd::Describe { name } = &cli.command {
        print!("{}", project.example.comment(name));
        return Ok(());
    }
    let store = open_store(&cli, &project)?;

    match &cli.command {
        Cmd::Import { force } => {
            store.import(*force)?;
            project.touch_stamp()?;
        }

        Cmd::List => {
            let stored = store.stored()?;
            for name in all_names(&project, &stored) {
                let status = match stored.iter().find(|(n, _)| *n == name) {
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
                let mut files = vec![project.example.path.clone(), project.stamp()?];
                files.extend(store.watch_files());
                let files: Vec<String> = files
                    .iter()
                    .map(|f| sh_quote(&f.to_string_lossy()))
                    .collect();
                println!("watch_file {}", files.join(" "));
                std::io::Write::flush(&mut std::io::stdout())?;
            }
            // Every value is read before any is printed: all or nothing
            let values = resolve(&project, store.as_ref())?;
            for (name, value) in values {
                println!("export {name}={}", sh_quote(&value));
            }
        }

        Cmd::Run { command } => {
            let values = resolve(&project, store.as_ref())?;
            let err = std::process::Command::new(&command[0])
                .args(&command[1..])
                .envs(values)
                .exec();
            return Err(exit(127, format!("{}: {err}", command[0])));
        }

        Cmd::Pick { new } => {
            let names = all_names(&project, &store.stored()?);
            println!("{}", ui::pick(&project.example, &names, *new)?);
        }

        Cmd::Describe { .. } => unreachable!("handled above"),
    }
    Ok(())
}
