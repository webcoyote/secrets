# Managing project secrets: .env files and 1Password documents & environments

An example project that compares three ways to store a project's settings
and secrets (API tokens, passwords) so they stay out of git, and in two of
the three, off disk entirely.

## TL;DR

| Method | Where the secrets live | Scripts |
|---|---|---|
| 1. `.env` file inside `.git` | `.git/secrets_/.env`, a plain file (mode 600), linked from `./.env` | `scripts/setup` |
| 2. 1Password Environment | One 1Password Environment, one secret per setting | `scripts/op-env-*` |
| 3. 1Password document | One 1Password document, one concealed field per setting; `example.env` explains each one | `scripts/op-doc-*` |

- **Simplest:** method 1. No extra tools, works offline, but the secrets are
  in a plain-text file on disk.
- **Easiest to manage in the 1Password app:** method 2. Each setting is
  its own secret in the 1Password Environments view, but lacks comments for secrets.
- **Easiest from the command line:** method 3. `example.env`
  stays the list of settings and their explanations, and the values live
  in 1Password.

In every method `example.env` lists every setting, and the real values are never committed.

## Contents

- [TL;DR](#tldr)
- [Requirements](#requirements)
- [Three methods](#three-methods)
  - [1. .env file inside .git](#1-env-file-inside-git)
  - [2. 1Password Environment](#2-1password-environment)
  - [3. 1Password document](#3-1password-document)
- [One tool for all three: secrets](#one-tool-for-all-three-secrets)
- [Pros, cons and tradeoffs](#pros-cons-and-tradeoffs)
  - [Comparison](#comparison)
  - [Loading settings: .envrc or op run](#loading-settings-envrc-or-op-run)
  - [Choosing](#choosing)
- [Files](#files)
- [License](#license)

## Requirements

| Tool | Needed for |
|---|---|
| [direnv](https://direnv.net) | Loading settings into your shell (`.envrc`); optional |
| [1Password CLI](https://developer.1password.com/docs/cli/) (`op`) 2.44+, with the desktop app integration | Methods 2 and 3 |
| [jq](https://jqlang.org) | Methods 2 and 3 |
| [Rust](https://rustup.rs) (`scripts/setup` installs it with rustup) | Building the `secrets` tool |
| [fzf](https://github.com/junegunn/fzf) | Optional: a searchable picker in `*-get` and `*-set` (otherwise a numbered menu) |

`.envrc` adds `scripts/` and the `secrets` tool (`secrets/target/release`)
to your `PATH`, so they can be run by name from anywhere in the repo.

`.envrc` chooses which method loads settings into your shell, and names the
1Password objects the scripts use:

```bash
export SECRETS_METHOD="file"           # file (method 1), environment (2) or document (3)
export ONEPASSWORD_ENVIRONMENT="foo"   # method 2
export ONEPASSWORD_VAULT="Private"     # method 3
export ONEPASSWORD_DOCUMENT="foo"      # method 3
```

`.envrc` loads the settings with `eval "$(secrets env --direnv)"`, so
`scripts/setup` must have built `secrets` first. After changing
`SECRETS_METHOD`, run `direnv allow`. If loading fails (for
example, 1Password is locked and you cancel), direnv shows an error and no
settings are loaded. The scripts for every method work whichever one
`SECRETS_METHOD` selects.

## Three methods

### 1. .env file inside .git

The real settings file is `.git/secrets_/.env`, and `./.env` is a relative
link to it. Because it's inside `.git`:

- `git clean -fxd` can't delete it.
- Every worktree of the repo shares one copy.
- Git can't commit it: git never tracks files inside `.git`. Committing the
  `./.env` link would store only its target path, not the settings.

The remaining risk is `./.env` being replaced by a plain copy of the file,
for example by `sed -i .env` or an editor that saves by replacing the file.
`.gitignore` ignores `.env*` (except `.envrc`) so such a copy isn't
committed either. The next `scripts/setup` run notices it: it removes a copy
that matches `.git/secrets_/.env`, and stops and asks you to merge one that
differs (but secrets could be in git history if the file was commmitted).

**Set up**

```bash
scripts/setup
```

`setup` creates `.git/secrets_/.env` from `example.env` (mode 600), links
`./.env` to it, and lists the settings that still need values. It moves an
existing plain `./.env` into place rather than overwriting it, and appends
settings that were added to `example.env` since the last run. It also
generates `HEALTH_TOKEN` if it's empty. Run it again at any time.

**Use**

Edit `.env` in any editor. With `SECRETS_METHOD="file"` (the default),
`.envrc` loads it into your shell, and reloads when it changes.

**Add a setting:** add it, with a comment, to `example.env`, then run
`scripts/setup` to append it to `.env`.

### 2. 1Password Environment

Each setting is a secret in a
[1Password Environment](https://www.1password.dev/environments) named by
`$ONEPASSWORD_ENVIRONMENT`. Nothing is stored on disk.

**Set up**

```bash
op-env-import
```

`op-env-import` creates the Environment if needed and adds each setting in
`example.env`, taking values from `.env` if there is one and otherwise from
`example.env`'s defaults. Run it again after adding settings to
`example.env`: it adds the new ones and keeps existing values. `--force`
overwrites existing settings with the values that `.env` assigns, and leaves
the rest alone.

**Use**

| Command | Does |
|---|---|
| `op-env-list` | List the settings; secret values hidden |
| `op-env-list --reveal --format=dotenv` | Print everything as `.env` text |
| `op-env-get [NAME] [--reveal]` | Show one setting |
| `op-env-set [NAME]` | Set a setting, creating it if missing |
| `op-env-pick` | Pick a setting name (used by `get` and `set`) |

Without NAME, `op-env-get` and `op-env-set` show a picker; `op-env-set` also
accepts a new name. `op-env-set` reads the value from a hidden prompt or a
pipe (`pbpaste | op-env-set API_TOKEN` on macOS), never from the command line.
Options after the name, such as `--reveal` and `--format`, go to `op`.

To load the settings into your shell, set `SECRETS_METHOD="environment"` in
`.envrc`. direnv reloads after `secrets set` or `secrets import`; after
`op-env-set`, or a change in the 1Password app, run `direnv reload`.

Or give them to one command only (`op run` needs the Environment's ID, from
`op environment list`):

```bash
op run --environment <id> -- COMMAND
```

**Limits**

- A secret has only a name, a value, and a concealed flag: there's nowhere
  to explain what a setting is for. Keep `example.env` as that record.
- The 1Password app can also expose an Environment as a "local `.env` file"
  (a named pipe that 1Password fills on each read), for tools that read
  `.env` themselves. `op` has no command for it; set it up in the app.

### 3. 1Password document

Each setting is a concealed field of one 1Password document,
`$ONEPASSWORD_DOCUMENT` in `$ONEPASSWORD_VAULT`, labelled with the setting's
name. (In 1Password's own terms the document is a Secure Note item, managed
with `op item`, not a file uploaded with `op document`.) `example.env` stays
the committed list of settings and explains each one, and the scripts show
those explanations wherever you choose or change a setting. Nothing is
stored on disk.

**Set up**

```bash
op-doc-import
```

`op-doc-import` creates the document from `example.env`, taking values from
`.env` if there is one and otherwise from `example.env`'s defaults. It tags
the document `op-doc` and won't change one without that tag. Run it again
after adding settings to `example.env`: it adds the new ones and keeps
existing values. `--force` overwrites existing settings with the values that
`.env` assigns, and leaves the rest alone.

**Use**

| Command | Does |
|---|---|
| `op-doc-list` | Every setting: `set`, `empty`, `missing` or `extra`, with the first line of its explanation. Never prints values |
| `op-doc-get [NAME]` | A setting's explanation and whether it has a value |
| `op-doc-get NAME --reveal` | Only the value, read with its `op://` reference, for scripts |
| `op-doc-set [NAME]` | Show the explanation, then set the value |
| `op-doc-pick` | Pick a setting; fzf shows each one's explanation as you move through the list |
| `op-doc-env` | Print `export` lines, for `.envrc`; refuses to print to a terminal |
| `op-doc-env --refs` | Print `example.env` with `op://` references in place of values (no secrets) |

`op-doc-set` reads the value from a hidden prompt or a pipe, and only
accepts settings listed in `example.env`, so every setting stays explained.

To load the settings into your shell, set `SECRETS_METHOD="document"` in
`.envrc`. direnv reloads after `secrets set` or `secrets import`; after
`op-doc-set`, or a change in the 1Password app, run `direnv reload`.
Settings in `example.env` that aren't in 1Password yet get their
`example.env` defaults.

Or give them to one command only:

```bash
op run --env-file=<(op-doc-env --refs) -- COMMAND
```

## One tool for all three: secrets

`secrets` (Rust, in `secrets/`) does what the scripts do, with the same
commands for every method. `--method` (`-m`) or `$SECRETS_METHOD` chooses
the method: `file`, `environment` (or `env`) or `document` (or `doc`).
`scripts/setup` builds it, and `scripts/build` rebuilds it. `.envrc` puts
it on your `PATH`; `scripts/run ARGS` rebuilds it if needed and runs it.

| Command | Does |
|---|---|
| `secrets import [--force]` | Method 1: what `scripts/setup` does to `.env`. Methods 2 and 3: what `op-env-import` / `op-doc-import` do |
| `secrets list` | Every setting: `set`, `empty`, `missing` or `extra`, with the first line of its explanation. Never prints values |
| `secrets get [NAME] [--reveal]` | A setting's explanation and whether it has a value; `--reveal` prints only the value |
| `secrets set [NAME]` | Show the explanation, then read the value from a hidden prompt or a pipe |
| `secrets env` | Print `export` lines; refuses to print to a terminal |
| `secrets env --direnv` | The same, after a `watch_file` line, for `.envrc` |
| `secrets env --refs` | Method 3: `example.env` with `op://` references (no secrets) |
| `secrets run -- COMMAND` | Run one command with the settings in its environment |
| `secrets pick` | Pick a setting (fzf, with explanations, or a numbered menu) |
| `secrets envrc` | Print a `.envrc` block for the method and 1Password names given: `secrets -m doc -v Private envrc >> .envrc` |

```bash
secrets -m document list
pbpaste | secrets set HOSTING_API_TOKEN
SECRETS_METHOD=environment secrets run -- ./deploy
```

With any method, `eval "$(secrets env --direnv)"` in `.envrc` loads the
settings, which is what this repo's `.envrc` does. `secrets envrc` prints that line
for another project, with the settings that choose the method and name the
1Password objects. The `watch_file` line makes direnv
reload when `example.env` or `.env` changes, or when `secrets set` or
`secrets import` changes a setting (they rewrite `.git/secrets_/changed`,
which holds no secrets: 1Password has no file to watch). It's printed before
the settings are read, so it still applies if reading fails; the settings
are printed all together or not at all.

How it differs from the scripts:

- `secrets env` and `secrets run` give every setting in `example.env` a
  value: the stored one, or else `example.env`'s default. They also include
  stored settings that `example.env` doesn't list.
- With method 1, `secrets set` edits `.git/secrets_/.env` itself, not the
  `./.env` link. It refuses to replace a quoted value that spans several
  lines.
- `secrets import` doesn't generate `HEALTH_TOKEN`: that's specific to this
  project and stays in `scripts/setup`.
- It doesn't need `jq`. Like the scripts, it reads `.env` and `example.env`
  by having bash source them.

## Pros, cons and tradeoffs

### Comparison

| | 1. `.env` in `.git` | 2. 1Password Environment | 3. 1Password document |
|---|---|---|---|
| **Plain text on disk** | Yes (mode 600) | No | No |
| **Works offline, without 1Password** | Yes | No | No |
| **Extra tools** | None | `op`, `jq` | `op`, `jq` |
| **Explanation of each setting** | Comments in `.env` and `example.env` | Only in `example.env`; scripts don't show it | In `example.env`; scripts show it |
| **Edit a value** | Any editor | `op-env-set`, or the app | `op-doc-set`, or the app |
| **Sharing with others** | Copy the file by hand | Share the Environment | Share the vault the document is in |
| **New machine or clone** | Copy `.env` by hand | Sign in to 1Password | Sign in to 1Password |
| **Every worktree sees the same values** | Yes | Yes | Yes |
| **Adding a setting** | `example.env`, then `setup` | `example.env`, then `op-env-import` or `op-env-set` | `example.env`, then `op-doc-import` or `op-doc-set` |
| **Tools that read `.env` themselves** | Work | Work through the app's local `.env` pipe | Work only if they also read environment variables |
| **Unlock prompts** | None | Touch ID when the `op` session has expired | Same as 2 |

About unlock prompts: with the desktop app integration, one approval covers
a terminal window for about 10 minutes of inactivity, up to 12 hours.

**Security notes that apply to every method**

- Settings loaded by `.envrc` are in your shell's environment: every program
  started from that shell can read them, and `env` prints them. `op run`
  limits them to one command, and hides their values in its output.
- Moving secrets from a plain `.env` into 1Password doesn't remove old
  copies from backups such as Time Machine. Rotate secrets that matter.
- The scripts never pass a secret value as a command-line argument (visible
  in `ps`) or write one to a temporary file: values travel through pipes.

### Loading settings: .envrc or op run

Where the settings are stored and how a program receives them are separate
choices:

| | `.envrc` (direnv) | `op run -- COMMAND` |
|---|---|---|
| **Who can see the secrets** | Every program started from that shell | Only that command and its children |
| **Picks up changed values** | Automatically for `.env` and `secrets set`; otherwise after `direnv reload` | Every run |
| **Secrets in the command's output** | Shown | Hidden |
| **Best for** | Many commands, mostly your own scripts | One or two programs, such as a dev server |

Method 1 loads with `.envrc` only. Methods 2 and 3 support both.

### Choosing

- **Working alone, offline, or without 1Password:** method 1.
- **Settings edited mostly in the 1Password app, or shared with a team
  through an Environment:** method 2.
- **You want each setting explained where you edit it, and the list of
  settings reviewed in git:** method 3.
- **Tools that insist on reading a `.env` file:** method 1, or method 2 with
  the app's local `.env` pipe.

## Files

| Path | Purpose |
|---|---|
| `example.env` | Every setting, with a comment explaining it. Committed |
| `.env` | Link to `.git/secrets_/.env` (method 1). Never committed |
| `.gitignore` | Ignores `.env*` except `.envrc`, so settings files aren't committed by `git add` |
| `.envrc` | Adds `scripts/` and `secrets` to `PATH`, chooses the method and names the 1Password objects, loads settings with `secrets env --direnv` |
| `scripts/setup` | Method 1: create and update `.git/secrets_/.env` |
| `scripts/op-env-*` | Method 2: manage settings in a 1Password Environment |
| `scripts/op-doc-*` | Method 3: manage settings as fields of a 1Password document |
| `scripts/op-doc-lib.sh` | Code shared by the `op-doc-*` scripts |
| `secrets/` | The `secrets` tool (Rust): all three methods in one command |

## License

[Apache License 2.0](LICENSE) © 2026 Patrick Wyatt
