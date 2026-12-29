<a href="https://www.codeofhonor.com/projects/secrets/"><img src="https://www.codeofhonor.com/images/projects/secrets.webp" alt="secrets" height="120" align="left"></a>

<h3 align="center">secrets: keep a project's settings and secrets out of git</h3>
<p align="center">One command whichever way you store them: a .env file inside .git, a 1Password Environment, or a 1Password document.</p>

<p align="center">
  <a href="https://www.codeofhonor.com/projects/secrets/">Website</a>
  ·
  <a href="#contents">Documentation</a>
  ·
  <a href="SECURITY.md">Security</a>
  ·
  <a href="https://github.com/webcoyote/secrets/releases">Download</a>
</p>

<br clear="left">

Keep a project's settings and secrets (API tokens, passwords) out of git,
with one command whichever way you store them:

| Method | Where the values live |
|---|---|
| `file` | `.git/secrets_/.env` (plain text, mode 600) |
| `environment` (or `env`) | A 1Password Environment, one secret per setting |
| `document` (or `doc`) | A 1Password document (Secure Note), one concealed field per setting |

In every method, the committed `example.env` lists every setting, explains
each one in the comment above it, and gives its default. `secrets` shows
those explanations wherever you choose or change a setting.

> [!NOTE]
> This tool was created based on exploratory work done in
> [env-secrets-compared](https://github.com/webcoyote/env-secrets-compared):
> it compares the three methods (security, offline use, sharing, editing) and
> does the same with short shell scripts and no build step.

> [!NOTE]
> Some folks may prefer not to run a binary application to manage their
> secrets. This repo also contains bash scripts (bash 3.2+) that implement
> the same behavior: `fsecrets` (file), `esecrets` (environment) and
> `dsecrets` (document).

## Contents

- [Install](#install)
- [Set up a project](#set-up-a-project)
- [Commands](#commands)
- [Loading settings with direnv](#loading-settings-with-direnv)
- [Methods](#methods)
- [Security](#security)
- [Agent skill](#agent-skill)
- [Developing](#developing)
- [License](#license)

## Install

Each [release](https://github.com/webcoyote/secrets/releases) has a
prebuilt `secrets` for macOS, Linux and Windows (x86-64 and ARM64), and
`fsecrets`, `esecrets` and `dsecrets`: the three methods as bash scripts,
which share `secrets-lib.sh`. With [Rust](https://rustup.rs) installed, you can also build it:

```bash
cargo install --locked --git https://github.com/webcoyote/secrets
```

[INSTALL.md](INSTALL.md) has commands to download, check and install each
one, the other tools `secrets` uses (bash, git, and the 1Password CLI for
the 1Password methods), and how to unlock 1Password with Touch ID.

## Set up a project

1. Write `example.env`, one setting per line, each explained by a comment:

   ```bash
   # Hosting provider API token (read/write), from the provider's API settings
   HOSTING_API_TOKEN=

   # Admin login for the dashboard
   ADMIN_USER=admin
   ADMIN_PASSWORD=
   ```

   A comment covers the settings below it, up to the next blank line or
   comment.

2. Choose a method and create the store:

   ```bash
   secrets -m doc -v Private import    # or -m file, or -m env
   ```

   `import` takes values from an existing `.env` if there is one, otherwise
   from `example.env`'s defaults. Run it again after adding settings to
   `example.env`: it adds the new ones and keeps existing values. It warns
   about settings in `.env` that `example.env` doesn't list: `-m env` imports
   them anyway, `-m doc` leaves them out until `example.env` lists them, and
   `-m file` keeps them in `.env`.

3. Have direnv load the settings:

   ```bash
   secrets -m doc -v Private envrc >> .envrc
   direnv allow
   ```

   If you have more than one 1Password account, say which one this project
   uses in `.envrc.local` (see [Settings for this machine](#settings-for-this-machine)):

   ```bash
   secrets local > .envrc.local    # then edit OP_ACCOUNT
   ```

4. Keep settings files out of git, in `.gitignore`:

   ```gitignore
   .env*
   !.envrc
   ```

### Several projects in one repo

A project is the directory with `example.env`: `secrets` uses the nearest
one from the current directory up to the top of the git repo. So a repo can
hold several projects, each in its own directory with its own `example.env`
and `.envrc`, and commands work from any directory below one.

With the `file` method, each project's settings are stored apart, in
`.git/secrets_/DIR/.env`. With the 1Password methods, give each project its
own document or Environment: `secrets envrc` names it after the repo and the
project's directory, such as `myrepo-web-api` for `web/api`.

## Commands

`--method` (`-m`) or `$SECRETS_METHOD` chooses the method (default `file`).
The 1Password methods name their store with `-e`/`$ONEPASSWORD_ENVIRONMENT`,
or `-v`/`$ONEPASSWORD_VAULT` and `-d`/`$ONEPASSWORD_DOCUMENT`.

| Command | Does |
|---|---|
| `secrets import [-f]` | Create the store from `example.env`, or add settings new to it. `-f` overwrites 1Password values with those `.env` assigns |
| `secrets list` | Every setting: `set`, `empty`, `missing` or `extra`, with the first line of its explanation. Never prints values |
| `secrets get [NAME] [-r]` | A setting's explanation and whether it has a value; `-r` prints only the value, for scripts |
| `secrets set [NAME]` | Show the explanation, then read the value from a hidden prompt or a pipe |
| `secrets env` | Print `export` lines; refuses to print to a terminal |
| `secrets env -D` | The same, after a `watch_file` line, for `.envrc` |
| `secrets env -r` | Method `document`: `example.env` with `op://` references (no secrets) |
| `secrets run -- COMMAND` | Run one command with the settings in its environment |
| `secrets pick [-n]` | Pick a setting and print its name |
| `secrets describe NAME` | Print a setting's explanation |
| `secrets envrc [-s SCOPE]` | Print a `.envrc` block that loads the settings into the shell, or with `-s command` only configures `secrets` for `secrets run` |
| `secrets local` | Print a sample `.envrc.local`, for settings kept out of git such as `OP_ACCOUNT` |

Without NAME, `get` and `set` show a picker. `set` accepts only settings in
`example.env` (add new ones there, with a comment, first), except with the
`environment` method.

```bash
secrets list
pbpaste | secrets set HOSTING_API_TOKEN
token="$(secrets get HOSTING_API_TOKEN -r)"
SECRETS_METHOD=environment secrets run -- ./deploy
op run --env-file=<(secrets -m doc env --refs) -- ./deploy
```

`env` and `run` give every setting in `example.env` a value: the stored one,
or else `example.env`'s default. They also include stored settings that
`example.env` doesn't list.

## Loading settings with direnv

`secrets envrc` prints a block like this, with the method and names you give:

```bash
export SECRETS_METHOD=document
export ONEPASSWORD_VAULT=Private
export ONEPASSWORD_DOCUMENT=myproject

# .envrc.local, kept out of git, holds settings for this machine, such as
# OP_ACCOUNT (the 1Password account). `secrets local` prints a sample.
source_env_if_exists .envrc.local

if has secrets; then
    eval "$(secrets env --direnv)"
else
    log_error "secrets not found: install it to load this project's settings"
fi
```

`secrets env --direnv` first prints a `watch_file` line, so direnv reloads
when `example.env` or the `file` method's settings file changes, or when `secrets set` or
`secrets import` changes a setting (they rewrite `.git/secrets_/changed`,
which holds no secrets: 1Password has no file to watch). After changes in
the 1Password app, run `direnv reload`. The `watch_file` line comes before
the settings are read, so it still applies if reading fails; the settings
are printed all together or not at all. If 1Password is locked and you
cancel, direnv shows the error and loads no settings.

### Settings for this machine

The block loads `.envrc.local`, if there is one, after its own settings, so
it can override them. It's for settings that belong to you rather than the
project. `secrets local` prints a sample:

```bash
export OP_ACCOUNT=my.1password.com
```

`OP_ACCOUNT` tells `op` which 1Password account to use. You need it when you
are signed in to more than one account, such as a personal one and a
business one, and both have a vault with the same name. Without it, `op`
usually uses the account you signed in to most recently. The value is a
sign-in address (`my.1password.com` for individual and family accounts,
`yourco.1password.com` for a business), an account UUID or a user ID:
`op account list` shows them. None of these is a credential, but a business
address shows where you work, so keep `.envrc.local` out of git (`.env*` in
`.gitignore` covers it). `secrets local` uses `$OP_ACCOUNT` if it's set.
direnv reloads when `.envrc.local` changes.

| | `.envrc` (direnv) | `secrets run -- COMMAND` |
|---|---|---|
| **Who can see the secrets** | Every program started from that shell | Only that command and its children |
| **Picks up changed values** | Automatically for `.git/secrets_/.env` and `secrets set`; otherwise after `direnv reload` | Every run |
| **Best for** | Many commands, mostly your own scripts | One or two programs, such as a dev server |

### Keeping secrets out of the shell

To give the settings only to the commands you choose, make the block with
`--scope command` (`-s command`):

```bash
secrets -m doc -v Private envrc --scope command >> .envrc
```

It sets the same method and 1Password names, so `secrets run`, `set` and
`list` work in the directory without flags, but loads no settings:

```bash
export SECRETS_METHOD=document
export ONEPASSWORD_VAULT=Private
export ONEPASSWORD_DOCUMENT=myproject

# .envrc.local, kept out of git, holds settings for this machine, such as
# OP_ACCOUNT (the 1Password account). `secrets local` prints a sample.
source_env_if_exists .envrc.local

# Settings are NOT loaded into this shell. Give them to one command at a time:
#   secrets run -- COMMAND ARGS...
if ! has secrets; then
    log_error "secrets not found: install it to run commands with this project's settings"
fi
```

Your editor, dependency install scripts and AI agents started from the shell
then don't get the secrets, and with the 1Password methods each
`secrets run` asks 1Password, so you approve each use. `.envrc` is
committed, so the scope applies to everyone who clones the project. The
default, `--scope shell`, prints the block shown at the start of this
section.

## Methods

### file

The settings file is `.git/secrets_/.env` (in a worktree, under the common
git directory), or `.git/secrets_/DIR/.env` for a project in subdirectory
`DIR`. `secrets` reads and writes it there directly. Because it's inside
`.git`, `git clean -fxd` can't delete it, git can't commit it, and every
worktree shares it: a new worktree needs no `import`.

`import` creates it from `example.env` (mode 600), appends settings new to
`example.env`, and lists the ones still empty. A plain `./.env` is moved
into place, never overwritten; if both exist and differ, it stops and asks
you to merge them. `set` refuses to replace a quoted value that spans
several lines. Edit `.git/secrets_/.env` in any editor too.

Nothing makes `./.env`. Since other tools (editors, dotenv loaders, Docker
Compose) would read a `./.env` in place of the settings file, every command
refuses while one exists, unless it is a link to the settings file: run
`import` to move a plain one into place, and delete anything else.

### environment

Each setting is a secret in the
[1Password Environment](https://www.1password.dev/environments) named by
`-e`/`$ONEPASSWORD_ENVIRONMENT` (a name or, if two share a name, an ID).
`import` creates the Environment if needed. A secret has no room for an
explanation; `example.env` stays the record.

### document

Each setting is a concealed field of one Secure Note, labelled with the
setting's name, in vault `-v`/`$ONEPASSWORD_VAULT`. `import` tags the note
`op-doc` and `secrets` never changes a note without that tag.

## Security

- Secret values never appear in command arguments (visible in `ps`) or
  temporary files: they travel through pipes.
- `secrets env` refuses to print to a terminal, and `list` and `get` never
  print values unless asked (`get -r`).
- Settings loaded by `.envrc` are in your shell's environment: every program
  started from it can read them. `secrets run` and `op run` limit them to
  one command.
- Moving secrets from a plain `.env` into 1Password doesn't remove old
  copies from backups. Rotate secrets that matter.

## Agent skill

[`skills/secrets/SKILL.md`](skills/secrets/SKILL.md) teaches coding agents
(Claude Code, and others that read Agent Skills) to use `secrets`: adding a
setting to `example.env` with an explanation, importing it, setting up a
project, and running commands with the settings, all without ever seeing or
printing a secret value. To set a value, the agent asks you to type it.

Install it for every project:

```bash
mkdir -p ~/.claude/skills/secrets
curl -fsSL https://raw.githubusercontent.com/webcoyote/secrets/main/skills/secrets/SKILL.md \
    -o ~/.claude/skills/secrets/SKILL.md
```

or for one project, in `.claude/skills/secrets/SKILL.md` there.

## Developing

```bash
scripts/setup        # install Rust, build, create this repo's sample .env
scripts/build        # rebuild target/release/secrets if the source changed
scripts/run ARGS     # rebuild if needed, then run it
cargo test
```

This repo's `example.env` is a sample to try the tool on, and `.envrc` puts
`target/release` on your `PATH` and loads the sample with the `file` method.

## License

[Apache License 2.0](LICENSE) © 2026 Patrick Wyatt
