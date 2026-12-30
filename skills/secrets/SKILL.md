---
name: secrets
description: Manage a project's settings and secrets (API tokens, passwords) with the `secrets` CLI, which stores them in .env or 1Password and lists and explains every setting in example.env. Use when a project has example.env, a .envrc that runs `secrets env`, or $SECRETS_METHOD; when the user asks to add, set, rotate or check a setting, API key or token; to run a command that needs the settings; or to set up secrets for a new project.
---

# secrets

`secrets` keeps a project's settings out of git. `example.env` (committed)
lists every setting, explains each one in the comment above it, and gives its
default. The values live in one of three places, chosen by `-m` or
`$SECRETS_METHOD` (usually exported by `.envrc`):

| Method | Values live in |
|---|---|
| `file` (default) | `.git/secrets_/.env`, or `~/.local/state/secrets/<repo>-<hash>.env` (`$XDG_STATE_HOME/secrets`) with `SECRETS_LOCATION=home` |
| `environment` / `env` | 1Password Environment `$ONEPASSWORD_ENVIRONMENT` |
| `document` / `doc` | 1Password Secure Note `$ONEPASSWORD_DOCUMENT` in vault `$ONEPASSWORD_VAULT` |

Run `secrets -h` or `secrets COMMAND -h` for details. If `secrets` isn't on
PATH, tell the user how to install it:
`cargo install --locked --git https://github.com/webcoyote/secrets`.

## Never see or expose a secret value

You must not read secret values, and must not put them where they'd be
logged: your transcript, command arguments (visible in `ps`), files or commit
messages.

- Don't run `secrets get NAME -r`, `secrets env` or `op ... --reveal`; don't
  `cat`, `grep` or `source` `.git/secrets_/.env`,
  `~/.local/state/secrets/*.env` (or `$XDG_STATE_HOME/secrets/*.env`) or
  `.env`; don't print the environment (`env`, `printenv`, `echo $TOKEN`).
- Safe, value-free commands: `secrets list`, `secrets get NAME` (explanation
  and set/empty/missing only), `secrets describe NAME`,
  `secrets -m doc env --refs` (`op://` references), `secrets location` (the
  settings file's path, not its contents), `secrets envrc`,
  `secrets local`, `secrets agent status` (what the agent holds, not
  values), `secrets config` (the variables that configure `secrets`).
- Don't set `SECRETS_CACHE` or stop the agent (`secrets agent stop`) unless
  the user asks: they're the user's choices.
- To check whether a setting has a value, use `secrets list` or
  `secrets get NAME`, not its value.

## Setting a value: the user types it, not you

Never run `secrets set NAME` on its own. Without a terminal it reads the
value from stdin, and with nothing piped in it stores an empty value. Ask the
user to run it in their own terminal (in Claude Code, by typing it with a `!`
prefix), where it shows the setting's explanation and reads the value from a
hidden prompt:

```
! secrets set STRIPE_API_KEY
```

or from the clipboard (macOS):

```
! pbpaste | secrets set STRIPE_API_KEY
```

You may run `secrets set` yourself only when you pipe in a value you didn't
need to see, such as a newly generated one:
`openssl rand -hex 32 | secrets set HEALTH_TOKEN`.

## Adding a setting

1. Add it to `example.env` with a comment above it that says what it is, where
   to get it (which dashboard or settings page) and what permissions it
   needs. Give a default only if it isn't secret:

   ```bash
   # Stripe secret key for test mode, from Dashboard > Developers > API keys.
   # Needs write access to Customers and Charges.
   STRIPE_API_KEY=
   ```

   A comment covers the settings below it, up to the next blank line or
   comment. `set` refuses names that aren't in `example.env` (except with the
   `environment` method), so every setting stays explained. A default is
   plain text, `'...'` or `"..."`, and may use `$NAME` or `${NAME}`:
   `secrets` never runs `example.env`, and refuses one with other shell
   syntax, such as `$(command)`, `export` or `~`.

2. Run `secrets import`. It adds the new setting to the store with its
   default and keeps every existing value.
3. Ask the user to set the value (see above), unless the default is right.
4. If the code reads the setting, read it from the environment
   (`os.environ["STRIPE_API_KEY"]`, `process.env.STRIPE_API_KEY`, ...).

Removing a setting: delete it from `example.env`. `secrets list` then shows
it as `extra` where it's still stored; the user can delete it there.

## Running commands that need the settings

If direnv loaded `.envrc` and it runs `secrets env`, the settings are
already in the environment. If `.envrc` says "Settings are NOT loaded into
this shell" (made by `secrets envrc --scope command`), or there's no
`.envrc`, or to give them to one command only:

```bash
secrets run -- npm run dev
```

The command's output can contain secrets (some tools echo their config): keep
it out of your replies, and prefer commands that don't print settings.

After a value changes in the 1Password app, the user must run
`direnv reload`; changes made with `secrets set` or `secrets import`, or by
editing `.git/secrets_/.env`, reload by themselves.

## Setting up a project

1. Write `example.env` listing every setting the code reads, each with a
   comment (see "Adding a setting"). Look for them in the code: `os.environ`,
   `process.env`, `std::env::var`, `ENV[...]`, config files.
2. Ask the user which method to use, if they haven't said:
   - `file`: simplest, works offline, values in a plain file (mode 600).
   - `document`: values in 1Password, explanations shown when editing; needs
     the 1Password CLI (`op`) and a vault name.
   - `environment`: values in a 1Password Environment, easy to edit and share
     in the 1Password app; needs `op`.
3. Create the store: `secrets -m doc -v VAULT import` (or `-m file`, or
   `-m env`). With an existing `.env`, `import` takes its values (the `file`
   method moves it into `.git/secrets_/` without overwriting anything); the
   values stay out of your view.
4. Load the settings with direnv: `secrets -m doc -v VAULT envrc >> .envrc`,
   then ask the user to run `direnv allow` (you can't approve it for them).
   Ask whether every program started from the shell should get the settings
   (the default), or only commands run with `secrets run`: for that, add
   `--scope command`. If the user has more than one 1Password account, the
   account goes in `.envrc.local`, kept out of git: `secrets local >
   .envrc.local` prints a sample with `OP_ACCOUNT`; ask which account to use.
5. Make sure `.gitignore` has `.env*` and `!.envrc`.
6. Run `secrets list` and ask the user to set each `empty` setting that needs
   a value.

## When something fails

| Message | Do |
|---|---|
| `No .env: run secrets import first` | `secrets import` |
| `Couldn't read 1Password document ...` / `op ... failed` | 1Password is locked, `op` isn't signed in, or the store doesn't exist: ask the user to unlock 1Password, or run `secrets import` |
| `op` asks for the 1Password password instead of Touch ID | Ask the user to run `op signin --debug` themselves. `operation not permitted` on the app's `settings.json` means the terminal, or the program that starts its shells (e.g. Rex Server), needs Full Disk Access, then a restart. Point them to the README's "Unlocking 1Password with Touch ID" |
| `NAME isn't in example.env` | Add it to `example.env`, with a comment, first |
| `Stored under a name that isn't a setting name: ...` | A 1Password field or secret has a label that isn't letters, digits and `_`: ask the user to rename or delete it in 1Password. Nothing loads until then |
| `example.env line N: ...` | That line isn't a comment or a `NAME=VALUE` with a literal value: fix it in `example.env` (no commands or other shell syntax) |
| `ONEPASSWORD_VAULT not set` | Pass `-v VAULT`, or set it in `.envrc` (`secrets envrc` prints the block) |
| `Both .env and .git/secrets_/.env exist and differ` | Ask the user to merge them; don't read either |
| `.env is a plain file: run secrets import ...` | `secrets import` (moves it into `.git/secrets_/`) |
| `.env isn't .../.git/secrets_/.env: delete it` | Ask the user before deleting `./.env`; don't read it |
| `This project's settings are in ..., but SECRETS_LOCATION=... keeps them in ...` | Ask the user whether to move the file (the message gives the `mv` command) or change `SECRETS_LOCATION`; don't read the file |
| `Not printing secret values to the terminal` | Use `secrets run -- COMMAND` or `secrets list` instead |
