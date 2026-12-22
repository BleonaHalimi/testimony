# Files added to the starter

`scripts/compatibility/projects/starter.sh` copies these over a fresh copy of the official
starter, [laravel/rust](https://github.com/laravel/rust), before Testimony is tried on it.
The starter has one API route, so these add a small resource with the shapes real APIs have:
auto-increment IDs, timestamps, a `201` with a `Location`, a `204`, a `404` and a `422`.

- `src/config/database.rs` uses SQLite instead of Postgres, so no database server is needed.
- `src/http/handlers/users.rs` and `src/routes/api.rs` add `/api/users`.
- `tests/users.rs` calls every route, with fixed values: the starter's user factory makes up
  names with Faker, and random values change the docs on every run.
