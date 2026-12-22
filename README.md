# Testimony

Your tests already know your API. Let them testify.

![Recording the tests, building the docs page, and the check failing after a field is renamed](assets/demo.gif)

Testimony records the real requests and responses your [Laravel Rust](https://laravel.com/rust) app's tests make, and turns them into a docs page. Every example on the page is something your API actually returned, so the docs can't drift from the code: `cargo testimony check` fails CI when they do.

- Endpoints are grouped by name, each with the success and error responses your tests saw.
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

It adds nothing to your app unless `TESTIMONY_RECORD` is set, so it's safe to leave in production.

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

**Before you publish the page, read it.** Testimony hides values by their names, such as `password`, `token`, `api_key` and the `Authorization` header. A secret in a field called something else, or personal data in a test fixture, would appear on the page.

## Keep the docs up to date in CI

Commit `docs/api`. Then have CI record the tests and check the docs still match:

```yaml
- run: cargo install cargo-testimony
- run: rm -rf target/testimony
- run: cargo test
  env:
    TESTIMONY_RECORD: "1"
- run: cargo testimony check
```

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

Each recorded endpoint takes its summary and description from the document, and endpoints no test calls are shown with "No example yet". Routes match even when their parameters are named differently, such as `{id}` and `{book}`.

Only JSON documents are read. Convert a YAML one to JSON first. Swagger 2.0 documents aren't read.

## Options

| Option | Default | |
| --- | --- | --- |
| `--recordings <dir>` | `target/testimony` | Where the tests saved recordings |
| `--out <dir>` | `docs/api` | The docs folder to write or check |
| `--openapi <file>` | none | An OpenAPI 3 JSON document |
| `--title <text>` | the last build's, or "API reference" | The page title |
| `--base-url <url>` | the last build's, or `https://api.example.com` | The address in code samples |

The recorder reads two environment variables: `TESTIMONY_RECORD`, which turns recording on, and `TESTIMONY_PATH`, which changes where recordings go. A relative path starts at the directory the tests run in, which in a workspace is the package's own directory.

## What gets recorded

Only JSON responses from routes in the `api` group, along with the request that produced them and the route pattern, such as `/api/books/{book}`. Empty responses, such as a `204 No Content`, are recorded too. Other content types and streamed responses pass through untouched.

Recording never changes what your app does. Your handlers get the same body bytes, your tests get the same responses, and a request with an invalid JSON body reaches your handler as it would without Testimony. Its body just isn't recorded.

For each endpoint and status code, the page shows one example. When tests produce several, the one kept is chosen by its content, not by which test ran first, so the page is the same however the tests are ordered. Strings are compared last, so a random value such as an order number changes only its own field, not which example is shown.

Not yet handled:

- Multipart request bodies aren't recorded.
- Numeric IDs are recognised by name (`id`, `*_id` and similar), UUIDs and ULIDs by their shape, and dates only in ISO 8601, so other volatile values can still change the docs between runs.
- Values your app makes up at random, such as a slug with a random suffix or an order number from `laravel::str::random`, change the docs on every run. Give them fixed values in your tests.

## Crates

| Crate | Job |
| --- | --- |
| [`testimony`](crates/testimony) | The core: the recording format, hiding secrets, stable examples, the page and comparing versions |
| [`laravel-testimony`](crates/laravel-testimony) | The recorder: a service provider and middleware for Laravel Rust |
| [`cargo-testimony`](crates/cargo-testimony) | The `build` and `check` commands |

## Licence

MIT. See [LICENSE](LICENSE).
