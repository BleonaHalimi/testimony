# A Bitcoin trading desk: a web app with sign-in forms and Inertia pages, and no `api` routes,
# so nothing is recorded. It's here to show the recorder breaks none of a web app's 139 tests. On
# Laravel Rust 0.5 and SQLite. See ../run.sh for what each setting is for.

REPOSITORY="https://github.com/nige-n15/breakwater"
# The commit Testimony was first tried on, 25 December 2026.
REVISION="6415ff78346374d809153094a1096c47ececf5ab"

setup() {
    cp .env.example .env
    mkdir -p storage/app
}

WEB_ONLY=1

SECRETS=(
    "correct horse battery"
)
