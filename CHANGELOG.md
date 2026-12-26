# Changelog

The three crates, `testimony`, `laravel-testimony` and `cargo-testimony`, are released together and share a version. The project follows [semantic versioning](https://semver.org/). Before 1.0, a minor release (0.2, 0.3) may change how something works and a patch release won't.

## 0.1.0 (unreleased)

The first release. Testimony records the requests and responses a Laravel Rust app's tests make, turns them into one self-contained API docs page, and fails CI with `cargo testimony check` when the page no longer matches the API.

It works with Laravel Rust 0.4 and 0.5, and needs Rust 1.99 or later.

- The recorder only records when `APP_ENV` is `testing` or `local`, so a deployed app never saves its users' traffic, even with `TESTIMONY_RECORD` set by mistake. It reads at most 10 MiB of a body (`MAX_BODY`): a larger request reaches the handler untouched, so the app's own body limits still apply, and a larger response isn't recorded.
- Request bodies are recorded as JSON, forms or uploads. Of an upload, each file's name, type and size are kept, never its contents. A body of any other type is noted on the page with its type.
- Code samples send a form or an upload the way it was sent: `--data-urlencode` and `-F` for curl, `URLSearchParams` and `FormData` for JavaScript, `asForm()` and `attach()` for PHP.
- `check` reports when a request's body is sent another way, such as a form where it was JSON.
- `check` notices a field that goes from any recorded response, not only from the one example the page shows for each status.
- `check` warns, and passes, when only `index.html` differs, as it does after upgrading Testimony: the API it shows is the same.
- Secrets are hidden by name, in JSON fields, form fields such as `user[pin]`, headers, query parameters and route parameters, and by value: `Bearer` and `Basic` credentials, JSON Web Tokens, Laravel Sanctum tokens, private keys, and keys in well-known formats such as `sk_live_…` and `ghp_…`. A URL's query and fragment are hidden wherever the URL appears, also inside another URL.
- UUIDs and ULIDs are made stable inside strings too, such as a URL or `ord_01J…`, and so are times in query strings, such as a signed URL's `expires`. `X-RateLimit-Remaining` is left out, like `Date`, since it changes with the order the tests run in.
- `Authorization` keeps its scheme, so the code samples log in the same way: a token for `Bearer`, a username and password for `Basic` and `Digest`.
- Endpoints are grouped by their OpenAPI tag when they have one. A large path group is split by the path's next word.
- The page's menu can be searched, and its groups fold. With more than 40 endpoints, they start folded.
- The browser only lays out the endpoints near the screen, so a page with hundreds of endpoints opens quickly.
- The page has a dark mode. It follows the system's setting until the reader chooses with the button by the title, and remembers the choice.
- On a phone, the menu is a bar at the top of the screen that opens over the page, and buttons and links are big enough to tap.
