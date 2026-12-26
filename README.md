# Testimony

[![crates.io](https://img.shields.io/crates/v/laravel-testimony.svg)](https://crates.io/crates/laravel-testimony) [![docs.rs](https://docs.rs/laravel-testimony/badge.svg)](https://docs.rs/laravel-testimony) [![CI](https://github.com/BleonaHalimi/testimony/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/BleonaHalimi/testimony/actions/workflows/ci.yml) [![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue.svg)](LICENSE)

Your tests already know your API. Let them testify.

![Recording the tests, building the docs page, and the check failing after a field is renamed](assets/demo.gif)

Testimony records the real requests and responses your [Laravel Rust](https://laravel.com/rust) app's tests make, and turns them into a docs page. Every example on the page is something your API actually returned, and `cargo testimony check` fails CI when the API stops matching the docs: when an example changes, or a field appears in or goes from any recorded response.

- Endpoints are grouped by their OpenAPI tag or their path, each with the success and error responses your tests saw. The menu can be searched (press `/`) and its groups folded, so a page with hundreds of endpoints is still easy to find your way around.
- The page has a dark mode, which follows the reader's system until they switch it, and works on phones, where the menu stays at the top of the screen.
- JSON, form and file upload requests are shown as they were sent, with code samples that send them the same way. Of an upload, only each file's name, type and size are kept, never its contents.
- Code samples come in curl, JavaScript and PHP.
- Passwords, tokens, cookies and login headers are hidden before anything is saved.
- IDs, UUIDs, ULIDs and dates are normalised, in bodies, paths, query strings and headers, so the docs don't change between test runs.
- Endpoints in an `openapi.json` that no test calls are listed as having no example yet.

See [the demo page](https://bleonahalimi.github.io/testimony/), built from this repo's demo app.

Testimony works with Laravel Rust 0.4 and 0.5, and needs Rust 1.99 or later.

## Get your docs

**1. Add the recorder and the command.**

```shell
cargo add laravel-testimony
cargo install cargo-testimony
```

**2. Register the recorder** in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_testimony::TestimonyServiceProvider);
    })
```

It adds nothing to your app unless `TESTIMONY_RECORD` is set, and it only records when `APP_ENV` is `testing`, as it is in tests, or `local`. So it's safe to leave in production: a deployed app never records, even with `TESTIMONY_RECORD` set by mistake.

**3. Record your tests.** Your existing tests are enough; anything that calls a route in the `api` group is recorded.

```shell
TESTIMONY_RECORD=1 cargo test
```

In PowerShell, run `$env:TESTIMONY_RECORD=1; cargo test`. Recordings are saved in `target/testimony`.

**4. Build the page.**

```shell
cargo testimony build --title "Bookshelf API" --base-url https://bookshelf.test
```

Open `docs/api/index.html`. It's one file with no other assets, so you can host it anywhere. The title and base URL are remembered, so next time `cargo testimony build` is enough.

**Before you publish the page, read it.** Testimony hides values by their names, such as `password`, `token`, `api_key` and the `Authorization` header, tokens in URLs, and keys in well-known formats such as `sk_live_…` and `ghp_…`. A secret in a field called something else, or personal data in a test fixture, would appear on the page. A field called just `code` isn't hidden, because error and country codes are called that too: name a one-time code `otp` or `verification_code`. The rules are in [How it works](docs/how-it-works.md#2-hiding-secrets).

## Keep the docs up to date in CI

Commit `docs/api`. Then have CI record the tests and check the docs still match:

```yaml
- run: cargo install cargo-testimony --version 0.1.0 --locked
- run: rm -rf target/testimony
- run: cargo test
  env:
    TESTIMONY_RECORD: "1"
- run: cargo testimony check
```

Pin the version, as above, so a new release of `cargo-testimony` can't change what CI checks. After you upgrade it, run `cargo testimony build` and commit `docs/api`. A newer version may draw the page differently; until you rebuild, `check` warns that `index.html` doesn't match, but it still passes, because the API it shows is the same.

When the API changes, the check fails and says how:

```text
The docs in docs/api are out of date. Since they were built:

  - GET /api/books/{book} (200): the response field `title` was renamed to `name`

If the API changed on purpose, run `cargo testimony build` and commit docs/api.
```

Recordings add up between runs: each test run adds files and never deletes any. Delete `target/testimony` before you record, or an old response can hide a change. That goes for CI too, because a cache of `target` can keep old recordings.

Each recording is written under a temporary name and then renamed, so a test run that stops halfway leaves whole recordings only.

## Add the endpoints no test calls

If another crate generates an OpenAPI 3.0 or 3.1 `openapi.json` for your app, pass it to both commands:

```shell
cargo testimony build --openapi openapi.json
cargo testimony check --openapi openapi.json
```

Each recorded endpoint takes its summary, description and first tag from the document, and endpoints no test calls are shown with "No example yet". Endpoints with a tag are grouped under it on the page; the rest are grouped by their path. Routes match even when their parameters are named differently, such as `{id}` and `{book}`.

Only JSON documents are read. Convert a YAML one to JSON first. Swagger 2.0 documents aren't read.

## Options

| Option | Default | |
| --- | --- | --- |
| `--recordings <dir>` | `target/testimony` | Where the tests saved recordings |
| `--out <dir>` | `docs/api` | The docs folder to write or check |
| `--openapi <file>` | none | An OpenAPI 3 JSON document |
| `--title <text>` | the last build's, or "API reference" | The page title |
| `--base-url <url>` | the last build's, or `https://api.example.com` | The address in code samples |

The recorder reads two environment variables: `TESTIMONY_RECORD`, which turns recording on, and `TESTIMONY_PATH`, which changes where recordings go. A relative path starts at the directory the tests run in, which in a workspace is the package's own directory. It records only when `APP_ENV` is `testing` or `local`, and reads at most 10 MiB of a body: a larger request is passed on untouched with its body noted but not recorded, and a larger response isn't recorded.

## What gets recorded

Only JSON responses from routes in the `api` group, along with the request that produced them and the route pattern, such as `/api/books/{book}`. Empty responses, such as a `204 No Content`, are recorded too. Other content types and streamed responses pass through untouched.

A request's body is recorded when it's JSON, a form (`application/x-www-form-urlencoded`) or an upload (`multipart/form-data`). Of an upload, each file's name, type and size are recorded, never its contents. Any other body, such as XML, CSV or invalid JSON, isn't recorded: the page says what type it was instead of showing no body.

Recording never changes what your app does. Your handlers get the same body bytes, your tests get the same responses, and a request with an invalid JSON body reaches your app as it would without Testimony.

For each endpoint and status code, the page shows one example. When tests produce several, the one kept is chosen by its content, not by which test ran first, so the page is the same however the tests are ordered. Strings are compared last, so a random value such as an order number changes only its own field, not which example is shown.

The fields of the other recordings are kept too, so `check` notices a field that goes from any response, not only from the example shown. Their values and headers aren't kept: a value that changes only in a response that isn't the example goes unnoticed.

Not yet handled:

- Request bodies other than JSON, forms and uploads aren't recorded, and neither are responses that aren't JSON.
- Numeric IDs are recognised by name (`id`, `*_id` and similar), UUIDs and ULIDs by their shape, Unix timestamps by name (`created_at`, `exp` and similar), and dates when a whole value is an ISO 8601 or SQL-style date, such as `2026-12-22T09:41:07Z` or `2026-12-22 09:41:07`, with any time zone. Other volatile values, such as an HTTP-style date (`Sat, 26 Dec 2026 00:47:40 GMT`) or a date in the middle of a sentence, can still change the docs between runs.
- Values your app makes up at random, such as a slug with a random suffix or an order number from `laravel::str::random`, change the docs on every run. Give them fixed values in your tests.

## Crates

| Crate | Job |
| --- | --- |
| [`testimony`](crates/testimony) | The core: the recording format, hiding secrets, stable examples, the page and comparing versions |
| [`laravel-testimony`](crates/laravel-testimony) | The recorder: a service provider and middleware for Laravel Rust |
| [`cargo-testimony`](crates/cargo-testimony) | The `build` and `check` commands |

## With a coding agent

The [Testimony skill](https://github.com/BleonaHalimi/testimony-skill) teaches a coding agent, such as Claude Code, to set Testimony up in an app, write tests that make good examples, and fix a `check` that fails on every run without hiding real changes:

```shell
npx skills add BleonaHalimi/testimony-skill
```

## Licence

MIT. See [LICENSE](LICENSE).
