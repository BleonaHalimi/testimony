# Changelog

The three crates, `testimony`, `laravel-testimony` and `cargo-testimony`, are released together and share a version. The project follows [semantic versioning](https://semver.org/). Before 1.0, a minor release (0.2, 0.3) may change how something works and a patch release won't.

## 0.1.0 (2026-12-23)

The first release. Testimony records the requests and responses a Laravel Rust app's tests make, turns them into one self-contained API docs page, and fails CI with `cargo testimony check` when the page no longer matches the API.

It works with Laravel Rust 0.4 and 0.5, and needs Rust 1.99 or later.

- Request bodies are recorded as JSON, forms or uploads. Of an upload, each file's name, type and size are kept, never its contents. A body of any other type is noted on the page with its type.
- Code samples send a form or an upload the way it was sent: `--data-urlencode` and `-F` for curl, `URLSearchParams` and `FormData` for JavaScript, `asForm()` and `attach()` for PHP.
- `check` reports when a request's body is sent another way, such as a form where it was JSON.
- Endpoints are grouped by their OpenAPI tag when they have one. A large path group is split by the path's next word.
- The page's menu can be searched, and its groups fold. With more than 40 endpoints, they start folded.
- The page is about a quarter smaller, and the browser only lays out the endpoints near the screen.
- The page has a dark mode. It follows the system's setting until the reader chooses with the button by the title, and remembers the choice.
- On a phone, the menu is a bar at the top of the screen that opens over the page, and buttons and links are big enough to tap.
