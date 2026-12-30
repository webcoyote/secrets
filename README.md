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

Keep a project's settings and secrets (API tokens, passwords) out of git.

| Method | Where the values live |
|---|---|
| `file` | `.git/secrets_/.env` (an uncommitted file) |
| `document` (or `doc`) | A 1Password document |
| `environment` (or `env`) | A 1Password Environment |

The file `example.env` describes every setting and `secrets` shows those
explanations wherever you choose or change a setting.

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

[INSTALL.md](INSTALL.md) includes other ways to install, including Windows.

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
   comment. `example.env` holds only comments, blank lines and `NAME=VALUE`
   lines. A value is plain text, `'...'` or `"..."`, and may use `$NAME` or
   `${NAME}`. `secrets` reads the file itself and never runs it, so a
   change to it (a pull request, a branch you check out) can't run a
   command: it refuses a file with anything else, such as `$(command)`.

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

A git repository may contain multiple levels of directories that include
`example.env` and `.envrc` files. `secrets` will load the nearest one up
from the current directory up to the top of the git repo.

## Commands

`--method` (`-m`) or `$SECRETS_METHOD` chooses the method (default `file`).
The 1Password methods name their store with `-e`/`$ONEPASSWORD_ENVIRONMENT`,
or `-v`/`$ONEPASSWORD_VAULT` and `-d`/`$ONEPASSWORD_DOCUMENT`.

| Command | Does |
|---|---|
| `secrets import [-f]` | Create/update the store from `example.env`, and add settings to it. `-f` overwrites existing 1Password values with those an `.env` file defines |
| `secrets list` | Show secrets names and descriptions, but not values |
| `secrets get [NAME] [-r]` | Describe a setting and whether it has a value; `-r` prints only the value, for scripts |
| `secrets set [NAME]` | Show the explanation, then read the value |
| `secrets env` | Print `export` lines; refuses to print to a terminal |
| `secrets env -D` | The same, after a `watch_file` line, for `.envrc` |
| `secrets env -r` | Method `document`: `example.env` with `op://` references |
| `secrets run -- COMMAND` | Run one command with the settings in its environment |
| `secrets describe NAME` | Print a setting's explanation |
| `secrets envrc [-s SCOPE]` | Print a `.envrc` block that loads the settings into the shell, or with `-s command` only configures `secrets` for `secrets run` |
| `secrets location` | Print the `file` method's settings file path, or nothing if there's none (or with a 1Password method) |
| `secrets location --name` | Print the name of this project's files outside the repo, for scripts that keep their own |
| `secrets location --watch` | Print the files `secrets env --direnv` watches, one per line |
| `secrets agent status` / `stop` | Show what `secrets agent` holds (never values), or drop everything and stop it (see `SECRETS_CACHE`) |
| `secrets config` | List the variables `secrets` reads that you can set (`SECRETS_CACHE`, `OP_ACCOUNT`...), with their values or defaults; flags invalid ones |
| `secrets local` | Print a sample `.envrc.local`, for settings kept out of git such as `OP_ACCOUNT` |

Examples:

```bash
secrets list
pbpaste | secrets set HOSTING_API_TOKEN
TOKEN="$(secrets get HOSTING_API_TOKEN -r)"
SECRETS_METHOD=environment secrets run -- ./deploy
op run --env-file=<(secrets -m doc env --refs) -- ./deploy
```

## Loading settings with direnv

`secrets envrc -m doc -v Private -d myproject` prints a block like this:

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

# With SECRETS_CACHE=remote, reload when OP_BIOMETRIC_UNLOCK_ENABLED switches
# between the Mac and a phone. The secrets repo's docs/is-remote.lua sets it in
# this file for the Rex terminal; direnv sources the file before .envrc.
if [[ "${SECRETS_CACHE:-}" == "remote" ]]; then
    watch_file "${XDG_CONFIG_HOME:-$HOME/.config}/direnv/lib/is-remote.sh"
fi

# Load the settings into this shell. With SECRETS_CACHE=remote in .envrc.local,
# when you work from a phone (OP_BIOMETRIC_UNLOCK_ENABLED=0) secrets asks for
# the 1Password password once, then keeps the values in memory (secrets agent)
# until they expire. direnv loads the settings again after `secrets set` or
# `secrets import`, and when the values expire. If you change a value in the
# 1Password app, use `direnv reload`.
eval "$(secrets env --direnv)"
```

### Settings only for this machine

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

# SECRETS_CACHE selects when the 1Password methods keep the values in memory
# (in `secrets agent`), so that 1Password does not ask for each load:
#   off     never (default)
#   remote  when Touch ID cannot reach you (OP_BIOMETRIC_UNLOCK_ENABLED=0)
#   always  always
# The values expire after SECRETS_CACHE_IDLE without use (default 30m), or
# SECRETS_CACHE_MAX after secrets got them (default 2h).
# export SECRETS_CACHE=remote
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

### Working from a phone or another device

With the 1Password methods, `op` unlocks with Touch ID on the Mac. When you
work in a terminal on the Mac from another device, such as a phone, Touch ID
can't reach you, so `op` asks for the 1Password password instead.

`SECRETS_CACHE` makes `secrets env` and `secrets run` keep the values in
memory for a while, so you type the password less often. Set it in
`.envrc.local` or your shell profile:

| `SECRETS_CACHE` | Keeps the values |
|---|---|
| `off` (default; also unset or empty) | Never |
| `remote` | When Touch ID can't reach you: `OP_BIOMETRIC_UNLOCK_ENABLED=0` |
| `always` | Always, which also saves Touch ID prompts on the Mac |

The first load signs in with the password, gets the values, and gives a
copy to `secrets agent`, a process that holds them in memory. Whenever
`OP_BIOMETRIC_UNLOCK_ENABLED=0`, every `secrets` command that asks 1Password
runs `op signin` itself first, and keeps the session to itself: it never
reaches the shell. Later loads get the values from the agent without asking
1Password. A copy expires after `SECRETS_CACHE_IDLE` without use (default
`30m`), or `SECRETS_CACHE_MAX` after it was fetched (default `2h`),
whichever is first. Durations are written like `90s`, `30m`, `2h` or
`1h30m`.

- Idle expiry only drops the agent's copy: shells that loaded the settings
  keep them, and the next shell asks again.
- At the maximum, the agent also rewrites the file direnv watches, so every
  shell reloads and asks again.
- `secrets set` and `secrets import` drop the copy, so the next load gets
  the new values.
- With `remote`, a load on the Mac (Touch ID available) drops the copy.
- The `file` method is never cached: it has no password to save.

`secrets` starts the agent when it first has values to keep, and the agent
stops once it holds nothing. Versions of `secrets` that speak the same
protocol share one agent; others run their own beside it, and `set` and
`import` clear the copy from each. `secrets agent status` shows what it holds
(never values), and `secrets agent stop` drops everything. The agent runs
only on macOS and Linux.

What sets `OP_BIOMETRIC_UNLOCK_ENABLED`, which 1Password's `op` also reads,
is up to you. [`is-remote.lua`](docs/is-remote.lua) sets it for the Rex
terminal, in a file direnv loads before every `.envrc`, and the block
`secrets envrc` prints reloads when it changes, if `SECRETS_CACHE=remote`.
With another terminal, or over SSH, set it your own way.

What the agent protects, and what it doesn't:

- Values are never written to disk. The agent encrypts them in memory
  (XChaCha20-Poly1305) with a random key it makes at start-up and never
  writes out. The key is in memory that's locked, so it's never swapped,
  and on Linux left out of core dumps. So swap, or a crash dump written by
  systemd-coredump or apport, holds only ciphertext. The agent also turns
  off core dumps and refuses debuggers where the system allows.
- Values are in plain text only briefly, while a request is answered, and
  are then overwritten.
- Its socket is in a directory only you can use, and it answers only your
  user. Any program running as you can still ask it for the values, as it
  could read a file of yours.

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

## Developing

```bash
scripts/setup        # install Rust, build, create this repo's sample .env
scripts/build        # rebuild target/release/secrets if the source changed
scripts/run ARGS     # rebuild if needed, then run it
cargo test
```

> [!NOTE]
> This tool was created based on exploratory work done in
> [env-secrets-compared](https://github.com/webcoyote/env-secrets-compared):
> it compares the three methods (security, offline use, sharing, editing) and
> does the same with short shell scripts and no build step.

## License

[Apache License 2.0](LICENSE) © 2026 Patrick Wyatt
