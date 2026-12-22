# A shop API: logins, orders, payments, signed payment webhooks, ULID keys and an OpenAPI
# document from laravel-openapi. See ../run.sh for what each setting is for.

REPOSITORY="https://github.com/farulwananda/laravel-rust-ddd-boilerplate"
# The commit Testimony was first tried on, 21 December 2026.
REVISION="0f45ac3ab25a19587bd442046b1ea156aef4f9c3"

setup() {
    cp .env.example .env
}

# The app's own route table as OpenAPI, so endpoints no test calls are listed too.
openapi() {
    cargo add --quiet laravel-openapi@0.4
    sed -i 's/providers.add(laravel_testimony::TestimonyServiceProvider);/&\n            providers.add(laravel_openapi::OpenApiServiceProvider::new());/' src/app.rs
    cargo run --quiet -- openapi:export --path="$1"
}

SECRETS=(
    "test-api-key"
    "api-test-key"
    "test-client-secret"
    "barubaru1"
    "rahasia123"
)

# Slugs, order numbers and payment references come from `laravel::str::random`, so they
# really are different on every run. Testimony can't tell them from a change yet. Nothing else
# may change: a change to any other field fails the run.
KNOWN_UNSTABLE=(
    'field `([^`]*\.)?(slug|number|reference)` has a different value$'
)

CHANGE_FILE="src/modules/catalog/client.rs"
CHANGE_FIELD="in_stock"
CHANGE_RENAME="available"
EXPECTED_CHANGE='`[^`]*in_stock` was renamed to `[^`]*available`'
