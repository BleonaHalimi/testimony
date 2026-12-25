# An event ticketing app: organizers, events, ticket holds and QR check-in, with a small JSON
# API beside its web pages. On Laravel Rust 0.5 and SQLite. See ../run.sh for what each setting
# is for.

REPOSITORY="https://github.com/l-howmun/ticketrs"
# The commit Testimony was first tried on, 25 December 2026.
REVISION="496de345812d525552b129b494e8257ac6f96161"

setup() {
    cp .env.example .env
    mkdir -p storage/app
    # One test file uses Unix file permissions and doesn't compile on Windows, which would stop
    # every test from running. It tests the app's deploy scripts, not its HTTP API.
    if [[ "${OSTYPE:-}" == msys* || "${OSTYPE:-}" == cygwin* ]]; then
        rm tests/self_hosting_ops.rs
    fi
}

# Passwords and webhook secrets its tests use.
SECRETS=(
    "Str0ng!Pass#2026"
    "Str0ng!NewPass#2026"
    "Attacker!Pass#2026"
    "An0ther!Pass#2026"
    "global-webhook-secret-value-123456"
    "webhook-only-secret-value-123456"
    "super-secret-toyyib-key-0123456789abcdef"
)

# Ticket codes such as `TKT-QXWKWHCBSK` and order references such as `TK-P114C9Q8` come from
# `laravel::str::random`, and a ticket's QR payload is signed over its code, so they really are
# different on every run. Testimony can't tell them from a change yet.
KNOWN_UNSTABLE=(
    'field `([^`]*\.)?(code|payload|reference|order_reference|client_reference_id|order_url)` has a different value$'
)

# The tier name in a check-in's result, renamed in its JSON.
CHANGE_FILE="src/actions/check_ins.rs"
CHANGE_FIELD="tier_name"
CHANGE_RENAME="ticket_tier"
EXPECTED_CHANGE='`[^`]*tier_name` was renamed to `[^`]*ticket_tier`'
