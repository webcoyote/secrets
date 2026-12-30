# Changelog

All notable changes to `secrets`.

## [0.4.0] - 2026-12-30

### Added

- Install with Homebrew: `brew install webcoyote/secrets/secrets`.
- `SECRETS_LOCATION=home` stores the file method's settings in
  `$XDG_STATE_HOME/secrets` (default `~/.local/state/secrets`) in place of
  `.git/secrets_`, for when others can reach the repo (such as sandbox
  users of a shared folder). One directory serves every repo: the file is
  `<repo>-<hash>.env`, named for the main repo, so worktrees share it.
  `git`, the default, keeps them in `.git/secrets_`. When the settings are
  in the other location, commands stop and show how to move them.
  `secrets local` shows it.
- `secrets location` prints the file method's settings file path, or nothing
  when there's none. `--name` prints the name of the project's files outside
  the repo (`<repo>-<hash>`), and `--watch` the files `secrets env --direnv`
  watches, for scripts that keep their own copy of the settings.
- `SECRETS_CACHE` keeps the 1Password methods' values in memory, in
  `secrets agent`, so loading them doesn't ask 1Password each time: `remote`
  when Touch ID can't reach you (`OP_BIOMETRIC_UNLOCK_ENABLED=0`), or
  `always`. Off by default. A copy expires after `SECRETS_CACHE_IDLE` without
  use (default 30m) or `SECRETS_CACHE_MAX` after it was fetched (default
  2h); `set` and `import` drop it. When remote, `secrets` signs in with the
  password itself, so the 1Password session never reaches the shell.
  The agent encrypts values in memory with a key that's never swapped or
  (on Linux) dumped. Each protocol version runs its own agent, so different
  versions of `secrets` don't replace each other's.
  `secrets agent status` and `stop` manage the agents, which `secrets`
  starts when needed. macOS and Linux only. `docs/` shows how to use it when
  working from a phone.

- `secrets config` lists every variable `secrets` reads that you can set,
  with its value or default and what it does, and flags invalid values.

### Removed

- The bash scripts `fsecrets`, `esecrets` and `dsecrets` (and
  `secrets-lib.sh`): releases no longer include them. Use `secrets`.

### Changed

- The file method reads and writes `.git/secrets_/.env` directly, and no
  longer makes `./.env` a link to it. A new worktree uses the shared
  settings without `import`. While `./.env` exists and isn't a link to the
  settings file, every command refuses (other tools would read it instead):
  `import` moves a plain `./.env` into place as before; anything else must
  be deleted. Existing links keep working.

### Security

- `secrets env` and `secrets run` refuse to load while a stored setting's
  name isn't a setting name (letters, digits and `_`), and `list` shows it
  as `invalid`. A 1Password field's label can be any text: `env` printed it
  unquoted, so a label such as `A=1; some-command; export B` ran that
  command when `.envrc` loaded the settings. Anyone who can edit the
  document or Environment could run commands as everyone who loads it.
- `secrets` reads `example.env` itself, and no longer has bash source it.
  The file was run as a script on every `env`, `run` and `import`, and
  direnv reloads when it changes without asking again (it asks only for
  `.envrc`): a default such as `TOKEN=$(some-command)`, from a pull request
  or a branch you checked out, ran that command. `example.env` may now hold
  only comments, blank lines and `NAME=VALUE` lines, where a value is plain
  text, `'...'` or `"..."`, and may use `$NAME` or `${NAME}`; every command
  refuses a file with anything else (command substitution, `${NAME:-...}`,
  backslashes, `~`, `export`), naming the line. `.env`, your own file, is
  still sourced by bash; with `import`, it can no longer use a variable
  that only `example.env` sets.

### Fixed

- `secrets set` with the document method refuses, as `import` does, to
  change a 1Password item that lacks the `op-doc` tag: another item in the
  vault with the document's name is left alone.
- The file method's `set` writes a value with line breaks on one line, as
  `$'...\n...'`. It was written over several lines, and when one of them
  looked like another setting's (`NAME=...`), setting that one replaced the
  line and broke the file.
- The file method's `import` makes the settings directory private (mode
  700) when it already exists with other permissions, not only when it
  creates it.

## [0.3.2] - 2026-12-28

### Changed

- `import` warns about settings in `.env` that `example.env` doesn't list,
  instead of silently ignoring them. The environment method imports them
  anyway, since `set` accepts new names there; the document method leaves
  them out, since every setting it stores must be listed in `example.env`;
  the file method keeps them in `.env`.

## [0.3.1] - 2026-12-28

### Fixed

- The bash scripts check names against `example.env` without process
  substitution, which failed in CI.

### Changed

- Pushing a new version to main tags it and starts its release.

## [0.3.0] - 2026-12-28

### Added

- `secrets local` prints a sample `.envrc.local`, for settings that belong to
  this machine and stay out of git. It sets `OP_ACCOUNT`, the 1Password
  account `op` uses, to `$OP_ACCOUNT` or else `my.1password.com`. This matters
  when you're signed in to several accounts that have vaults with the same
  name.
- The block `secrets envrc` prints now loads `.envrc.local`, if there is
  one, after its own settings, so it can override them.
- A repo can hold several projects. A project is the directory with
  `example.env`, found from the current directory up to the top of the
  repo; before, `secrets` used only the repo's top directory. With the file
  method, a project in subdirectory `DIR` keeps its settings in
  `.git/secrets_/DIR/.env`. `secrets envrc` names its document or
  Environment after the repo and the directory (`myrepo-web-api`).

### Changed

- Without `example.env`, every command now explains how to create it,
  instead of failing with "No such file or directory".
- When the document method can't find its vault, the error names the
  1Password account and suggests `--vault` or `OP_ACCOUNT`. It no longer
  passes on `op`'s "isn't a vault in this account". The check reads
  `op vault list` and `op whoami` as JSON, and runs only after a failure.
- The bash scripts share their common code in `secrets-lib.sh`, which
  releases now include. Install it next to the scripts: they stop with an
  error if it's missing or from another version.
- `fsecrets --help` aligns each page's options as clap does.

### Fixed

- `secrets` exits quietly when its output pipe closes early, as in
  `secrets list | head -1`, instead of panicking with "Broken pipe".
- The bash scripts no longer cut values like `--environment=-ex` short.
- `esecrets` and `dsecrets` reject a 1Password setting that contains a NUL
  character, instead of misreading it.

## [0.2.1] - 2026-12-27

### Added

- `fsecrets`, `esecrets` and `dsecrets`: the file, environment and document
  methods as bash scripts (bash 3.2+), with the same commands and options as
  `secrets`. Releases include them, covered by `SHA256SUMS`.
- Differential tests that run every scenario with `secrets` and with each
  script, under macOS's bash 3.2 and a newer bash, and check that the outputs
  match. CI runs them.
- INSTALL.md, with install commands for each platform, from source, and for
  the bash scripts.

## [0.2.0] - 2026-12-26

### Added

- `secrets envrc --scope command` (`-s command`) prints a `.envrc` block that
  configures `secrets` but loads no settings into the shell. Programs get
  them only through `secrets run -- COMMAND`. The default, `--scope shell`,
  is unchanged.
- Documentation for unlocking 1Password with Touch ID, and SECURITY.md.

### Changed

- The CI and release workflows pin actions to commits and run with
  read-only permissions by default. Dependabot keeps the actions up to date.

## [0.1.0] - 2026-12-26

First release: `secrets`, one command for three ways to store a project's
settings and secrets, chosen with `--method` or `$SECRETS_METHOD`:

- `file`: `.env`, a link to `.git/secrets_/.env` (mode 600), safe from
  `git clean` and shared by every worktree
- `environment`: a 1Password Environment, one secret per setting
- `document`: a 1Password document, one concealed field per setting

### Added

- Commands `import` (alias `setup`), `list`, `get`, `set`, `env`, `run`,
  `pick`, `describe` and `envrc`, for every method. `example.env` lists and
  explains every setting.
- `secrets env --direnv` for `.envrc`: it prints a `watch_file` line first,
  so direnv reloads when settings change, even if loading fails.
- `secrets envrc` prints a `.envrc` block that loads the settings.
- Secret values reach `op` through pipes, never as command arguments.
- An agent skill for using `secrets` safely.
- Release builds for macOS, Linux and Windows (x86-64 and ARM64).
