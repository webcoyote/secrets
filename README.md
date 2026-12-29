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
| `file` | `.git/secrets_/.env`, or a directory you choose (plain text, mode 600) |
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

On macOS or Linux, with [Homebrew](https://brew.sh):

```bash
brew install webcoyote/secrets/secrets
```

With [Rust](https://rustup.rs) installed, you can also build it:

```bash
cargo install --locked --git https://github.com/webcoyote/secrets
```

[INSTALL.md](INSTALL.md) includes other ways to install.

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
`.git/secrets_/DIR/.env` (or, with `SECRETS_LOCATION=home`,
`~/.local/state/secrets/REPO-DIR-HASH.env`). With the
1Password methods, give each project its own document or Environment:
`secrets envrc` names it after the repo and the project's directory, such as
`myrepo-web-api` for `web/api`.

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
| `secrets location` | Print the `file` method's settings file path, or nothing if there's none (or with a 1Password method) |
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
# The command `secrets envrc` created this file. direnv uses this script to
# load secrets into the shell environment. example.env describes each setting.
export SECRETS_METHOD=document
export ONEPASSWORD_VAULT=Private
export ONEPASSWORD_DOCUMENT=myproject

# .envrc.local contains personal settings for this computer, for example
# SECRETS_LOCATION or OP_ACCOUNT. To create .envrc.local use `secrets local`.
source_env_if_exists .envrc.local

if ! has secrets; then
    log_error "secrets not found: install it to load this project's settings"
    return 0
fi

# Load the settings into this shell. direnv loads the settings again after
# `secrets set` or `secrets import`. If you change a value in the 1Password
# app, use `direnv reload`.
eval "$(secrets env --direnv)"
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

The block loads `.envrc.local`, if there is one, after it sets the method
and 1Password names and before it loads the settings, so it can override
them. It's for settings that belong to you rather than the
project. `secrets local` prints a sample:

```bash
# The command `secrets local` created this file. It contains personal settings
# for this computer which override .envrc. Do not store this file in git.

# OP_ACCOUNT is the 1Password account that `op` uses. Set it if you sign in to
# more than one account. The value is a sign-in address, an account UUID or
# a user ID. To show these values, use `op account list`. Individual and
# family accounts use my.1password.com. A business account has a different
# address, for example yourco.1password.com.
export OP_ACCOUNT=my.1password.com

# SECRETS_LOCATION selects where the file method keeps the settings:
#   git    in the .git directory of the repo (default)
#   home   in $XDG_STATE_HOME/secrets (default: ~/.local/state/secrets).
# If you change SECRETS_LOCATION, the secrets tool does not move the
# settings. Until you move the settings, secrets commands stop and show the
# mv command that moves them.
# export SECRETS_LOCATION=home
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

`SECRETS_LOCATION=home` moves the `file` method's settings out of `.git`
(see [Storing the file elsewhere](#storing-the-file-elsewhere)). Where you
keep secrets is your choice, not the project's, so it belongs here (or in
your shell profile, for every repo).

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
# The command `secrets envrc --scope command` created this file. direnv uses
# this script to configure the secrets tool, but does not load secrets into
# the shell environment. example.env describes each setting.
export SECRETS_METHOD=document
export ONEPASSWORD_VAULT=Private
export ONEPASSWORD_DOCUMENT=myproject

# .envrc.local contains personal settings for this computer, for example
# SECRETS_LOCATION or OP_ACCOUNT. To create .envrc.local use `secrets local`.
source_env_if_exists .envrc.local

# This file does not load the settings into this shell. Programs that you
# start from this shell cannot read the settings. Examples are editors,
# install scripts and AI agents. To give the settings to one command, use:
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

#### Storing the file elsewhere

`.git/secrets_/.env` lives wherever the repo does. When others can reach
the repo, such as sandboxed users of a shared folder, keep the settings in
your home directory instead with `$SECRETS_LOCATION`:

| `SECRETS_LOCATION` | Settings file |
|---|---|
| `git` (default; also unset or empty) | `.git/secrets_/.env` |
| `home` | `$XDG_STATE_HOME/secrets/REPO-HASH.env`, or `~/.local/state/secrets/REPO-HASH.env` when `XDG_STATE_HOME` isn't set |

Where you keep secrets is your choice, not the project's, so set it outside
the committed `.envrc`:

| For | Set |
|---|---|
| Every repo on this machine | `export SECRETS_LOCATION=home` in your shell profile |
| One repo | The same line in its `.envrc.local` |
| Every repo but one | `home` in your shell profile, `export SECRETS_LOCATION=git` in that repo's `.envrc.local` |
| One command | `SECRETS_LOCATION=home secrets run -- COMMAND` |

The state directory is per machine: unlike `~/.config`, it isn't usually
synced or kept in a dotfiles repo. To use another directory, such as an
encrypted volume, set `XDG_STATE_HOME`.

One directory serves every repo: each settings file is named for its repo,
as `REPO-HASH.env`, where `REPO` is the repo's directory name and `HASH` is
the first 32 hex digits of the SHA-256 of its path. A project in
subdirectory `DIR` gets `REPO-DIR-HASH.env`, hashing the project's path.
Worktrees share the main repo's file. Next to each is `REPO-HASH.changed`
(which direnv watches). The script below prints the file's name:

```bash
repo="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
echo "$(basename "$repo")-$(printf '%s' "$repo" | shasum -a 256 | cut -c1-32).env"
```

`import` creates the directory (mode 700). Changing `SECRETS_LOCATION`
doesn't move existing settings: while the settings file is in the other
location and not the chosen one, every command stops and prints the `mv`
command that moves it. Moving or renaming the repo changes the file's
name; move the file yourself, or run `import` again.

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
