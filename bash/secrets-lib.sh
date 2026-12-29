# shellcheck shell=bash
# shellcheck disable=SC2016 # jq programs: their $names are jq variables
# shellcheck disable=SC2034 # variables the scripts read (S_NAMES, OVERWRITE...)
# secrets-lib.sh: the code fsecrets, esecrets and dsecrets share: the
# commands, their options and help, and reading example.env. Each script
# describes its method (the settings and store_* functions below, under "The
# method"), sources this file, and calls main. Installed next to the
# scripts, from the same release: the versions must match.
#
# Secret values never appear in command arguments (visible in `ps`) or
# here-strings (bash 3.2 writes those to temp files): they travel through
# pipes, and stay in variables.
#
# The method: what each script sets before calling main.
#
#   VERSION          the script's version; must be SECRETS_LIB_VERSION
#   HELP_WHERE       where the settings are, for the help's first line
#   IMPORT_SUMMARY   what import does, in a few words
#   HELP_IMPORT      import's help, after the options
#   HELP_SET         set's help, after "Reads the value..."
#   HELP_ENV         env's help, after "Unstored settings..." (may be empty)
#   HELP_ENVRC       envrc's help, before the --scope lines (may be empty)
#   GLOBAL_OPTIONS   options every command takes, as "S|LONG|VAR|VALUE|HELP":
#                    -S/--LONG VALUE sets the variable VAR
#   HAS_FORCE        true if import takes --force
#   HAS_REFS         true if env takes --refs
#   SET_ANY_NAME     true if set accepts names example.env doesn't list
#   ONEPASSWORD      true if the settings are in 1Password
#
#   store_open          check the options, set LABEL (the store, for
#                       messages) and WATCH (files direnv should watch
#                       besides example.env, shell-quoted)
#   store_load          set S_NAMES and S_VALUES: the stored settings
#   store_prepare_set N before set reads N's value: fail if it can't be saved
#   store_write N       store N's value, read from stdin
#   store_import FORCE  create the store, or add example.env's new settings
#   store_envrc         print the method's lines of the envrc block
#   store_refs          env --refs (only if HAS_REFS)

SECRETS_LIB_VERSION=0.3.2
PROG="${0##*/}"
if [[ "${VERSION:-}" != "$SECRETS_LIB_VERSION" ]]; then
    echo >&2 "$PROG is version ${VERSION:-unknown}, but ${BASH_SOURCE[0]} is $SECRETS_LIB_VERSION: install both from the same release"
    exit 1
fi
# ASCII only, whatever the locale
UPPER=ABCDEFGHIJKLMNOPQRSTUVWXYZ
LOWER=abcdefghijklmnopqrstuvwxyz
DIGIT=0123456789
NAME_RE="^[_$UPPER$LOWER][_$UPPER$LOWER$DIGIT]*\$"
PLAIN_RE="^[$UPPER$LOWER${DIGIT}_./:@+,%=-]*\$"
S_NAMES=()
S_VALUES=()

die() {
    local code="$1"
    shift
    [[ $# -eq 0 ]] || printf '%s\n' "$*" >&2
    exit "$code"
}

# Shell-quote VALUE in single quotes, like jq's @sh.
sh_quote() {
    local q="'\\''"
    printf "'%s'" "${1//\'/$q}"
}

# VALUE bare when the shell reads it back unchanged, else quoted.
quote_value() {
    if [[ "$1" =~ $PLAIN_RE ]]; then printf '%s' "$1"; else sh_quote "$1"; fi
}

# ---- Command line, as clap parses it for the secrets tool

usage_line() {
    case "$1" in
        "") echo "$PROG [OPTIONS] <COMMAND>" ;;
        get | set) echo "$PROG $1 [OPTIONS] [NAME]" ;;
        run) echo "$PROG run [OPTIONS] <COMMAND>..." ;;
        describe) echo "$PROG describe [OPTIONS] <NAME>" ;;
        *) echo "$PROG $1 [OPTIONS]" ;;
    esac
}

# An invalid option value, as clap reports them: exit 2.
value_error() {
    printf 'error: %s\n\nFor more information, try '"'"'--help'"'"'.\n' "$1" >&2
    exit 2
}

# A command-line error, as clap reports them, with USAGE or the
# command's usage line: exit 2.
usage_error() { # CMD MESSAGE [USAGE]
    printf 'error: %s\n\nUsage: %s\n\nFor more information, try '"'"'--help'"'"'.\n' \
        "$2" "${3:-$(usage_line "$1")}" >&2
    exit 2
}

# Split GLOBAL_OPTIONS row ROW into G_SHORT, G_LONG, G_VAR, G_VALUE, G_HELP.
global_fields() {
    local rest="$1"
    G_SHORT="${rest%%|*}"; rest="${rest#*|}"
    G_LONG="${rest%%|*}"; rest="${rest#*|}"
    G_VAR="${rest%%|*}"; rest="${rest#*|}"
    G_VALUE="${rest%%|*}"
    G_HELP="${rest#*|}"
}

# Whether ARG is one of GLOBAL_OPTIONS, in any form.
is_global_option() {
    local row
    for row in ${GLOBAL_OPTIONS[@]+"${GLOBAL_OPTIONS[@]}"}; do
        global_fields "$row"
        case "$1" in
            -"$G_SHORT"* | --"$G_LONG" | --"$G_LONG"=*) return 0 ;;
        esac
    done
    return 1
}

# If ARG is one of GLOBAL_OPTIONS, set its variable, from the argument after
# it (NEXT...) if needed, and set SHIFT to the arguments used: 0 or 1.
# Fails if it isn't one.
global_option() {
    local a="$1" row
    shift
    SHIFT=0
    for row in ${GLOBAL_OPTIONS[@]+"${GLOBAL_OPTIONS[@]}"}; do
        global_fields "$row"
        case "$a" in
            -"$G_SHORT" | --"$G_LONG")
                [[ $# -gt 0 ]] \
                    || value_error "a value is required for '--$G_LONG <$G_VALUE>' but none was supplied"
                printf -v "$G_VAR" '%s' "$1"
                SHIFT=1
                return 0
                ;;
            --"$G_LONG"=*) printf -v "$G_VAR" '%s' "${a#--"$G_LONG"=}"; return 0 ;;
            -"$G_SHORT"?*) a="${a#-"$G_SHORT"}"; printf -v "$G_VAR" '%s' "${a#=}"; return 0 ;;
        esac
    done
    return 1
}

# Print option rows "FLAGS|TEXT", aligned as clap does. A newline in TEXT
# continues it on the next line, under its start.
print_options() {
    local row w=0 flags text pad
    for row; do
        flags="${row%%|*}"
        [[ ${#flags} -le $w ]] || w=${#flags}
    done
    pad="$(printf "%$((w + 4))s" "")"
    for row; do
        flags="${row%%|*}"
        text="${row#*|}"
        printf "  %-$((w + 2))s%s\n" "$flags" "${text//$'\n'/$'\n'$pad}"
    done
}

# Print the help for CMD ("": the program's).
help() {
    local cmd="$1" row rows=() globals=() title
    for row in ${GLOBAL_OPTIONS[@]+"${GLOBAL_OPTIONS[@]}"}; do
        global_fields "$row"
        globals+=("-$G_SHORT, --$G_LONG <$G_VALUE>|$G_HELP")
    done
    globals+=("-h, --help|Print help")
    case "$cmd" in
        "") title="Manage this project's settings and secrets, as defined in example.env, in $HELP_WHERE" ;;
        import) title="$IMPORT_SUMMARY" ;;
        list) title="List settings: set, empty, missing or extra (never values)" ;;
        get) title="Show a setting's explanation and whether it has a value" ;;
        set) title="Set a setting, after showing its explanation" ;;
        env) title="Print \`export\` lines: eval \"\$($PROG env)\"" ;;
        run) title="Run COMMAND with the settings in its environment" ;;
        pick) title="Pick a setting and print its name" ;;
        describe) title="Print a setting's explanation" ;;
        envrc) title="Print a .envrc block that loads the settings: $PROG envrc >> .envrc" ;;
        local) title="Print a sample .envrc.local, for settings kept out of git: $PROG local > .envrc.local" ;;
    esac
    printf '%s\n\nUsage: %s\n\n' "$title" "$(usage_line "$cmd")"
    case "$cmd" in
        "")
            cat <<EOF
Commands:
  import    $IMPORT_SUMMARY [alias: setup]
  list      List settings: set, empty, missing or extra (never values)
  get       Show a setting's explanation and whether it has a value
  set       Set a setting, after showing its explanation
  env       Print \`export\` lines: eval "\$($PROG env)"
  run       Run COMMAND with the settings in its environment
  pick      Pick a setting and print its name
  describe  Print a setting's explanation
  envrc     Print a .envrc block that loads the settings: $PROG envrc >> .envrc
  local     Print a sample .envrc.local, for settings kept out of git: $PROG local > .envrc.local

EOF
            rows=("${globals[@]}" "-V, --version|Print version")
            ;;
        get | set) printf 'Arguments:\n  [NAME]  Setting name; without it, pick one\n\n' ;;
        run) printf 'Arguments:\n  <COMMAND>...\n\n' ;;
        describe) printf 'Arguments:\n  <NAME>\n\n' ;;
    esac
    case "$cmd" in
        import) ! $HAS_FORCE || rows=("-f, --force|Overwrite stored settings with the values .env assigns") ;;
        get) rows=("-r, --reveal|Print only the value, for scripts") ;;
        env)
            ! $HAS_REFS || rows=("-r, --refs|Print example.env with op:// references (no secrets)")
            rows+=("-D, --direnv|For .envrc: first print \`watch_file\`, so direnv reloads on changes")
            ;;
        pick) rows=("-n, --new|Also allow typing a name that isn't listed") ;;
        envrc) rows=("-s, --scope <SCOPE>|Who gets the settings: the shell, or only \`$PROG run\` commands
[default: shell] [possible values: shell, command]") ;;
    esac
    if [[ -n "$cmd" ]]; then rows+=("${globals[@]}"); fi
    echo "Options:"
    print_options "${rows[@]}"
    case "$cmd" in
        import) printf '\n%s\n' "$HELP_IMPORT" ;;
        list)
            cat <<EOF

missing: in example.env but not stored (import or set it)
extra:   stored but not in example.env
EOF
            ;;
        set) printf '\nReads the value from a hidden prompt, or stdin: pbpaste | %s set NAME\n%s\n' "$PROG" "$HELP_SET" ;;
        env)
            printf "\nUnstored settings get example.env's default. Won't print to a terminal.\n"
            [[ -z "$HELP_ENV" ]] || printf '%s\n' "$HELP_ENV"
            ;;
        envrc)
            echo
            [[ -z "$HELP_ENVRC" ]] || printf '%s\n' "$HELP_ENVRC"
            cat <<EOF
--scope shell: every program started from the shell gets the settings.
--scope command: the block only configures $PROG; give the settings to
  one command at a time with \`$PROG run -- COMMAND\`.
EOF
            ;;
        local)
            cat <<EOF

The block \`$PROG envrc\` prints loads .envrc.local, if there is one, after
its own settings. The sample sets OP_ACCOUNT, the 1Password account op uses,
to \$OP_ACCOUNT, else my.1password.com. Keep the file out of git: a
.gitignore line \`.env*\` covers it.
EOF
            ;;
    esac
}

# ---- example.env and settings files

# Setting names in example.env, in file order, without repeats.
# Commented-out settings are skipped.
example_names() {
    LC_ALL=C sed -nE 's/^([A-Za-z_][A-Za-z0-9_]*)=.*/\1/p' "$EXAMPLE" | awk '!seen[$0]++'
}

# Whether example.env lists NAME.
in_example() {
    grep -qxF -- "$1" <<<"$(example_names)"
}

# Names assigned in FILE by `NAME=...` or `export NAME=...` lines.
assigned_names() {
    LC_ALL=C awk '{
        l = $0
        if (l ~ /^export[ \t]/) { l = substr(l, 7); sub(/^[[:space:]]+/, "", l) }
        if (match(l, /^[A-Za-z_][A-Za-z0-9_]*=/)) { n = substr(l, 1, RLENGTH - 1); if (!seen[n]++) print n }
    }' "$1"
}

# The comment that explains NAME in example.env, without the `# `. A comment
# covers the settings below it, up to the next blank line or comment.
comment() {
    NAME="$1" LC_ALL=C awk '
        { sub(/\r$/, "") }
        /^#/ { if (prev == "setting") buf = ""; sub(/^# ?/, ""); buf = buf $0 "\n"; prev = "comment"; next }
        /^[[:space:]]*$/ { buf = ""; prev = ""; next }
        /^[A-Za-z_][A-Za-z0-9_]*=/ { if (index($0, ENVIRON["NAME"] "=") == 1) { printf "%s", buf; exit } prev = "setting"; next }
        { buf = ""; prev = "" }
    ' "$EXAMPLE"
}

# First line of NAME's explanation.
summary() {
    comment "$1" | sed -n 1p
}

# Source FILES in bash, in order (later files win), with `set -a +u` like
# .envrc, and set SV_NAMES/SV_VALUES to NAMES (newline-separated) and their
# values. Names the files leave unset get "". Values come back through a pipe.
source_values() {
    local names="$1" entry
    shift
    SV_NAMES=()
    SV_VALUES=()
    [[ -n "$names" ]] || return 0
    # The files may set anything, even PATH: print with the builtin, and use
    # variable names they won't
    while IFS= read -r -d '' entry; do
        SV_NAMES+=("${entry%%=*}")
        SV_VALUES+=("${entry#*=}")
    done < <(__secrets_names="$names" bash --noprofile --norc -c '
        for __secrets_n in $__secrets_names; do unset "$__secrets_n"; done
        set -a +u
        for __secrets_f; do source "$__secrets_f" >&2; done
        set +a
        for __secrets_n in $__secrets_names; do
            builtin printf "%s=%s\0" "$__secrets_n" "${!__secrets_n-}"
        done
    ' bash "$@" </dev/null)
}

# Create directory DIR, and any missing parents, with mode 700.
make_private_dir() {
    [[ -d "$1" ]] && return
    { (umask 077 && mkdir -p "$1") && chmod 700 "$1"; } || die 1 "$PROG: Can't create $1"
}

# A file `set` and `import` rewrite after changing a setting, so direnv
# (watching it: `env --direnv`) reloads. 1Password has no file to watch.
# Holds no secrets.
stamp() {
    local common
    common="$(git -C "$TOP" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" \
        || die 1 "$PROG: git -C $TOP rev-parse --path-format=absolute --git-common-dir failed"
    echo "$common/secrets_${REL:+/$REL}/changed"
}

touch_stamp() {
    local stamp dir now
    stamp="$(set -e; stamp)" || exit
    dir="${stamp%/*}"
    make_private_dir "$dir"
    if [[ -n "${EPOCHREALTIME:-}" ]]; then now="${EPOCHREALTIME/[.,]/}000"; else now="$(date +%s)000000000"; fi
    echo "$now" >"$stamp" || die 1 "$PROG: Can't write $stamp"
}

# ---- Stored settings (after store_load)

# Index of NAME in S_NAMES (the first, if several); fails if it isn't stored.
stored_index() {
    local i
    for ((i = 0; i < ${#S_NAMES[@]}; i++)); do
        [[ "${S_NAMES[i]}" != "$1" ]] || { echo "$i"; return 0; }
    done
    return 1
}

# Names in example.env, then stored names it doesn't list: sets ALL.
all_names() {
    local names n
    names="$(example_names)"
    ALL=()
    if [[ -n "$names" ]]; then
        while IFS= read -r n; do ALL+=("$n"); done < <(printf '%s\n' "$names")
    fi
    for n in ${S_NAMES[@]+"${S_NAMES[@]}"}; do
        grep -qxF -- "$n" < <(printf '%s\n' "$names") || ALL+=("$n")
    done
}

# The same names, one per line.
all_names_lines() {
    all_names
    [[ ${#ALL[@]} -eq 0 ]] || printf '%s\n' "${ALL[@]}"
}

# Every setting with its value as `export NAME='value'` lines: the stored
# value, else example.env's default. Reads every value before printing any.
# With VALID_ONLY, skips stored names the shell can't export.
resolve() {
    local valid_only="$1" n i v d_names=() d_values=() out=""
    store_load
    source_values "$(example_names)" "$EXAMPLE"
    d_names=(${SV_NAMES[@]+"${SV_NAMES[@]}"})
    d_values=(${SV_VALUES[@]+"${SV_VALUES[@]}"})
    all_names
    for n in ${ALL[@]+"${ALL[@]}"}; do
        if $valid_only && ! [[ "$n" =~ $NAME_RE ]]; then continue; fi
        if i="$(trap - ERR; stored_index "$n")"; then
            v="${S_VALUES[i]}"
        else
            v=""
            for ((i = 0; i < ${#d_names[@]}; i++)); do
                [[ "${d_names[i]}" != "$n" ]] || { v="${d_values[i]}"; break; }
            done
        fi
        out="${out}export $n=$(sh_quote "$v")"$'\n'
    done
    printf '%s' "$out"
}

# ---- Picking a setting

# Let the user pick one of the newline-separated NAMES. With ALLOW_NEW
# (true/false) they may type a name that isn't listed. Uses fzf if
# installed, showing each setting's explanation as they move through the
# list; otherwise a numbered menu. Cancelling exits 130.
pick() {
    local names="$1" allow_new="$2" out status=0 name
    [[ -n "$names" ]] || $allow_new || die 1 "No settings to pick from"

    if command -v fzf >/dev/null; then
        local args=(--preview "$(sh_quote "$SELF") describe {}" --preview-window "down,5,wrap")
        if $allow_new; then
            # --print-query prints what was typed, then the match (if any)
            args+=(--print-query --prompt "Setting (or type a new one): ")
        else
            args+=(--prompt "Setting: ")
        fi
        out="$(trap - ERR; printf '%s' "$names" | fzf "${args[@]}")" || status=$?
        # 1: no match (fine when typing a new name); 130: cancelled
        name="${out##*$'\n'}"
        name="$(printf '%s' "$name" | awk '{ sub(/^[[:space:]]+/, ""); sub(/[[:space:]]+$/, ""); print }')"
        [[ $status -eq 0 ]] || { $allow_new && [[ $status -eq 1 ]]; } || exit 130
        [[ -n "$name" ]] || exit 130
        echo "$name"
        return
    fi

    [[ -t 0 ]] || die 2 "Name required (no terminal for the menu)"
    local list=() line i=0 answer n
    if [[ -n "$names" ]]; then
        while IFS= read -r line; do list+=("$line"); done < <(printf '%s\n' "$names")
    fi
    for line in ${list[@]+"${list[@]}"}; do
        i=$((i + 1))
        printf '%3d) %s  %s\n' "$i" "$line" "$(summary "$line")" >&2
    done
    if $allow_new; then
        printf '%3d) (new name)\n' "$((${#list[@]} + 1))" >&2
    fi
    while true; do
        printf 'Setting: ' >&2
        answer=""
        IFS= read -r answer || [[ -n "$answer" ]] || { echo >&2; exit 130; }
        answer="$(printf '%s' "$answer" | awk '{ sub(/^[[:space:]]+/, ""); sub(/[[:space:]]+$/, ""); print }')"
        [[ "$answer" =~ ^\+?[0-9]{1,18}$ ]] || continue
        n=$((10#${answer#+}))
        if [[ $n -ge 1 && $n -le ${#list[@]} ]]; then
            echo "${list[n - 1]}"
            return
        fi
        if $allow_new && [[ $n -eq $((${#list[@]} + 1)) ]]; then
            printf 'New name: ' >&2
            answer=""
            IFS= read -r answer || [[ -n "$answer" ]] || { echo >&2; exit 130; }
            answer="$(printf '%s' "$answer" | awk '{ sub(/^[[:space:]]+/, ""); sub(/[[:space:]]+$/, ""); print }')"
            [[ -n "$answer" ]] || exit 130
            echo "$answer"
            return
        fi
    done
}

# ---- 1Password: what esecrets and dsecrets share

# Set S_NAMES/S_VALUES from JSON, an array of {name, value} (strings).
load_json_settings() {
    local json="$1" n v
    printf '%s' "$json" | "$JQ" -e 'all(.[]; .name + .value | explode | any(. == 0) | not)' >/dev/null \
        || die 1 "$LABEL has a setting with a NUL character, which bash can't hold"
    S_NAMES=()
    S_VALUES=()
    while IFS= read -r -d '' n && IFS= read -r -d '' v; do
        S_NAMES+=("$n")
        S_VALUES+=("$v")
    done < <(printf '%s' "$json" | "$JQ" -j '.[] | "\(.name)\u0000\(.value)\u0000"')
}

# The values import copies to 1Password, for example.env's settings and,
# with EXTRA (true/false), the ones .env assigns that example.env doesn't
# list: .env's if there is one, else example.env's defaults. Sets
# SV_NAMES/SV_VALUES; OVERWRITE: with FORCE, the names .env assigns; and
# EXTRA: the names .env assigns that example.env doesn't list (both
# newline-separated).
import_values() {
    local force="$1" extra="$2" names assigned n
    names="$(example_names)"
    [[ -n "$names" ]] || die 1 "No settings in $EXAMPLE"
    OVERWRITE=""
    EXTRA=""
    if [[ -e "$TOP/.env" ]]; then
        assigned="$(assigned_names "$TOP/.env")"
        if $force; then OVERWRITE="$assigned"; fi
        while IFS= read -r n; do
            [[ -n "$n" ]] || continue
            grep -qxF -- "$n" <<<"$names" || EXTRA="$EXTRA${EXTRA:+$'\n'}$n"
        done <<<"$assigned"
        if $extra && [[ -n "$EXTRA" ]]; then names="$names"$'\n'"$EXTRA"; fi
        source_values "$names" "$EXAMPLE" "$TOP/.env"
    else
        echo >&2 "No .env: using the defaults in example.env"
        source_values "$names" "$EXAMPLE"
    fi
}

# Warn about EXTRA, the settings .env has that example.env doesn't list
# (newline-separated). WHAT says what import did with them; RERUN
# (true/false), that it must run again once example.env lists them.
report_extra() {
    local what="$1" rerun="$2" then="" names
    [[ -n "$EXTRA" ]] || return 0
    if $rerun; then then=" Then import again."; fi
    names="${EXTRA//$'\n'/ }"
    # Yellow, on a terminal unless NO_COLOR is set (https://no-color.org)
    if [[ -t 1 && -z "${NO_COLOR:-}" ]]; then names=$'\e[33m'"$names"$'\e[0m'; fi
    echo "⚠️  $what settings that example.env doesn't list: $names"
    echo "   Add each one to example.env, with a comment saying what it's for.$then"
}

# SV_NAMES/SV_VALUES as a JSON object.
values_json() {
    local i
    for ((i = 0; i < ${#SV_NAMES[@]}; i++)); do
        printf '%s' "${SV_VALUES[i]}" | "$JQ" -Rs --arg n "${SV_NAMES[i]}" '{($n): .}'
    done | "$JQ" -s 'add // {}'
}

# Report what import did: names ADDED, OVERWROTE and KEPT (space-separated).
report_import() {
    local added="$1" overwrote="$2" kept="$3" force="$4" why
    echo "Added: ${added:-none}"
    [[ -z "$overwrote" ]] || echo "Overwrote from .env: $overwrote"
    if [[ -n "$kept" ]]; then
        if $force; then why="not in .env"; else why="--force overwrites"; fi
        echo "Kept (already in 1Password; $why): $kept"
    fi
}

# ---- Commands

cmd_list() {
    local name status i
    store_load
    all_names
    for name in ${ALL[@]+"${ALL[@]}"}; do
        if ! in_example "$name"; then
            status=extra
        elif ! i="$(trap - ERR; stored_index "$name")"; then
            status=missing
        elif [[ -z "${S_VALUES[i]}" ]]; then
            status=empty
        else
            status="set"
        fi
        printf '%-28s %-8s %s\n' "$name" "$status" "$(summary "$name")"
    done
}

cmd_get() {
    local name="$1" reveal="$2" i="" state=missing
    store_load
    if [[ -z "$name" ]]; then
        name="$(set -e; pick "$(set -e; all_names_lines)" false)" || exit
    fi
    [[ "$name" =~ $NAME_RE ]] || die 2 "Invalid setting name: $name"
    if i="$(trap - ERR; stored_index "$name")"; then
        if [[ -z "${S_VALUES[i]}" ]]; then state=empty; else state="set"; fi
    fi
    if [[ $state == missing ]] && ! in_example "$name"; then
        die 1 "$name isn't in example.env or $LABEL"
    fi
    if $reveal; then
        [[ $state != missing ]] \
            || die 1 "$name isn't in $LABEL: run \`$PROG import\`, or \`$PROG set $name\`"
        printf '%s' "${S_VALUES[i]}"
        return
    fi
    comment "$name" | sed 's/^/# /'
    case "$state" in
        missing) echo "$name=(missing; \`$PROG import\` or \`$PROG set\` adds it)" ;;
        empty) echo "$name=(empty)" ;;
        *) echo "$name=(set; --reveal shows it)" ;;
    esac
}

cmd_set() {
    local name="$1" value
    if [[ -z "$name" ]]; then
        if $SET_ANY_NAME; then
            store_load
            name="$(set -e; pick "$(set -e; all_names_lines)" true)" || exit
        else
            name="$(set -e; pick "$(example_names)" false)" || exit
        fi
    fi
    [[ "$name" =~ $NAME_RE ]] || die 2 "Invalid setting name: $name"
    $SET_ANY_NAME || in_example "$name" \
        || die 2 "$name isn't in example.env: add it there, with a comment, first"
    # Before the value, so nobody types a secret that can't be saved
    store_prepare_set "$name"

    # The value: from a hidden prompt after the explanation, or from stdin
    # when piped (trailing newlines dropped, like `$(cat)`). Never from the
    # command line.
    if [[ -t 0 ]]; then
        comment "$name" | sed 's/^/# /' >&2
        value=""
        IFS= read -rsp "$name: " value || true
        echo >&2
    else
        value="$(cat; printf x)"
        value="${value%x}"
        while [[ "$value" == *$'\n' ]]; do value="${value%$'\n'}"; done
    fi
    printf '%s' "$value" | store_write "$name" || exit 1
    touch_stamp
}

cmd_env() {
    local direnv="$1" stamp exports
    if [[ -t 1 ]]; then
        die 2 "Not printing secret values to the terminal. Use eval \"\$($PROG env)\" in .envrc,
\`$PROG run -- COMMAND\`, or \`$PROG list\` to see what's set."
    fi
    if $direnv; then
        stamp="$(set -e; stamp)" || exit
        echo "watch_file $(sh_quote "$EXAMPLE") $(sh_quote "$stamp")${WATCH:+ $WATCH}"
    fi
    # All or nothing
    exports="$(set -e; resolve false)" || exit
    [[ -z "$exports" ]] || printf '%s\n' "$exports"
}

cmd_run() {
    local exports
    exports="$(set -e; resolve true)" || exit
    # Load the settings into this shell (no value travels in an argument),
    # then become COMMAND
    eval "$exports" 2>/dev/null || true
    # Executables only, as execvp finds them (not functions or builtins)
    type -P -- "$1" >/dev/null || die 127 "$1: No such file or directory (os error 2)"
    exec -- "$@"
}

cmd_envrc() {
    local scope="$1" lines
    # First, as it may fail
    lines="$(set -e; store_envrc)" || exit
    if [[ $scope == shell ]]; then
        echo "# Load this project's settings and secrets with the $PROG tool ($PROG -h)."
        echo "# example.env lists and explains them. Made by \`$PROG envrc\`."
    else
        echo "# Configure the $PROG tool ($PROG -h) for this project's settings and secrets."
        echo "# example.env lists and explains them. Made by \`$PROG envrc --scope command\`."
    fi
    printf '%s\n' "$lines"
    # source_env_if_exists also watches it, so direnv reloads on changes
    cat <<EOF

# .envrc.local, kept out of git, holds settings for this machine, such as
# OP_ACCOUNT (the 1Password account). \`$PROG local\` prints a sample.
source_env_if_exists .envrc.local

EOF
    if [[ $scope == shell ]]; then
        ! $ONEPASSWORD || echo "# After changes in the 1Password app, run \`direnv reload\`"
        cat <<EOF
if ! has $PROG; then
    log_error "$PROG not found: install it to load this project's settings"
    return 0
fi

eval "\$($PROG env --direnv)"
EOF
    else
        # `run` reads fresh values every time: no watch_file, no reload
        cat <<EOF
# Settings are NOT loaded into this shell. Give them to one command at a time:
#   $PROG run -- COMMAND ARGS...
if ! has $PROG; then
    log_error "$PROG not found: install it to run commands with this project's settings"
fi
EOF
    fi
}

# A sample .envrc.local, with $OP_ACCOUNT, else my.1password.com.
cmd_local() {
    local account="${OP_ACCOUNT:-my.1password.com}"
    cat <<EOF
# Settings for this machine, kept out of git. .envrc loads this file after
# its own settings, so these override them. Made by \`$PROG local\`.

# The 1Password account op uses: a sign-in address, account UUID or user ID
# (\`op account list\`). my.1password.com is the address of individual and
# family accounts; a business account has its own, e.g. yourco.1password.com.
export OP_ACCOUNT=$(quote_value "$account")
EOF
}

main() {
    local cmd="" args=() dashdash=false a flags used argc=$# row any_global=false repo cwd place
    local force=false reveal=false refs=false direnv=false new=false scope=shell

    # Options may come before or after the command, as with clap
    while [[ $# -gt 0 ]]; do
        a="$1"
        shift
        # run: everything from the first word of COMMAND on is COMMAND's
        if $dashdash || { [[ $cmd == run ]] && [[ ${#args[@]} -gt 0 ]]; }; then
            args+=("$a")
            continue
        fi
        # run takes COMMAND words that look like options, except the global ones
        if [[ $cmd == run && "$a" == -?* && "$a" != -- && "$a" != -h && "$a" != --help ]] \
            && ! is_global_option "$a"; then
            args+=("$a")
            continue
        fi
        # Boolean short flags this command takes, for bundles like -rD
        case "$cmd" in
            "") flags=V ;;
            import) flags=""; ! $HAS_FORCE || flags=f ;;
            get) flags=r ;;
            env) flags=D; ! $HAS_REFS || flags=rD ;;
            pick) flags=n ;;
            *) flags="" ;;
        esac
        if [[ "$a" =~ ^-[A-Za-z][A-Za-z]+$ && "h$flags" == *"${a:1:1}"* ]]; then
            set -- "-${a:1:1}" "-${a:2}" "$@"
            continue
        fi
        case "$a" in
            --) dashdash=true ;;
            -h | --help) help "$cmd"; exit 0 ;;
            -V | --version)
                [[ -z "$cmd" ]] || usage_error "$cmd" "unexpected argument '$a' found"
                echo "$PROG $VERSION"
                exit 0
                ;;
            -s | --scope | --scope=* | -s?*)
                [[ $cmd == envrc ]] || usage_error "$cmd" "unexpected argument '$a' found"
                if [[ $a == -s || $a == --scope ]]; then
                    [[ $# -gt 0 ]] || value_error "a value is required for '--scope <SCOPE>' but none was supplied
  [possible values: shell, command]"
                    a="$1"
                    shift
                else
                    a="${a#--scope=}"; a="${a#-s}"; a="${a#=}"
                fi
                [[ $a == shell || $a == command ]] \
                    || value_error "invalid value '$a' for '--scope <SCOPE>'
  [possible values: shell, command]"
                scope="$a"
                ;;
            -f | --force)
                { [[ $cmd == import ]] && $HAS_FORCE; } || usage_error "$cmd" "unexpected argument '$a' found"
                force=true
                ;;
            -r | --reveal | --refs)
                case "$cmd:$a" in
                    get:-r | get:--reveal) reveal=true ;;
                    env:-r | env:--refs) $HAS_REFS || usage_error "$cmd" "unexpected argument '$a' found"; refs=true ;;
                    *) usage_error "$cmd" "unexpected argument '$a' found" ;;
                esac
                ;;
            -D | --direnv) [[ $cmd == env ]] || usage_error "$cmd" "unexpected argument '$a' found"; direnv=true ;;
            -n | --new) [[ $cmd == pick ]] || usage_error "$cmd" "unexpected argument '$a' found"; new=true ;;
            -?*)
                global_option "$a" "$@" || usage_error "$cmd" "unexpected argument '$a' found"
                shift "$SHIFT"
                ;;
            *)
                if [[ -n "$cmd" ]]; then
                    args+=("$a")
                    continue
                fi
                case "$a" in
                    import | setup) cmd=import ;;
                    list | get | set | env | run | pick | describe | envrc | local) cmd="$a" ;;
                    *) usage_error "" "unrecognized subcommand '$a'" ;;
                esac
                ;;
        esac
    done

    # clap's usage line for missing and conflicting arguments lists the
    # options in use, from the command line or the environment
    used="$PROG $cmd"
    if $refs; then used="$used --refs"; fi
    for row in ${GLOBAL_OPTIONS[@]+"${GLOBAL_OPTIONS[@]}"}; do
        global_fields "$row"
        if [[ -n "${!G_VAR}" ]]; then
            used="$used --$G_LONG <$G_VALUE>"
            any_global=true
        fi
    done
    case "$cmd" in
        "")
            [[ $argc -gt 0 ]] || $any_global || { help "" >&2; exit 2; }
            usage_error "" "'$PROG' requires a subcommand but one was not provided
  [subcommands: import, setup, list, get, set, env, run, pick, describe, envrc, local]"
            ;;
        get | set) [[ ${#args[@]} -le 1 ]] || usage_error "$cmd" "unexpected argument '${args[1]}' found" ;;
        describe)
            [[ ${#args[@]} -ge 1 ]] || usage_error describe "the following required arguments were not provided:
  <NAME>" "$used <NAME>"
            [[ ${#args[@]} -le 1 ]] || usage_error describe "unexpected argument '${args[1]}' found"
            ;;
        run)
            [[ ${#args[@]} -ge 1 ]] || usage_error run "the following required arguments were not provided:
  <COMMAND>..." "$used <COMMAND>..."
            ;;
        *) [[ ${#args[@]} -eq 0 ]] || usage_error "$cmd" "unexpected argument '${args[0]}' found" ;;
    esac
    if $refs && $direnv; then
        usage_error env "the argument '--refs' cannot be used with '--direnv'" "$used"
    fi

    # Needs no project: it may be printed anywhere
    [[ $cmd != local ]] || { cmd_local; exit 0; }

    # The project: the nearest directory with example.env, from here up to
    # the top of the repo. REL: where it is in the repo ("" at the top).
    repo="$(trap - ERR; git rev-parse --show-toplevel 2>/dev/null)" || die 1 "Run inside the git repo"
    repo="$(cd -P "$repo" && pwd -P)"
    cwd="$(pwd -P)"
    TOP="$cwd"
    while [[ ! -e "$TOP/example.env" && "$TOP" == "$repo"/* ]]; do TOP="${TOP%/*}"; done
    REL="${TOP#"$repo"}"
    REL="${REL#/}"
    # The document's or Environment's name when none is given: the repo's
    # name, then the project's path in it, joined with - (myrepo-web-api)
    DEFAULT_NAME="${repo##*/}${REL:+-${REL//\//-}}"
    DEFAULT_NAME="${DEFAULT_NAME#-}"
    [[ -n "$DEFAULT_NAME" ]] || DEFAULT_NAME=settings
    EXAMPLE="$TOP/example.env"
    if [[ ! -e "$EXAMPLE" ]]; then
        place="$repo"
        [[ "$cwd" == "$repo" ]] || place="$cwd, or a directory above it in the repo"
        die 1 "No example.env in $place.
Create it first, listing each setting as a NAME= line below a comment that
explains it. Then run \`$PROG import\`."
    elif [[ -d "$EXAMPLE" ]]; then
        die 1 "Can't read $EXAMPLE: Is a directory (os error 21)"
    elif [[ ! -r "$EXAMPLE" ]]; then
        die 1 "Can't read $EXAMPLE: Permission denied (os error 13)"
    fi

    case "$cmd" in
        describe) comment "${args[0]}"; exit 0 ;;
        envrc) cmd_envrc "$scope"; exit 0 ;;
    esac

    LABEL=""
    WATCH=""
    store_open
    case "$cmd" in
        import) store_import "$force"; touch_stamp ;;
        list) cmd_list ;;
        get) cmd_get "${args[0]:-}" "$reveal" ;;
        set) cmd_set "${args[0]:-}" ;;
        env) if $refs; then store_refs; else cmd_env "$direnv"; fi ;;
        run) cmd_run "${args[@]}" ;;
        pick)
            store_load
            pick "$(set -e; all_names_lines)" "$new"
            ;;
    esac
}
