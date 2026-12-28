# shellcheck shell=bash
# Shared by tests/test-*: differential tests. Each scenario is a shell snippet
# that runs the tool as $X. It runs once with the Rust `secrets` tool (the
# reference) and once with the bash script under each bash, each time in a
# fresh fixture repo, and the outputs (tool names normalized) must match.
#
# Needs: the secrets binary ($SECRETS_BIN, this repo's
# target/release/secrets, or `secrets` on PATH), jq, git, perl; fzf and
# script(1) for the interactive scenarios. A fake `op` stands in for 1Password.
#
# Set by the test script before sourcing: METHOD (file, environment or
# document) and SCRIPT (the bash script's name).

TESTS_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="${TESTS_DIR%/*}"
SCRIPT_PATH="$ROOT/$SCRIPT"
PASSED=0
FAILED=0
SKIPPED=0
ONLY=("$@")

# The reference implementation
if [[ -n "${SECRETS_BIN:-}" ]]; then
    :
elif [[ -x "$ROOT/../target/release/secrets" ]]; then
    SECRETS_BIN="$(cd "$ROOT/../target/release" && pwd)/secrets"
elif command -v secrets >/dev/null; then
    SECRETS_BIN="$(command -v secrets)"
else
    echo >&2 "secrets binary not found: set SECRETS_BIN, or build it: scripts/build"
    exit 1
fi
for tool in jq git perl; do
    command -v "$tool" >/dev/null || { echo >&2 "$tool required"; exit 1; }
done

# The bashes to test with: macOS's bash 3.2 and the one on PATH, or $TEST_BASHES
if [[ -n "${TEST_BASHES:-}" ]]; then
    read -r -a BASHES <<<"$TEST_BASHES"
else
    BASHES=()
    [[ ! -x /bin/bash ]] || BASHES+=(/bin/bash)
    b="$(command -v bash)"
    [[ "$b" -ef /bin/bash ]] || BASHES+=("$b")
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/secrets-test.XXXXXX")"
WORK="$(cd -P "$WORK" && pwd -P)"
trap 'rm -rf "$WORK"' EXIT
mkdir "$WORK/bin" "$WORK/repo"
cp "$TESTS_DIR/fake-op" "$WORK/bin/op"
chmod +x "$WORK/bin/op"
export PATH="$WORK/bin:$PATH"
export FAKE_OP_STATE="$WORK/op-state"
export REPO="$WORK/repo"
unset SECRETS_METHOD ONEPASSWORD_ENVIRONMENT ONEPASSWORD_VAULT ONEPASSWORD_DOCUMENT FAKE_OP_FAIL_EDIT
git -C "$REPO" init -q

# PATH without fzf, for the numbered menu; empty if fzf is in /usr/bin or /bin
NOFZF_PATH=""
if ! PATH=/usr/bin:/bin command -v fzf >/dev/null; then
    mkdir "$WORK/nofzf"
    ln -s "$(command -v jq)" "$WORK/nofzf/jq"
    ln -s "$WORK/bin/op" "$WORK/nofzf/op"
    NOFZF_PATH="$WORK/nofzf:/usr/bin:/bin"
fi
export NOFZF_PATH

# Run a command in a pseudo-terminal (BSD or util-linux script(1)).
pty() {
    if script --version >/dev/null 2>&1; then
        local cmd="" a
        for a; do cmd="$cmd $(printf '%q' "$a")"; done
        script -qec "$cmd" /dev/null
    else
        script -q /dev/null "$@"
    fi
}
# Type LINES into a pseudo-terminal, slowly.
feed() {
    sleep 1
    local line
    for line; do printf '%s\n' "$line"; sleep 0.3; done
    sleep 1
}
export -f pty feed

# The fixture: example.env and .env, fresh for every run.
reset_repo() {
    cd "$REPO" || exit 1
    rm -rf .env .env.* example.env e.bak s sub .git/secrets_ "$FAKE_OP_STATE" "$FAKE_OP_STATE.envs"
    rm -rf "$WORK/wt"
    git worktree prune
    cat >example.env <<'EOF'
# Header comment for the file

# Hosting provider API token (read/write)
HOSTING_API_TOKEN=

# OAuth client. Scopes: create keys
# and manage devices
CLIENT_ID=
CLIENT_SECRET=
# Admin login
ADMIN_USER=admin
ADMIN_PASSWORD=ask
HOME_DIR=$HOME/x
#DISABLED=
not a setting
QUOTED="a 'b' c"
EOF
    printf '%s\n' 'HOSTING_API_TOKEN=tok123' 'export CLIENT_ID="id with space"' "ADMIN_PASSWORD=\$'multi\\nline'" >.env
}

# Run SNIPPET with X set to the command line of a tool, and print its output
# (stdout and stderr) and exit status, with the tool's name normalized.
run_snippet() {
    local tool="$1" snippet="$2" out status=0
    reset_repo
    # CI starts jobs with SIGPIPE ignored, which bash can't undo: restore its
    # default, as in a terminal, or a closed pipe makes a write fail noisily
    out="$(trap - ERR; X="$tool" perl -e '$SIG{PIPE} = "DEFAULT"; exec @ARGV' bash -c "$snippet" 2>&1)" || status=$?
    printf '%s\nexit %s\n' "$out" "$status" \
        | BIN="$SECRETS_BIN" NAME="$SCRIPT" perl -pe 's/\Q$ENV{BIN}\E -m \w+/TOOL/g; s/\b(secrets|\Q$ENV{NAME}\E)\b/TOOL/g'
}

# Run scenario NAME (SNIPPET) with every tool; report whether outputs match.
scenario() {
    local name="$1" snippet="$2" want got b
    if [[ ${#ONLY[@]} -gt 0 ]] && ! grep -qxF -- "$name" < <(printf '%s\n' "${ONLY[@]}"); then
        return 0
    fi
    want="$(run_snippet "$SECRETS_BIN -m $METHOD" "$snippet")"
    for b in "${BASHES[@]}"; do
        got="$(run_snippet "$b $SCRIPT_PATH" "$snippet")"
        if [[ "$got" != "$want" ]]; then
            echo "FAIL $name ($b)"
            diff <(printf '%s\n' "$want") <(printf '%s\n' "$got") | sed 's/^/    /' || true
            FAILED=$((FAILED + 1))
            return 0
        fi
    done
    echo "pass $name"
    PASSED=$((PASSED + 1))
}

# Skip scenario NAME, saying why.
skip() {
    echo "skip $1: $2"
    SKIPPED=$((SKIPPED + 1))
}

# Run the interactive scenarios that need fzf or the numbered menu, if possible.
interactive() {
    local name="$1" kind="$2" snippet="$3"
    case "$kind" in
        fzf) command -v fzf >/dev/null || { skip "$name" "fzf not installed"; return 0; } ;;
        menu) [[ -n "$NOFZF_PATH" ]] || { skip "$name" "fzf is in /usr/bin or /bin"; return 0; } ;;
    esac
    command -v script >/dev/null || { skip "$name" "script(1) not installed"; return 0; }
    scenario "$name" "$snippet"
}

finish() {
    echo "$SCRIPT: $PASSED passed, $FAILED failed, $SKIPPED skipped"
    [[ $FAILED -eq 0 ]] || exit 1
}
