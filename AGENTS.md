# Working on Testimony

Testimony records the requests and responses a Laravel Rust app's tests make, turns them into one self-contained API docs page, and fails CI with `cargo testimony check` when the page no longer matches the API. This file is for anyone changing Testimony itself, people and coding agents alike. To *use* Testimony in an app, read [README.md](README.md) or [llms.txt](llms.txt).

## Layout

| Path | What it is |
| --- | --- |
| `crates/testimony` | The core, with no framework in it: the recording format (`recording.rs`), reading request bodies (`body.rs`), hiding secrets (`redact.rs`), making values stable (`normalize.rs`), picking examples (`examples.rs`), OpenAPI (`openapi.rs`), the page (`page.rs`), code samples (`samples.rs`) and comparing versions (`compare.rs`) |
| `crates/laravel-testimony` | The recorder: a service provider and middleware for Laravel Rust, in one file, `src/lib.rs` |
| `crates/cargo-testimony` | The CLI, `cargo testimony build` and `check` |
| `docs/how-it-works.md` | How every step works, the real apps it was tried on, and what isn't handled yet |
| `docs/benchmarks.md` | Speed and memory at 25, 250 and 2,000 endpoints |
| `scripts/compatibility/` | Runs Testimony on real Laravel Rust apps, pinned to known commits: see the comment at the top of `run.sh` |
| `scripts/benchmark/run.py` | The benchmark behind `docs/benchmarks.md` |

## Before you say a change is done

Run these from the repository root. CI runs the same, on Linux and Windows for every push, and on macOS weekly.

```shell
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

- `TESTIMONY_SYNTAX_CHECK=1 cargo test -p testimony --test samples` runs the generated curl, JavaScript and PHP samples through `bash -n`, `node --check` and `php -l`. Without it, a missing tool skips its check.
- When you touch `crates/laravel-testimony`, also test against the oldest Laravel Rust it supports: `cargo update -p laravel-rust --precise 0.4.0`, `cargo test -p laravel-testimony`, then put `Cargo.lock` back.
- CI fails under 90% line coverage (`cargo llvm-cov --workspace --all-features`).
- In PowerShell, environment variables are set with `$env:TESTIMONY_RECORD=1; cargo test`.

Never weaken or delete a test to make it pass. If a test's expectation is wrong, say why when you change it.

## Rules the code keeps

These are what users rely on. Each has tests; a change that breaks one is a bug, however small it looks.

1. **Recording never changes what the app does.** The handler gets the same body bytes, the client gets the same status, headers and body, and an invalid body reaches the app as it would without Testimony. `crates/laravel-testimony/tests/preserves.rs` compares every route with recording on and off.
2. **A deployed app never records.** The provider adds the middleware only when `TESTIMONY_RECORD` is on *and* `APP_ENV` is `testing` or `local`. Laravel Rust's default `APP_ENV` is `production`.
3. **Memory is bounded.** The middleware reads at most `MAX_BODY` of a body. A larger request is passed on whole, the part already read put back in front of the rest, and isn't recorded. Never read a body with `usize::MAX` as the limit.
4. **Secrets are hidden before anything is written.** Hiding is by name and by well-known value formats, in `redact.rs`. A new kind of secret needs a test in `crates/testimony/tests/secrets.rs`, and in `crates/laravel-testimony/tests/secrets.rs` when it comes through the middleware. A file's contents are never recorded, only its name, type and size.
5. **The docs are the same on every run.** IDs, UUIDs, ULIDs, dates and timestamps are normalised, and the example kept for each status is chosen by its content, never by test order. `tests/stable.rs` in both crates and `tests/properties.rs` check it. Anything that iterates a `HashMap` into output is a bug.
6. **The page is one file that loads nothing.** No CDN, font, script or image from anywhere else, and no tracking. Every recorded value goes through `text()` or `escape()` in `page.rs`, and the page's script never turns data into HTML (no `innerHTML`).
7. **Code samples are safe to paste.** Every recorded value in a sample is quoted for its language: `shell_quote` for curl, `js_string` for JavaScript, `php_string` for PHP.
8. **Old files still read.** A recording or `testimony.json` written by an earlier version must load in this one: give a new field `#[serde(default)]`. Public enums that may grow, such as `Change` and `ChangeKind`, are `#[non_exhaustive]`.
9. **The CLI writes only `index.html` and `testimony.json`** in the output folder, and deletes nothing.

When a change alters the page's HTML, users' `check` will warn until they rebuild. That's expected, but say so in `CHANGELOG.md`.

## Dependencies

Keep them few: the core depends only on `serde`, `serde_json` and `memchr`. A new dependency needs a one-line comment in its `Cargo.toml` saying why, and should already be in the tree when it can. `laravel-testimony` supports `laravel-rust >=0.4, <0.6`; it must build against both. The minimum Rust version is 1.99.

## Writing

The README, `docs/` and doc comments are part of the change: update them in the same change as the code. They're written in plain English, in short sentences, with British spelling (normalised, licence). A comment says why, not what. Error and CLI messages say what happened and what to do next.

## Releases

Don't run `cargo publish` (not even with `--dry-run --allow-dirty` against a changed tree you mean to keep), don't create or push tags, and don't change the version. A version on crates.io can never be replaced. Releases are made by a maintainer through `.github/workflows/release.yml`, from a tag on `main`, and wait for approval in the `crates-io` environment.

## Security

A vulnerability is reported privately, not in a public issue: see [SECURITY.md](SECURITY.md). A change that touches the recorder, secret hiding, the page's escaping or the workflows deserves a second look for the rules above.
