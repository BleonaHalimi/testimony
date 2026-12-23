# How Testimony works

Testimony turns the requests and responses a Laravel Rust app's tests already make into an API docs page, and fails CI when the page no longer matches the API. This document explains what has been built so far, how the pieces fit together, and what testing on real apps showed.

## The three crates

| Crate | What it does | Where |
| --- | --- | --- |
| `testimony` | The core, with no framework in it. It holds the recording format, hides secrets, makes recordings stable, picks one example per response, reads an OpenAPI document, renders the page and compares two versions. | [crates/testimony](../crates/testimony) |
| `laravel-testimony` | The recorder: a service provider and a middleware that save each API request and response while the tests run. | [crates/laravel-testimony](../crates/laravel-testimony) |
| `cargo-testimony` | The `cargo testimony build` and `cargo testimony check` commands. | [crates/cargo-testimony](../crates/cargo-testimony) |

The core has no framework in it, so a recorder for another framework could reuse everything except the middleware.

## The whole flow

```mermaid
flowchart LR
    A["cargo test<br/>TESTIMONY_RECORD=1"] --> B["Recorder middleware<br/>hides secrets"]
    B --> C["target/testimony/*.json<br/>one file per request"]
    C --> D["Load<br/>hide secrets again,<br/>make stable"]
    D --> E["Pick one example<br/>per endpoint and status"]
    O["openapi.json<br/>(optional)"] --> E
    E --> F["docs/api/testimony.json"]
    E --> G["docs/api/index.html"]
    F --> H{"cargo testimony check"}
    C --> H
    H -->|same| I["Up to date"]
    H -->|different| J["Out of date,<br/>with the reasons"]
```

### 1. Recording

The app registers the recorder in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_testimony::TestimonyServiceProvider);
    })
```

The provider reads two environment variables:

- `TESTIMONY_RECORD` turns recording on. When it's off, the provider adds nothing, so it's safe to leave in production.
- `TESTIMONY_PATH` says where recordings go. The default is `target/testimony`.

When recording is on, the provider puts the `RecordTestimony` middleware at the front of the `api` middleware group. For every request to a route in that group, the middleware:

1. Takes the route pattern (`/api/books/{book}`) and the handler's name, which only the router knows at this point.
2. Hides route parameters with secret names, such as `/reset/{token}`, while it still knows the parameters' names.
3. Reads the request body's raw bytes, then hands the same bytes on to the handler. The recorder never parses the body as the app's input, so a body the app would reject, such as invalid JSON, reaches the app and gets the app's own answer. What it keeps depends on the body's `Content-Type`, as `body_format` in the recording says ([body.rs](../crates/testimony/src/body.rs)):

   | Body | Kept as |
   | --- | --- |
   | JSON | The JSON. `body_format` is left out. |
   | A form, `application/x-www-form-urlencoded` | An object of the fields, decoded. A name sent more than once, such as `tags[]`, holds an array. `"body_format": "form"` |
   | An upload, `multipart/form-data` | The fields, as for a form, where a file is `{ "filename", "content_type", "size" }`. A file's contents are never kept. `"body_format": "multipart"` |
   | Anything else, or JSON that doesn't parse | Nothing. `"body_format": "unrecorded"`, and the page says what the `Content-Type` was. |

   Form fields and file names go through the same hiding and normalising as JSON, so a `password` field is hidden and a `user_id` field is numbered.
4. Lets the request run.
5. Saves the exchange if the response is JSON or empty, such as a `204`. Other content types and streamed responses pass through untouched.

Each exchange is saved as its own file, named from the time, the process ID and a counter. Tests run in parallel, so two recordings never share a file. The file is written under a temporary `.partial` name and then renamed to `.json`, so a test run that stops halfway never leaves a half-written recording. Only `.json` files are loaded.

A recording looks like this:

```json
{
  "method": "GET",
  "uri": "/api/users/{username}/stats",
  "handler": "app::http::handlers::public_api::stats",
  "request":  { "path": "/api/users/aaron/stats", "query": null, "headers": [["host", "localhost"]], "body": null },
  "response": { "status": 200, "headers": [["content-type", "application/json"]], "body": { "username": "aaron", "stats": {} } }
}
```

### 2. Hiding secrets

Secrets are hidden twice: when a recording is saved, and again when it is loaded. The second pass covers recordings made by an older version with fewer rules. A hidden value becomes `[hidden]`. Code: [redact.rs](../crates/testimony/src/redact.rs).

A value is hidden when **its name sounds secret**:

- **Any part of the name** matches. A name that contains `password`, `secret`, `token`, `apikey`, `accesskey`, `privatekey`, `credential`, `cookie`, `session`, `csrf` or `xsrf` is hidden, so `access_token`, `refreshToken` and `client_secret` all are.
- **The whole name** matches. Short words such as `key`, `otp`, `pin`, `cvc`, `cvv`, `ssn` and `signature` only count as the whole name, because as a part they'd match ordinary names (`otp` is in `footprint`).
- **The header is a known secret**, or its name contains one. That means `Authorization`, `Proxy-Authorization` and `X-Api-Key`, any header with `auth` in its name, and any header with `signature` in its name (`X-Signature`, `Stripe-Signature`, `X-Hub-Signature-256`).

A value is also hidden when **it looks like a credential**, whatever it's called. That covers `Bearer …`, `Basic …`, `Token …` and `Digest …` values, and JSON Web Tokens.

Some values are kept even under a secret name, because they can't give a secret away:

- `null`, `true` and `false`, so `has_password: true` stays.
- Time fields such as `access_token_expires_at` and `tokenExpiresAt`.

Hiding goes by name, not by value. A secret in a field with an ordinary name, or personal data in a test fixture, would still reach the page. The README tells users to read the page before publishing it.

### 3. Making recordings stable

A test suite run twice gives different IDs, UUIDs and times. Without normalising, the docs would change on every run and `check` would always fail. Each recording is normalised when it is loaded. The files on disk keep the real values. Code: [normalize.rs](../crates/testimony/src/normalize.rs).

| What | Recognised by | Becomes |
| --- | --- | --- |
| Numeric IDs | Field name: `id`, `ids`, `*_id`, `*_ids`, `userId`, `uuid` | 1, 2, 3… in the order they first appear in the recording, so the same ID gets the same number |
| UUIDs | Their shape, anywhere | `00000000-0000-4000-8000-000000000001`, `…002`… |
| ULIDs | Their shape, anywhere: 26 characters of Crockford base32 in one case, starting with 0 to 7 | `01kdwpvng00000000000000001`… in the same case. The first 10 characters encode the stable time. |
| ISO 8601 dates | Their shape, anywhere | Noon on 1 January 2026 UTC, in the same format. Fractions of a second always become `.000000`. |
| Unix timestamps | Field name: `*_at`, `expires`, `exp`, `iat`…, and a value from September 2001 on | `1767268800`, or the same in milliseconds for a 13-digit timestamp. A smaller number, such as `"expires": 3600`, is a duration and is kept. |
| Volatile headers | Name: `Date`, `ETag`, `Last-Modified`, `Expires`, `Content-Length`, `X-Request-Id`… | Removed |
| Dates in headers | Their shape (`X-Timestamp`) | The stable date |
| Reset times in headers | A `*-Reset` header holding a Unix timestamp | The stable timestamp. Seconds left, such as `30`, are kept. |

The same rules apply in request and response bodies, in the request path (`/api/orders/7` becomes `/api/orders/1`), in query strings (`?category_id=01maf…`) and in `Location` headers.

### 4. Picking one example per response

Tests often call the same endpoint many times. The page shows **one example for each endpoint and status code**: one `200`, one `404`, one `422` and so on. Code: [examples.rs](../crates/testimony/src/examples.rs).

The example kept is chosen **by content**, not by which test ran first. Each stable recording is written as JSON with its strings emptied, and the one that sorts first wins. Only when two are the same without their strings are they compared in full. Tests can run in any order, and the same recordings always give the same page.

Strings are left out first because random values are nearly always strings. In the shop app below, three tests got a `200` from `GET /api/v1/orders/{order}`, each with a random order number. Compared in full, the random number decided which order was shown, so its status and total changed on every run too. Now only the number changes.

### 5. Adding an OpenAPI document (optional)

With `--openapi openapi.json`, Testimony reads an OpenAPI 3.0 or 3.1 document that another crate generated. Only JSON is read: a YAML document gets an error that says to convert it, and a Swagger 2.0 document gets an error that says it isn't OpenAPI 3. Code: [openapi.rs](../crates/testimony/src/openapi.rs).

- A recorded endpoint takes its operation's summary, description and first tag. The page groups an endpoint under its tag, and an endpoint with none by its path.
- An operation no test calls is added with "No example yet", so the gaps in the tests show on the page.
- Routes match even when their parameters have different names (`{id}` and `{book}`), and paths are joined to the first server's path (a `/v1/books` operation on a `…/api` server is `/api/v1/books`).
- When two paths are the same route after joining, the first by path wins. A path item that is only a `$ref` isn't followed.

### 6. Writing the docs

`cargo testimony build` writes two files to `docs/api`:

| File | What it is |
| --- | --- |
| `testimony.json` | The snapshot: the title, the base URL and every chosen example. `check` compares against it. |
| `index.html` | The page: one self-contained HTML file, with no other assets, which can be hosted anywhere. |

For each endpoint, the page shows the recorded request and response for every status code. It also has code samples in curl, JavaScript and PHP that send the request again, as JSON, a form or an upload, as it was sent. A hidden value becomes a placeholder the reader fills in, such as `YOUR_TOKEN`, and so does a file to upload, such as `YOUR_COVER_FILE`. Code: [page.rs](../crates/testimony/src/page.rs) and [samples.rs](../crates/testimony/src/samples.rs).

The page is built to stay usable with hundreds of endpoints:

- **Groups.** An endpoint is grouped under its OpenAPI tag, or else the first word of its path after `api` and any version. A path group of more than 15 endpoints is split by the path's next word where at least two endpoints share it, so `/api/admin/users` and `/api/admin/orders` become `Admin users` and `Admin orders`.
- **The menu.** It can be searched by method, path, name or group, and `/` jumps to the search box. Its groups fold; with more than 40 endpoints they start folded. The endpoint being read is marked in the menu.
- **Light and dark.** Every colour has a light and a dark value (`light-dark()`), and the page follows the reader's system until they choose with the button by the title. A one-line script in the `<head>` applies a saved choice before the page is drawn, so it never flashes the other theme.
- **Phones.** Below 900 px wide, the menu is a bar that stays at the top of the screen and opens over the page, and the bar shows the endpoint being read. On touch screens, tabs and menu links are at least 42 px tall.
- **Size and speed.** The browser lays out only the endpoints near the screen (`content-visibility: auto`), and the page avoids markup it doesn't need: JSON keys aren't wrapped in tags, quotes in text aren't escaped, and code samples have short ids. Without its script, the page still works, with every group open and no search box.

The title and base URL are saved in the snapshot, so they only need passing once.

### 7. Checking the docs

`cargo testimony check` builds the snapshot again from the current recordings, without writing it, and compares it with `docs/api/testimony.json`. Code: [compare.rs](../crates/testimony/src/compare.rs) and [cargo-testimony/src/lib.rs](../crates/cargo-testimony/src/lib.rs).

It reports each difference in words a reviewer can act on:

```text
The docs in docs/api are out of date. Since they were built:

  - GET /api/users/{username}/now-playing (200): the response field `track.album` was renamed to `track.album_name`

If the API changed on purpose, run `cargo testimony build` and commit docs/api.
```

| Change | Reported as |
| --- | --- |
| A new or removed endpoint | `new endpoint` / `no longer in the docs` |
| A new or removed status code | `new example` / `this response is no longer recorded` |
| A field added, removed or renamed | Renamed means a field is gone and a new one holds the same value |
| A value changed | `the response field data.title has a different value` |
| A header added, removed or changed | Request or response, by name |
| The request path changed | `the request path changed` |
| The query string changed | `the query string changed` |
| The summary, description or handler changed | Details changed |
| The title or base URL changed | `the title is now …` |
| `index.html` was edited by hand, or built by another version | Its own message |
| `index.html` is missing | `docs/api/index.html is missing` |

`check` exits with code 1 when anything differs. That's what fails CI.

## Testing on real apps

To see whether Testimony works outside its own demo app, it was tried on two public Laravel Rust 0.4 apps, and then on the official starter, on Laravel Rust 0.5. Both use SQLite, so they need no database server. Each was cloned next to the repo, in `../testimony-trials`, and given the local crates as path dependencies.

Each app went through the same steps:

1. Record the tests, then build the docs.
2. Delete the recordings, record again from scratch, and run `check`. With no code change, it must pass every time.
3. Change a response field on purpose, then check that `check` reports it.
4. Search the recordings for the app's real secrets.

### aaronarich/rewind (a music history app)

- 4 endpoints and 24 recordings, with `200`, `304` and `404` responses.
- A renamed field was reported as `track.album was renamed to track.album_name`.
- **Bug found and fixed:** `check` failed now and then with no code change. The app trims trailing zeros from timestamps, so about one value in ten had five fraction digits instead of six. Fractions of a second now always normalise to `.000000`.
- After the fix, `check` passed on 9 fresh recordings out of 9.

### farulwananda/laravel-rust-ddd-boilerplate (a shop API)

- 34 endpoints and 135 recordings, with logins, orders, payments and signed payment webhooks.
- The app's real secrets were hidden: its API key, passwords, Bearer tokens and refresh tokens never appeared in a recording.
- **Bugs found and fixed:**
  - **ULIDs weren't normalised.** The app's keys use Laravel Rust's own `Ulid` type, so dozens of fields changed on every run. ULIDs are now normalised like UUIDs.
  - **Query strings weren't normalised.** IDs and dates in query strings are now normalised.
  - **Dates and reset times in headers weren't normalised.** `X-Timestamp` and `X-RateLimit-Reset` are now normalised.
  - **Webhook signatures were saved in full.** Headers with `signature` in their name are now hidden.
  - **Values that can't be secret were hidden.** Booleans and time fields under secret names are now kept.
- **OpenAPI:** the app's `openapi.json` came from `rivervo/laravel-openapi`. Testimony matched all 34 recorded endpoints and listed the 4 untested ones as "No example yet". Those 4 really had no tests.
- **Still failing:** `check` still fails on slugs, order numbers and payment references. The app makes them with `laravel::str::random`, so they really change on every request. That's in the "Not handled yet" list below.

### The official starter (laravel/rust)

The other two trials show Testimony works in established apps. The starter shows a developer starting from zero can adopt it.

- **Release blocker found and fixed:** Laravel Rust 0.5.0 came out on 22 December 2026, and the starter's current release uses it. `laravel-testimony` required 0.4, so a fresh app would have pulled in two copies of the framework, and the provider wouldn't have compiled against it. The recorder needed no code change for 0.5, so it now accepts both: `laravel-rust = ">=0.4, <0.6"`. Cargo uses whichever one the app already has. CI tests 0.5 from `Cargo.lock`, and a separate job tests 0.4.
- The starter has one API route, `GET /api/version`, and its tests need Postgres. The harness switches it to SQLite and adds a small `/api/users` resource with tests: see [scripts/compatibility/fixtures/starter](../scripts/compatibility/fixtures/starter). Its fixed values avoid the starter's user factory, which makes up names with Faker.
- 5 endpoints from 7 recordings, with `200`, `201` plus `Location`, `204`, `404` and `422`. The password the tests send never reached a recording. `check` passed on 3 fresh recordings out of 3, and reported `email` renamed to `email_address` on the `User` model.

## How it's tested

Most of Testimony can be tested without an app, so most of the tests are in the core crate and run in a few seconds. A bug found on a real app becomes a test here, so it can't come back.

| Tests | What they check | Where |
| --- | --- | --- |
| Secrets | A recording with a secret in every place one can go, each marked `CANARY`: the saved file, the snapshot, the page and every code sample are searched for it. A file saved by an older version with fewer rules is hidden again on load. Hiding twice gives the same result as hiding once. | [testimony/tests/secrets.rs](../crates/testimony/tests/secrets.rs) |
| Stable recordings | IDs in every naming style, UUIDs and ULIDs in either case, malformed ones, dates of every shape, timestamps and durations, and prices and quantities that must not change. | [testimony/tests/stable.rs](../crates/testimony/tests/stable.rs) |
| Examples | One example per endpoint and status, the same for every order of the same recordings, and 400 recordings saved from 8 threads at once, each one whole. | [testimony/tests/examples.rs](../crates/testimony/tests/examples.rs) |
| Comparing | Every kind of change `check` reports, on its own and all at once. | [testimony/tests/compare.rs](../crates/testimony/tests/compare.rs) |
| OpenAPI | 3.0 and 3.1, servers with and without paths, `$ref`s, duplicates, YAML and Swagger 2.0 errors. | [testimony/tests/openapi.rs](../crates/testimony/tests/openapi.rs) |
| The page | Script tags, event handlers and closing tags in every place the page shows API data: all of it is shown as text. | [testimony/tests/page.rs](../crates/testimony/tests/page.rs) |
| Code samples | Each sample, for every method and with awkward text, is checked by `sh -n`, `node --check` and `php -l`. CI sets `TESTIMONY_SYNTAX_CHECK=1`, so a missing tool fails there rather than skipping. | [testimony/tests/samples.rs](../crates/testimony/tests/samples.rs) |
| Properties | `proptest` generates recordings and checks that normalising and hiding are idempotent and deterministic, that normalising keeps the JSON's shape, that the examples don't depend on order, and that a snapshot reads back exactly. | [testimony/tests/properties.rs](../crates/testimony/tests/properties.rs) |
| The recorder | Every request is sent with recording on and with it off, and the client must get the same status, headers and body. Invalid JSON, exact body bytes, 200 concurrent requests. | [laravel-testimony/tests/preserves.rs](../crates/laravel-testimony/tests/preserves.rs) |
| The commands | The real binary, on recordings in a temporary folder: every error message, and what `check` reports. | [cargo-testimony/tests/check.rs](../crates/cargo-testimony/tests/check.rs) |

The property tests found one bug: `serde_json` doesn't read every float back exactly unless its `float_roundtrip` feature is on, so a response with an unusual float could make `check` fail on every run. The feature is now on.

### Real apps, automatically

[scripts/compatibility/run.sh](../scripts/compatibility/run.sh) repeats the real-app trials above, and the starter's, without any setup by hand. Each app is described by a short file in [scripts/compatibility/projects](../scripts/compatibility/projects): its repository, the commit it's pinned to, the secrets its tests use, and a field to rename. For each app the script clones it and adds the local `laravel-testimony`. It runs the app's tests once without recording and once with it, and fails if any test that passed without the recorder fails with it. Then it builds the docs, searches them for the secrets, records 3 more times and runs `check` after each, and then renames the field and expects `check` to report the rename.

The [Compatibility workflow](../.github/workflows/compatibility.yml) runs it on pull requests that change the crates, and every Monday. The Monday run also tries each app's latest commit, in a job that may fail without blocking anything.

## Performance

See [benchmarks.md](benchmarks.md). With 10,000 recordings for 2,000 endpoints, `build` takes a few seconds and up to 235 MiB, and `check` up to about 370 MiB. The page is 35 MiB at that size, about 18 KiB per endpoint, and opens in Chrome in under a second.

## Not handled yet

- **Random values the app makes up**, such as a slug with a random suffix. Testimony can't tell them from a real change. Tests need fixed values for them for now. A later option could mark fields to ignore.
- **Other bodies**: request bodies other than JSON, forms and uploads, and responses that aren't JSON, aren't recorded.
- **One example per status**: when tests send different requests that get the same status, such as two kinds of `422`, the page shows only one of them.
- **Other volatile values**: numeric IDs are only recognised by name, and dates only in ISO 8601.
- **Secrets under ordinary names**: hiding goes by name, so a secret in a field with an ordinary name would reach the page.
- **Very large APIs**: the page is one file, about 18 KiB per endpoint. At 2,000 endpoints it opens quickly but is a 35 MiB download; an API that large would want a page per group, which Testimony doesn't make yet.
- **Docs built before the date and ULID fixes** will show one round of "has a different value" once. Running `cargo testimony build` again fixes it.

## Where things are

| File | What's in it |
| --- | --- |
| [laravel-testimony/src/lib.rs](../crates/laravel-testimony/src/lib.rs) | The service provider and the recording middleware |
| [testimony/src/recording.rs](../crates/testimony/src/recording.rs) | The recording format and how files are saved |
| [testimony/src/redact.rs](../crates/testimony/src/redact.rs) | Hiding secrets |
| [testimony/src/normalize.rs](../crates/testimony/src/normalize.rs) | Making recordings stable |
| [testimony/src/examples.rs](../crates/testimony/src/examples.rs) | Loading recordings and picking examples |
| [testimony/src/openapi.rs](../crates/testimony/src/openapi.rs) | Reading an OpenAPI document |
| [testimony/src/page.rs](../crates/testimony/src/page.rs) | The HTML page |
| [testimony/src/samples.rs](../crates/testimony/src/samples.rs) | The curl, JavaScript and PHP samples |
| [testimony/src/compare.rs](../crates/testimony/src/compare.rs) | What changed between two snapshots |
| [cargo-testimony/src/lib.rs](../crates/cargo-testimony/src/lib.rs) | The `build` and `check` commands |
| [.github/workflows/ci.yml](../.github/workflows/ci.yml) | CI: tests on Linux, Windows and macOS, Rust 1.99, formatting, clippy, the API docs, the packed crates, and a run of the README's steps |
| [scripts/compatibility](../scripts/compatibility) | The real-app trials, one file for each app, and the files added to the starter |
| [scripts/benchmark/run.py](../scripts/benchmark/run.py) | The benchmarks: see [benchmarks.md](benchmarks.md) |
| [.github/workflows/compatibility.yml](../.github/workflows/compatibility.yml) | The real-app trials, on pull requests that change the crates and every Monday |
| [.github/workflows/security.yml](../.github/workflows/security.yml) | `cargo audit` on dependency changes and every Monday, and a review of new dependencies on pull requests |
| [.github/workflows/release.yml](../.github/workflows/release.yml) | Publishes the three crates when a version tag is pushed |
