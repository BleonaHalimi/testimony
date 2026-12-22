# The official starter, laravel/rust, as a developer starting from zero gets it, with a small
# resource added: see ../fixtures/starter. See ../run.sh for what each setting is for.

REPOSITORY="https://github.com/laravel/rust"
# Tag v0.5.0, on Laravel Rust 0.5.
REVISION="2b825621c61a6118256dcc3186a084f18ef2da4b"

setup() {
    cp -R "$here/fixtures/starter/src" "$here/fixtures/starter/tests" .
    echo "pub mod users;" >>src/http/handlers/mod.rs
    cargo add --quiet laravel-rust --features database-sqlite
    sed -e 's|^DB_CONNECTION=.*|DB_CONNECTION=sqlite|' \
        -e 's|^DATABASE_URL=.*|DATABASE_URL=sqlite://database/testing.sqlite?mode=rwc|' \
        .env.example >.env
}

SECRETS=(
    "correct-horse-battery"
)

# The User model's `email`, renamed in its JSON.
CHANGE_FILE="src/models/user.rs"
CHANGE_FIELD="email"
CHANGE_RENAME="email_address"
EXPECTED_CHANGE='`[^`]*email` was renamed to `[^`]*email_address`'
