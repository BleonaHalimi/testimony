# Changelog

The three crates, `testimony`, `laravel-testimony` and `cargo-testimony`, are released together and share a version. The project follows [semantic versioning](https://semver.org/). Before 1.0, a minor release (0.2, 0.3) may change how something works and a patch release won't.

## Unreleased

The first release. Testimony records the requests and responses a Laravel Rust app's tests make, turns them into one self-contained API docs page, and fails CI with `cargo testimony check` when the page no longer matches the API.

It works with Laravel Rust 0.4 and 0.5, and needs Rust 1.99 or later.
