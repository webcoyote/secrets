# Installing secrets

- [Homebrew](#homebrew), on macOS and Linux
- [macOS](#macos), [Linux](#linux) and [Windows](#windows): a prebuilt `secrets`
- [From source](#from-source), with Rust
- [Bash scripts](#bash-scripts): `fsecrets`, `esecrets` and `dsecrets`, one method each, with nothing to build
- [What else you need](#what-else-you-need)
- [Unlocking 1Password with Touch ID](#unlocking-1password-with-touch-id)

## Homebrew

On macOS and Linux, with [Homebrew](https://brew.sh):

```bash
brew install webcoyote/secrets/secrets
secrets --version
```

Upgrade with `brew upgrade secrets`. Homebrew doesn't quarantine what it
installs, so macOS runs the binary without complaint. The 1Password methods
also need the 1Password CLI: `brew install --cask 1password-cli`.

## Prebuilt downloads

Each [release](https://github.com/webcoyote/secrets/releases) has a
prebuilt `secrets` for macOS, Linux and Windows (x86-64 and ARM64), and a
`SHA256SUMS` file to check the downloads against. The commands below
install the latest one in `~/.local/bin` (on Windows,
`%LOCALAPPDATA%\Programs\secrets`); make sure that directory is on your
`PATH`. Run them again to upgrade.

## macOS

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

## Linux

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

## Windows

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
includes it.

## From source

With [Rust](https://rustup.rs) installed, on any platform:

```bash
cargo install --locked --git https://github.com/webcoyote/secrets
```

## Bash scripts

Each release also has `fsecrets`, `esecrets` and `dsecrets`: the `file`,
`environment` and `document` methods as bash scripts, for macOS and Linux,
and `secrets-lib.sh`, the code they share, which goes next to them. They are
plain text you can read before running, with no binary to trust or
unquarantine. They take the same commands and options as
`secrets`, without `--method` (`fsecrets import`, `esecrets list`, and so
on), and the tests check that they print the same output. The commands below
install all three in `~/.local/bin`; leave out the ones you don't need, but
keep `secrets-lib.sh`, from the same release. A script finds it next to
itself, even through a symbolic link.

```bash
(
set -e
tag=$(curl -fsSLo /dev/null -w '%{url_effective}' https://github.com/webcoyote/secrets/releases/latest)
tag=${tag##*/}
url=https://github.com/webcoyote/secrets/releases/download/$tag
cd "$(mktemp -d)"
for f in fsecrets esecrets dsecrets secrets-lib.sh SHA256SUMS; do curl -fsSLO "$url/$f"; done
if command -v sha256sum >/dev/null; then sha256sum -c --ignore-missing SHA256SUMS
else shasum -a 256 -c --ignore-missing SHA256SUMS; fi
mkdir -p ~/.local/bin
install -m 755 fsecrets esecrets dsecrets ~/.local/bin/
install -m 644 secrets-lib.sh ~/.local/bin/
)
fsecrets --version
```

They need bash 3.2 or later and git; `esecrets` and `dsecrets` also need
[jq](https://jqlang.org) and the 1Password CLI (below).

## What else you need

| Tool | Needed for |
|---|---|
| bash, git | Always: `secrets` reads `.env` and `example.env` by having bash source them |
| [1Password CLI](https://developer.1password.com/docs/cli/) (`op`) 2.44+, with the desktop app integration | Methods `environment` and `document` |
| [jq](https://jqlang.org) | The bash scripts `esecrets` and `dsecrets` |
| [direnv](https://direnv.net) | Optional: loading settings into your shell |
| [fzf](https://github.com/junegunn/fzf) | Optional: a searchable picker that shows each setting's explanation (otherwise a numbered menu) |

## Unlocking 1Password with Touch ID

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
