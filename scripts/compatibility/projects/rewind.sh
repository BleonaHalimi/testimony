# A music history app: timestamps with trimmed fractions, and `304` responses.
# The file's name is the app's name. See ../run.sh for what each setting is for.

REPOSITORY="https://github.com/aaronarich/rewind"
# The commit Testimony was first tried on, 21 December 2026.
REVISION="10f0b228d6d40ed8ef4f0f90e4fd82ca66471b0b"

# Values its tests send, which must never be saved.
SECRETS=(
    "correct-password"
    "secret-password"
    "wrong-password"
    "app-token"
    "DO_NOT_PERSIST"
)

# The public API's `album`, renamed in its JSON.
CHANGE_FILE="src/http/handlers/public_api.rs"
CHANGE_FIELD="album"
CHANGE_RENAME="album_name"
EXPECTED_CHANGE='`[^`]*album` was renamed to `[^`]*album_name`'
