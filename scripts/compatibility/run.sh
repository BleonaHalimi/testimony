#!/usr/bin/env bash
# Tries Testimony on real Laravel Rust apps, each pinned to a known commit.
#
#   scripts/compatibility/run.sh                 every app in projects/
#   scripts/compatibility/run.sh rewind          one app
#   UPSTREAM=1 scripts/compatibility/run.sh      each app's latest commit instead of its pin
#
# For each app it:
#
#   1. clones it into target/compatibility/<name> and checks out the pinned commit;
#   2. adds the local laravel-testimony and registers its provider;
#   3. records the app's own tests, which must still pass;
#   4. builds the docs, with the app's OpenAPI document when it has one;
#   5. searches the recordings and the docs for the secrets its tests use;
#   6. records again from scratch RUNS times, and runs `check` after each: with no change
#      to the code, the docs must stay the same;
#   7. renames a response field, records again, and expects `check` to report the rename.
#
# A report for each app is written to target/compatibility/<name>.md, with the logs of every
# step in target/compatibility/<name>-logs, and to the GitHub Actions job summary when there is
# one. The exit code is 1 when any app failed.
#
# An app is described by a file in projects/: see projects/rewind.sh.

set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
work_root="${WORK_DIR:-$root/target/compatibility}"

# A path a native program can read: Windows programs don't understand /c/... paths.
native() {
    if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}

log() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }

# The cargo-testimony binary, built once from this checkout.
build_cli() {
    log "Building cargo-testimony"
    cargo build --release --quiet -p cargo-testimony --manifest-path "$root/Cargo.toml"
    cli="$root/target/release/cargo-testimony"
    [[ -x "$cli" ]] || cli="$cli.exe"
}

testimony() { "$cli" testimony "$@"; }

# Run one app. Sets `failed` when a step fails; the other steps still run where they can.
run_project() {
    local file="$1"

    # What a project file may set, with the defaults.
    local NAME REPOSITORY=""
    NAME="$(basename "$file" .sh)"
    local REVISION="" TEST_COMMAND="cargo test" APP_FILE="src/app.rs"
    local RUNS="${RUNS:-3}" CHANGE_FILE="" CHANGE_FIELD="" CHANGE_RENAME="" EXPECTED_CHANGE=""
    # An app with only web routes: it's here to show the recorder breaks none of its tests, and
    # it must record nothing.
    local WEB_ONLY=0
    local -a SECRETS=() KNOWN_UNSTABLE=()
    unset -f setup openapi 2>/dev/null || true
    # shellcheck source=/dev/null
    source "$file"

    local work="$work_root/$NAME"
    local recordings="$work/target/testimony"
    local docs="$work/target/testimony-docs"
    local report="$work_root/$NAME.md"
    local logs="$work_root/$NAME-logs"
    local failed=0 revision
    mkdir -p "$logs"
    : >"$report"

    say() { printf '%s\n' "$*" | tee -a "$report"; }
    pass() { say "- ✅ $*"; }
    fail() { say "- ❌ $*"; failed=1; }

    say "## $NAME"
    say ""

    log "$NAME: cloning $REPOSITORY"
    # This runs inside an `if`, where `set -e` is off, so each step that must work says so.
    if [[ ! -d "$work/.git" ]]; then
        git clone --quiet --filter=blob:none "$REPOSITORY" "$work" || { fail "can't clone it"; return 1; }
    fi
    git -C "$work" fetch --quiet origin || { fail "can't fetch it"; return 1; }
    if [[ "${UPSTREAM:-0}" == 1 ]]; then
        revision="$(git -C "$work" rev-parse origin/HEAD)"
    else
        revision="$REVISION"
    fi
    # A clean checkout of the commit. The build cache in target/ is kept.
    git -C "$work" checkout --quiet --force --detach "$revision" || { fail "can't check out $revision"; return 1; }
    git -C "$work" clean --quiet -fdx -e target
    rm -rf "$recordings" "$docs"
    say "Commit \`${revision:0:12}\` of $REPOSITORY."
    say ""

    log "$NAME: adding laravel-testimony"
    (cd "$work" && cargo add --quiet laravel-testimony --path "$(native "$root/crates/laravel-testimony")") \
        || { fail "can't add laravel-testimony to it"; return 1; }
    if ! grep -q 'Application::configure()' "$work/$APP_FILE"; then
        fail "\`$APP_FILE\` has no \`Application::configure()\` to register the provider on"
        return 1
    fi
    # Register the provider right after the first `Application::configure()`.
    sed -i.bak '0,/Application::configure()/s//Application::configure()\n        .with_providers(|providers| { providers.add(laravel_testimony::TestimonyServiceProvider); })/' \
        "$work/$APP_FILE"
    rm -f "$work/$APP_FILE.bak"
    if declare -F setup >/dev/null; then
        log "$NAME: setting up"
        (cd "$work" && setup) || { fail "its setup failed"; return 1; }
    fi

    # Record the app's own tests into an empty folder. `$1` names the log; the rest are passed
    # to the test command.
    record() {
        local name="$1"
        shift
        rm -rf "$recordings"
        (cd "$work" && TESTIMONY_RECORD=1 TESTIMONY_PATH="$(native "$recordings")" $TEST_COMMAND "$@") \
            >"$logs/$name.log" 2>&1
    }

    local -a spec=()
    if declare -F openapi >/dev/null; then
        log "$NAME: exporting its OpenAPI document"
        if (cd "$work" && openapi "$(native "$work/openapi.json")") >"$logs/openapi.log" 2>&1; then
            spec=(--openapi "$(native "$work/openapi.json")")
        else
            fail "exporting the OpenAPI document failed: see \`openapi.log\`"
        fi
    fi
    local -a paths=(--recordings "$(native "$recordings")" --out "$(native "$docs")")

    # The tests that failed in a log, by name.
    failures() { grep -E '^test .* FAILED$' "$1" | sed -E 's/^test (.*) \.\.\. FAILED$/\1/' | sort -u; }

    # First without the recorder, so a test that fails anyway isn't blamed on Testimony.
    log "$NAME: running its tests without recording"
    (cd "$work" && TESTIMONY_RECORD=0 $TEST_COMMAND --no-fail-fast) >"$logs/control.log" 2>&1 || true
    log "$NAME: recording its tests"
    record baseline --no-fail-fast || true
    local broken already
    broken="$(comm -13 <(failures "$logs/control.log") <(failures "$logs/baseline.log"))"
    already="$(failures "$logs/control.log" | wc -l | tr -d ' ')"
    if [[ -n "$broken" ]]; then
        fail "tests that pass without the recorder fail with it: $(echo "$broken" | tr '\n' ' ')"
    elif [[ "$already" -gt 0 ]]; then
        pass "the recorder broke none of the app's tests ($already fail without it too: see \`control.log\`)"
    else
        pass "the app's tests all pass with the recorder"
    fi
    local count
    count="$(find "$recordings" -name '*.json' 2>/dev/null | wc -l | tr -d ' ')"
    if [[ "$WEB_ONLY" -eq 1 ]]; then
        if [[ "$count" -eq 0 ]]; then
            pass "nothing was recorded, as expected: the app has no \`api\` routes"
        else
            fail "$count recordings were made, but the app has no \`api\` routes"
        fi
        say ""
        return "$failed"
    fi
    if [[ "$count" -eq 0 ]]; then
        fail "nothing was recorded"
        return 1
    fi

    log "$NAME: building the docs"
    if testimony build "${paths[@]}" "${spec[@]}" --title "$NAME" >"$logs/build.log" 2>&1; then
        pass "$(cat "$logs/build.log" | tr -d '\n') From $count recordings."
    else
        fail "\`cargo testimony build\` failed: $(cat "$logs/build.log")"
        return 1
    fi

    log "$NAME: searching for secrets"
    local leaks=""
    for secret in "${SECRETS[@]}"; do
        if grep -rqF -- "$secret" "$recordings" "$docs"; then
            leaks+=" \`$secret\`"
        fi
    done
    # A JSON Web Token, whatever it's called.
    if grep -rqE 'eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.' "$recordings" "$docs"; then
        leaks+=" a JSON Web Token"
    fi
    if [[ -z "$leaks" ]]; then
        pass "none of the ${#SECRETS[@]} secrets the tests use, and no JSON Web Token, reached the recordings or the docs"
    else
        fail "secrets reached the recordings or the docs:$leaks"
    fi

    # The changes `check` reported that this project doesn't already expect.
    unexpected() {
        local line pattern known
        grep '^  - ' "$1" | while IFS= read -r line; do
            known=0
            for pattern in "${KNOWN_UNSTABLE[@]}"; do
                if [[ "$line" =~ $pattern ]]; then known=1; break; fi
            done
            [[ "$known" -eq 1 ]] || printf '%s\n' "$line"
        done
    }

    log "$NAME: recording $RUNS more times, checking after each"
    local stable=0 run code
    for run in $(seq 1 "$RUNS"); do
        record "run-$run" --no-fail-fast || true
        code=0
        testimony check "${paths[@]}" "${spec[@]}" >"$logs/check-$run.log" 2>&1 || code=$?
        if [[ "$code" -eq 0 ]]; then
            stable=$((stable + 1))
        elif [[ "$code" -eq 1 && -z "$(unexpected "$logs/check-$run.log")" ]]; then
            stable=$((stable + 1))
        else
            say "  Run $run, \`check-$run.log\`:"
            say '  ```text'
            unexpected "$logs/check-$run.log" | head -20 | sed 's/^/  /' | tee -a "$report" >/dev/null
            [[ "$code" -eq 1 ]] || sed 's/^/  /' "$logs/check-$run.log" | tee -a "$report" >/dev/null
            say '  ```'
        fi
    done
    local known_note=""
    case ${#KNOWN_UNSTABLE[@]} in
        0) ;;
        1) known_note=", apart from 1 known kind of random value" ;;
        *) known_note=", apart from ${#KNOWN_UNSTABLE[@]} known kinds of random value" ;;
    esac
    if [[ "$stable" -eq "$RUNS" ]]; then
        pass "\`check\` passed on $stable of $RUNS fresh recordings with no code change$known_note"
    else
        fail "\`check\` passed on only $stable of $RUNS fresh recordings with no code change$known_note"
    fi

    if [[ -n "$CHANGE_FILE" ]]; then
        log "$NAME: renaming \`$CHANGE_FIELD\` to \`$CHANGE_RENAME\`"
        # A serde attribute on the field's first declaration renames it in the JSON.
        if ! grep -qE "^\s*(pub )?$CHANGE_FIELD:" "$work/$CHANGE_FILE"; then
            fail "\`$CHANGE_FILE\` has no field \`$CHANGE_FIELD\` to rename"
        else
            sed -i.bak -E "0,/^(\s*)((pub )?$CHANGE_FIELD:)/s//\1#[serde(rename = \"$CHANGE_RENAME\")]\n\1\2/" "$work/$CHANGE_FILE"
            rm -f "$work/$CHANGE_FILE.bak"
            # The app's own tests may check the field, so they're allowed to fail here.
            record change --no-fail-fast || true
            code=0
            testimony check "${paths[@]}" "${spec[@]}" >"$logs/check-change.log" 2>&1 || code=$?
            if [[ "$code" -eq 1 ]] && grep -qE -- "$EXPECTED_CHANGE" "$logs/check-change.log"; then
                pass "\`check\` reported the change: $(grep -E -- "$EXPECTED_CHANGE" "$logs/check-change.log" | head -1 | sed 's/^ *- //')"
            else
                fail "\`check\` didn't report the change (exit code $code): see \`check-change.log\`"
            fi
            git -C "$work" checkout --quiet -- "$CHANGE_FILE"
        fi
    fi

    say ""
    return "$failed"
}

main() {
    local -a files=()
    if [[ $# -eq 0 ]]; then
        files=("$here"/projects/*.sh)
    else
        for name in "$@"; do files+=("$here/projects/$name.sh"); done
    fi

    mkdir -p "$work_root"
    build_cli
    local status=0 file name
    for file in "${files[@]}"; do
        [[ -f "$file" ]] || { echo "No such project: $file" >&2; exit 2; }
        name="$(basename "$file" .sh)"
        if ! run_project "$file"; then status=1; fi
        if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
            cat "$work_root/$name.md" >>"$GITHUB_STEP_SUMMARY"
        fi
    done
    log "Reports are in $work_root"
    return "$status"
}

main "$@"
