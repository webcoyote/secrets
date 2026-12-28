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
| `file` | `.env`, a link to `.git/secrets_/.env` (plain text, mode 600) |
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
prebuilt `secrets` for macOS, Linux and Windows (x86-64 and ARM64), and a
`SHA256SUMS` file to check the downloads against. The commands below
install the latest one in `~/.local/bin` (on Windows,
`%LOCALAPPDATA%\Programs\secrets`); make sure that directory is on your
`PATH`. Run them again to upgrade.

### macOS

```bash
(
set -e
tag=$(curl -fsSLo /dev/null -w '%{url_effective}' https://github.com/webcoyote/secrets/releases/latest)
tag=${tag##*/}
name=secrets-$tag-$(uname -m | sed 's/arm64/aarch64/')-apple-darwin
cd "$(mktemp -d)"
curl -fsSLO "https://github.com/webcoyote/secrets/releases/download/$tag/$name.tar.gz"
curl -fsSLO "https://github.com/webcoyote/secrets/releases/download/$tag/SHA256SUMS"
shasum -a 256 -c --ignore-missing SHA256SUMS
tar -xzf "$name.tar.gz"
mkdir -p ~/.local/bin
install -m 755 "$name/secrets" ~/.local/bin/
)
secrets --version
```

If you download the archive with a browser instead, macOS quarantines it
and refuses to run the unsigned binary; clear that with
`xattr -d com.apple.quarantine ~/.local/bin/secrets`.

### Linux

The Linux builds are static (musl), so they run on any distribution.

```bash
(
set -e
tag=$(curl -fsSLo /dev/null -w '%{url_effective}' https://github.com/webcoyote/secrets/releases/latest)
tag=${tag##*/}
name=secrets-$tag-$(uname -m)-unknown-linux-musl
cd "$(mktemp -d)"
curl -fsSLO "https://github.com/webcoyote/secrets/releases/download/$tag/$name.tar.gz"
curl -fsSLO "https://github.com/webcoyote/secrets/releases/download/$tag/SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS
tar -xzf "$name.tar.gz"
mkdir -p ~/.local/bin
install -m 755 "$name/secrets" ~/.local/bin/
)
secrets --version
```

### Windows

In PowerShell:

```powershell
$tag  = (Invoke-RestMethod https://api.github.com/repos/webcoyote/secrets/releases/latest).tag_name
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
$name = "secrets-$tag-$arch-pc-windows-msvc"
$url  = "https://github.com/webcoyote/secrets/releases/download/$tag"
$tmp  = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid()))
$zip  = Join-Path $tmp "$name.zip"
$sums = Join-Path $tmp 'SHA256SUMS'
Invoke-WebRequest "$url/$name.zip" -OutFile $zip
Invoke-WebRequest "$url/SHA256SUMS" -OutFile $sums
$want = (Get-Content $sums | Where-Object { $_ -like "* $name.zip" }).Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $want) { throw "Checksum mismatch for $name.zip" }
Expand-Archive $zip $tmp
$dir = Join-Path $env:LOCALAPPDATA 'Programs\secrets'
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item (Join-Path $tmp "$name\secrets.exe") $dir -Force
$path = [Environment]::GetEnvironmentVariable('Path', 'User')
if (($path -split ';') -notcontains $dir) {
    [Environment]::SetEnvironmentVariable('Path', "$path;$dir", 'User')
}
```

Open a new terminal so it sees the new `PATH`. `secrets` needs `bash` on
the `PATH`: install [Git for Windows](https://gitforwindows.org), which
includes it. The `file` method makes `.env` a symbolic link, which Windows
allows only with **Developer Mode** turned on (Settings → System → For
developers) or as an administrator.

### From source

With [Rust](https://rustup.rs) installed, on any platform:

```bash
cargo install --locked --git https://github.com/webcoyote/secrets
```

### What else you need

| Tool | Needed for |
|---|---|
| bash, git | Always: `secrets` reads `.env` and `example.env` by having bash source them |
| [1Password CLI](https://developer.1password.com/docs/cli/) (`op`) 2.44+, with the desktop app integration | Methods `environment` and `document` |
| [direnv](https://direnv.net) | Optional: loading settings into your shell |
| [fzf](https://github.com/junegunn/fzf) | Optional: a searchable picker that shows each setting's explanation (otherwise a numbered menu) |

### Unlocking 1Password with Touch ID

`secrets` never asks for your 1Password password: it runs `op`, which
unlocks with Touch ID once the 1Password app has **Settings → Security →
Unlock using Touch ID** and **Settings → Developer → Integrate with
1Password CLI** turned on. There's no need for `eval $(op signin)`.

If `op` asks for your password anyway, run `op signin --debug` (Ctrl-C at
the password prompt). A line like

```text
Skipped loading desktop app settings file ... settings.json: operation not permitted
```

means macOS stopped `op` from reading the 1Password app's data, so `op`
can't reach the app. The terminal app, or the program that starts its
shells, needs permission. Give it access in **System Settings → Privacy &
Security → Full Disk Access**, then restart it. Some terminals start shells
from a separate background program that stays running when you quit them.
That program is the one that needs the access, and the one to restart. For
example, the Rex terminal uses `Rex Server.app` in
`~/Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/`.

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
   `example.env`: it adds the new ones and keeps existing values.

3. Have direnv load the settings:

   ```bash
   secrets -m doc -v Private envrc >> .envrc
   direnv allow
   ```

4. Keep settings files out of git, in `.gitignore`:

   ```gitignore
   .env*
   !.envrc
   ```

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
if has secrets; then
    eval "$(secrets env --direnv)"
else
    log_error "secrets not found: install it to load this project's settings"
fi
```

`secrets env --direnv` first prints a `watch_file` line, so direnv reloads
when `example.env` or `.env` changes, or when `secrets set` or
`secrets import` changes a setting (they rewrite `.git/secrets_/changed`,
which holds no secrets: 1Password has no file to watch). After changes in
the 1Password app, run `direnv reload`. The `watch_file` line comes before
the settings are read, so it still applies if reading fails; the settings
are printed all together or not at all. If 1Password is locked and you
cancel, direnv shows the error and loads no settings.

| | `.envrc` (direnv) | `secrets run -- COMMAND` |
|---|---|---|
| **Who can see the secrets** | Every program started from that shell | Only that command and its children |
| **Picks up changed values** | Automatically for `.env` and `secrets set`; otherwise after `direnv reload` | Every run |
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

The real file is `.git/secrets_/.env` (in a worktree, under the common git
directory), and `./.env` is a relative link to it. Because it's inside
`.git`, `git clean -fxd` can't delete it, every worktree shares it, and git
can't commit it.

`import` creates it from `example.env` (mode 600), links `./.env` to it,
appends settings new to `example.env`, and lists the ones still empty. A
plain `./.env` is moved into place, never overwritten; if both exist and
differ, it stops and asks you to merge them. `set` edits the real file, not
the link, and refuses to replace a quoted value that spans several lines.
Edit `.env` in any editor too.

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
