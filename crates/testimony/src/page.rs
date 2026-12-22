//! The docs page: one self-contained HTML file, with no external files.
//!
//! Each endpoint is shown as the exchange that was recorded: the request, then the response.
//! An endpoint that answered with several status codes has one exchange for each, and every
//! exchange has code samples that send its request again.

use std::fmt::Write as _;

use serde_json::Value;

use crate::examples::{Endpoint, Examples};
use crate::openapi;
use crate::recording::Recording;
use crate::redact::HIDDEN;
use crate::samples;

/// What the page shows that the recordings don't say.
#[derive(Debug, Clone)]
pub struct PageOptions {
    /// The page's title, usually the API's name.
    pub title: String,
    /// The address code samples send requests to, such as `https://api.example.com`.
    pub base_url: String,
}

impl Default for PageOptions {
    fn default() -> Self {
        Self {
            title: "API reference".to_owned(),
            base_url: "https://api.example.com".to_owned(),
        }
    }
}

/// The docs page for these examples.
#[must_use]
pub fn render(examples: &Examples, options: &PageOptions) -> String {
    let groups = groups(examples);
    let mut nav = String::new();
    let mut content = String::new();

    for (name, endpoints) in &groups {
        let _ = write!(
            nav,
            "<li><a class=\"group\" href=\"#{}\">{}</a><ul>",
            slug(name),
            escape(name)
        );
        let _ = write!(
            content,
            "<section class=\"group\" id=\"{}\" aria-labelledby=\"{0}-title\"><h2 id=\"{0}-title\">{}</h2>",
            slug(name),
            escape(name)
        );
        for endpoint in endpoints {
            let id = endpoint_id(endpoint);
            let untested = if endpoint.examples.is_empty() {
                " class=\"untested\""
            } else {
                ""
            };
            let _ = write!(
                nav,
                "<li{untested}><a href=\"#{id}\"><span class=\"method {}\">{}</span> {}</a></li>",
                method_class(&endpoint.method),
                escape(&endpoint.method),
                escape(&title(endpoint))
            );
            content.push_str(&endpoint_section(endpoint, &id, options));
        }
        nav.push_str("</ul></li>");
        content.push_str("</section>");
    }

    let count = examples.endpoints.len();
    let untested = examples
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.examples.is_empty())
        .count();
    let summary = match (count, untested) {
        (1, 0) => "One endpoint, shown with a request and response recorded from the test suite."
            .to_owned(),
        (_, 0) => format!(
            "{count} endpoints, each shown with a request and response recorded from the test suite."
        ),
        (_, 1) => format!(
            "{count} endpoints. All but one are shown with a request and response recorded from the test suite."
        ),
        _ => format!(
            "{count} endpoints. {} are shown with a request and response recorded from the test suite; {untested} have no example yet.",
            count - untested
        ),
    };
    let empty = if count == 0 {
        "<p class=\"empty\">No examples yet. Run your tests with <code>TESTIMONY_RECORD=1 cargo test</code>, then build this page again.</p>"
    } else {
        ""
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>{STYLE}</style>
</head>
<body>
<a class="skip" href="#content">Skip to the endpoints</a>
<div class="layout">
<aside class="sidebar">
<header class="masthead">
<h1>{title}</h1>
<p>{summary}</p>
</header>
<details class="menu" open>
<summary>Endpoints</summary>
<nav aria-label="Endpoints"><ul>{nav}</ul></nav>
</details>
</aside>
<main id="content">{empty}{content}
<footer><p>Built with Testimony from recorded tests. Values marked <span class="hidden-value">[hidden]</span> were removed before saving.</p></footer>
</main>
</div>
<script>{SCRIPT}</script>
</body>
</html>
"##,
        title = escape(&options.title),
    )
}

/// The endpoints grouped by the first word of their path after `api` and any version, such as
/// `Books` for `/api/v1/books/{book}`. Within a group, endpoints are ordered by path, then by
/// method in the order an API is usually read: GET, POST, PUT, PATCH, DELETE.
fn groups(examples: &Examples) -> Vec<(String, Vec<&Endpoint>)> {
    let mut groups: Vec<(String, Vec<&Endpoint>)> = Vec::new();
    let mut endpoints: Vec<&Endpoint> = examples.endpoints.iter().collect();
    // Compared with parameters written as `{}`, so a route from an OpenAPI document that calls
    // `{author}` `{id}` sorts beside the recorded one.
    endpoints.sort_by_cached_key(|endpoint| {
        let (_, shape) = openapi::route_key(&endpoint.method, &endpoint.uri);
        (
            group_name(&endpoint.uri),
            shape.len(),
            shape,
            method_rank(&endpoint.method),
        )
    });
    for endpoint in endpoints {
        let name = group_name(&endpoint.uri);
        match groups.last_mut() {
            Some((last, members)) if *last == name => members.push(endpoint),
            _ => groups.push((name, vec![endpoint])),
        }
    }
    groups
}

fn group_name(uri: &str) -> String {
    let word = uri
        .split('/')
        .filter(|segment| !segment.is_empty() && !segment.starts_with('{'))
        .find(|segment| {
            *segment != "api"
                && !(segment.starts_with('v') && segment[1..].bytes().all(|b| b.is_ascii_digit()))
        })
        .unwrap_or("General");
    sentence(&word.replace(['-', '_'], " "))
}

fn method_rank(method: &str) -> usize {
    ["GET", "POST", "PUT", "PATCH", "DELETE"]
        .iter()
        .position(|known| known.eq_ignore_ascii_case(method))
        .unwrap_or(5)
}

/// A readable name from the handler. Laravel's resource names become plain verbs, so
/// `books::destroy` and `destroy_book` are both `Delete book`, and `books::index` is
/// `List books`.
fn title(endpoint: &Endpoint) -> String {
    if let Some(summary) = &endpoint.summary {
        return summary.clone();
    }
    let name = snake_case(endpoint.handler.rsplit("::").next().unwrap_or_default());
    let name = name.as_str();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return format!("{} {}", endpoint.method, endpoint.uri);
    }

    let (verb, rest) = name.split_once('_').unwrap_or((name, ""));
    let plain = match verb {
        "index" => Some("List"),
        "store" => Some("Create"),
        "show" => Some("Show"),
        "update" => Some("Update"),
        "destroy" => Some("Delete"),
        _ => None,
    };
    match plain {
        Some(plain) if !rest.is_empty() => format!("{plain} {}", rest.replace('_', " ")),
        // A handler named only `index` takes its subject from the group.
        Some(plain) => {
            let group = group_name(&endpoint.uri).to_lowercase();
            let subject = if verb == "index" {
                group
            } else {
                group.strip_suffix('s').map_or(group.clone(), str::to_owned)
            };
            format!("{plain} {subject}")
        }
        None => sentence(&name.replace('_', " ")),
    }
}

/// `showBook` as `show_book`, so an OpenAPI operation ID reads like a handler name.
fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for character in name.chars() {
        if character.is_ascii_uppercase() {
            if !snake.is_empty() && !snake.ends_with('_') {
                snake.push('_');
            }
            snake.push(character.to_ascii_lowercase());
        } else {
            snake.push(character);
        }
    }
    snake
}

fn sentence(text: &str) -> String {
    let mut characters = text.trim().chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

fn endpoint_id(endpoint: &Endpoint) -> String {
    slug(&format!("{} {}", endpoint.method, endpoint.uri))
}

fn slug(text: &str) -> String {
    let mut slug = String::new();
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_owned()
}

fn method_class(method: &str) -> &'static str {
    match method.to_ascii_uppercase().as_str() {
        "GET" | "HEAD" => "get",
        "POST" => "post",
        "PUT" | "PATCH" => "put",
        "DELETE" => "delete",
        _ => "other",
    }
}

fn endpoint_section(endpoint: &Endpoint, id: &str, options: &PageOptions) -> String {
    let mut html = format!(
        "<article class=\"endpoint\" id=\"{id}\" aria-labelledby=\"{id}-title\">\
         <header><h3 id=\"{id}-title\"><a href=\"#{id}\">{}</a></h3>\
         <p class=\"route\"><span class=\"method {}\">{}</span><code>{}</code></p></header>",
        escape(&title(endpoint)),
        method_class(&endpoint.method),
        escape(&endpoint.method),
        route_pattern(&endpoint.uri),
    );
    if let Some(description) = &endpoint.description {
        for paragraph in description
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let _ = write!(html, "<p class=\"description\">{}</p>", escape(paragraph));
        }
    }
    if endpoint.examples.is_empty() {
        html.push_str(
            "<p class=\"no-example\">No example yet. No test called this endpoint while recording. \
             Add one, then run <code>TESTIMONY_RECORD=1 cargo test</code> again.</p>",
        );
    }

    if endpoint.examples.len() > 1 {
        let _ = write!(
            html,
            "<div class=\"statuses\" role=\"tablist\" aria-label=\"Recorded responses\">"
        );
        for (index, example) in endpoint.examples.iter().enumerate() {
            let status = example.response.status;
            let _ = write!(
                html,
                "<button type=\"button\" role=\"tab\" class=\"status {}\" id=\"{id}-tab-{status}\" aria-controls=\"{id}-{status}\" aria-selected=\"{}\">{}</button>",
                status_class(status),
                index == 0,
                escape(&status_text(status)),
            );
        }
        html.push_str("</div>");
    }

    for (index, example) in endpoint.examples.iter().enumerate() {
        html.push_str(&exchange(
            example,
            &format!("{id}-{}", example.response.status),
            endpoint.examples.len() > 1,
            index == 0,
            options,
        ));
    }
    html.push_str("</article>");
    html
}

/// The route pattern, with its parameters marked.
fn route_pattern(uri: &str) -> String {
    let mut html = String::new();
    for (index, segment) in uri.split('/').enumerate() {
        if index > 0 {
            html.push('/');
        }
        if segment.starts_with('{') {
            let _ = write!(html, "<span class=\"param\">{}</span>", escape(segment));
        } else {
            html.push_str(&escape(segment));
        }
    }
    html
}

fn exchange(
    example: &Recording,
    id: &str,
    tabbed: bool,
    first: bool,
    options: &PageOptions,
) -> String {
    let request = &example.request;
    let response = &example.response;
    let role = if tabbed {
        format!(
            " role=\"tabpanel\" aria-labelledby=\"{id}-tab-{}\"",
            response.status
        )
    } else {
        String::new()
    };
    let hidden = if tabbed && !first { " hidden" } else { "" };

    let mut target = escape(&request.path);
    if let Some(query) = request.query.as_deref().filter(|query| !query.is_empty()) {
        let _ = write!(target, "<span class=\"query\">?{}</span>", escape(query));
    }

    let mut html = format!(
        "<div class=\"exchange\" id=\"{id}\"{role}{hidden}>\
         <section class=\"turn request\" aria-label=\"Request\"><h4>Request</h4>\
         <p class=\"line\"><span class=\"verb\">{}</span> {target}</p>{}{}</section>\
         <section class=\"turn response\" aria-label=\"Response\"><h4>Response</h4>\
         <p class=\"line\"><span class=\"status {}\">{}</span></p>{}{}</section>",
        escape(&example.method),
        headers(
            request
                .headers
                .iter()
                .filter(|(name, _)| shows_request_header(name))
        ),
        body(request.body.as_ref(), "No body"),
        status_class(response.status),
        escape(&status_text(response.status)),
        headers(response.headers.iter()),
        body(Some(&response.body), "No body"),
    );

    let samples = [
        ("curl", "curl", samples::curl(example, &options.base_url)),
        (
            "javascript",
            "JavaScript",
            samples::javascript(example, &options.base_url),
        ),
        ("php", "PHP", samples::php(example, &options.base_url)),
    ];
    html.push_str(
        "<section class=\"samples\" aria-label=\"Code samples\"><div class=\"languages\" role=\"tablist\" aria-label=\"Language\">",
    );
    for (index, (key, label, _)) in samples.iter().enumerate() {
        let _ = write!(
            html,
            "<button type=\"button\" role=\"tab\" data-language=\"{key}\" id=\"{id}-{key}-tab\" aria-controls=\"{id}-{key}\" aria-selected=\"{}\">{label}</button>",
            index == 0
        );
    }
    html.push_str("<button type=\"button\" class=\"copy\">Copy</button></div>");
    for (index, (key, _, code)) in samples.iter().enumerate() {
        let hidden = if index == 0 { "" } else { " hidden" };
        let _ = write!(
            html,
            "<pre class=\"code\" id=\"{id}-{key}\" role=\"tabpanel\" aria-labelledby=\"{id}-{key}-tab\" data-language=\"{key}\" tabindex=\"0\"{hidden}><code>{}</code></pre>",
            escape(code)
        );
    }
    html.push_str("</section></div>");
    html
}

/// Request headers a test client adds by itself tell a reader nothing.
fn shows_request_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    !matches!(
        name.as_str(),
        "host" | "user-agent" | "content-length" | "accept-encoding" | "connection" | "referer"
    ) && !name.starts_with("x-forwarded")
        && !name.starts_with("sec-")
}

fn headers<'a>(headers: impl Iterator<Item = &'a (String, String)>) -> String {
    let mut html = String::new();
    for (name, value) in headers {
        let value = if value == HIDDEN {
            "<span class=\"hidden-value\">[hidden]</span>".to_owned()
        } else {
            escape(value)
        };
        let _ = write!(
            html,
            "<div><dt>{}</dt><dd>{value}</dd></div>",
            escape(&header_case(name))
        );
    }
    if html.is_empty() {
        html
    } else {
        format!("<dl class=\"headers\">{html}</dl>")
    }
}

fn header_case(name: &str) -> String {
    name.split('-').map(sentence).collect::<Vec<_>>().join("-")
}

fn body(body: Option<&Value>, empty: &str) -> String {
    match body {
        None | Some(Value::Null) => format!("<p class=\"no-body\">{empty}</p>"),
        Some(value) => format!(
            "<pre class=\"json\" tabindex=\"0\"><code>{}</code></pre>",
            highlight(&serde_json::to_string_pretty(value).unwrap_or_default())
        ),
    }
}

/// Pretty JSON with its keys, strings, numbers and literals marked for colour.
fn highlight(json: &str) -> String {
    let mut html = String::new();
    let mut characters = json.char_indices().peekable();
    while let Some((start, character)) = characters.next() {
        match character {
            '"' => {
                let mut end = start + 1;
                let mut escaped = false;
                for (index, next) in characters.by_ref() {
                    end = index + next.len_utf8();
                    if escaped {
                        escaped = false;
                    } else if next == '\\' {
                        escaped = true;
                    } else if next == '"' {
                        break;
                    }
                }
                let text = &json[start..end];
                let is_key = json[end..].trim_start().starts_with(':');
                let class = if is_key {
                    "key"
                } else if text == format!("\"{HIDDEN}\"") {
                    "hidden-value"
                } else {
                    "string"
                };
                let _ = write!(html, "<span class=\"{class}\">{}</span>", escape(text));
            }
            '-' | '0'..='9' => {
                let mut end = start + 1;
                while let Some((index, next)) = characters.peek() {
                    if next.is_ascii_digit() || matches!(next, '.' | 'e' | 'E' | '+' | '-') {
                        end = index + 1;
                        characters.next();
                    } else {
                        break;
                    }
                }
                let _ = write!(html, "<span class=\"number\">{}</span>", &json[start..end]);
            }
            't' | 'f' | 'n' => {
                let word = ["true", "false", "null"]
                    .into_iter()
                    .find(|word| json[start..].starts_with(word))
                    .unwrap_or("");
                for _ in 1..word.len() {
                    characters.next();
                }
                if word.is_empty() {
                    html.push_str(&escape(&character.to_string()));
                } else {
                    let _ = write!(html, "<span class=\"literal\">{word}</span>");
                }
            }
            other => html.push_str(&escape(&other.to_string())),
        }
    }
    html
}

fn status_class(status: u16) -> &'static str {
    match status {
        200..=299 => "ok",
        300..=399 => "redirect",
        400..=499 => "client-error",
        _ => "server-error",
    }
}

fn status_text(status: u16) -> String {
    let reason = match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    };
    format!("{status} {reason}").trim_end().to_owned()
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

const STYLE: &str = r#"
:root {
  --paper: #f6f7f9;
  --panel: #ffffff;
  --ink: #1b2330;
  --muted: #5b6575;
  --line: #d8dde5;
  --accent: #0d6c68;
  --code: #f0f3f7;
  --get: #0d6c68;
  --post: #4136a3;
  --put: #8a5200;
  --delete: #b0261e;
  --ok: #1d6b34;
  --client-error: #8a5200;
  --server-error: #b0261e;
  --serif: Charter, "Bitstream Charter", "Sitka Text", Cambria, Georgia, serif;
  --sans: system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
  --mono: ui-monospace, "Cascadia Code", "SF Mono", Menlo, Consolas, "Liberation Mono", monospace;
  color-scheme: light;
}
* { box-sizing: border-box; }
html { scroll-padding-top: 1.5rem; }
body { margin: 0; background: var(--paper); color: var(--ink); font: 16px/1.55 var(--sans); }
a { color: var(--accent); }
:focus-visible { outline: 3px solid var(--accent); outline-offset: 2px; border-radius: 3px; }
code, pre { font-family: var(--mono); font-size: 0.875rem; }
.skip { position: absolute; left: -999px; top: 0; padding: 0.5rem 1rem; background: var(--panel); }
.skip:focus { left: 1rem; top: 1rem; z-index: 10; }

.layout { display: grid; grid-template-columns: 17rem minmax(0, 1fr); min-height: 100vh; }
.sidebar { position: sticky; top: 0; align-self: start; height: 100vh; overflow-y: auto;
  border-right: 1px solid var(--line); background: var(--panel); padding: 2rem 1.25rem; }
.masthead h1 { font: 600 1.6rem/1.2 var(--serif); margin: 0 0 0.5rem; letter-spacing: -0.01em; }
.masthead p { margin: 0 0 1.5rem; color: var(--muted); font-size: 0.875rem; }
.menu summary { display: none; }
.menu ul { list-style: none; margin: 0; padding: 0; }
.menu a { display: flex; gap: 0.5rem; align-items: baseline; padding: 0.3rem 0.5rem;
  border-radius: 4px; color: var(--ink); text-decoration: none; font-size: 0.9rem; }
.menu a:hover { background: var(--paper); }
.menu a.group { font-weight: 600; margin-top: 1rem; padding-left: 0; }
.menu li:first-child > a.group { margin-top: 0; }
.menu .method { min-width: 3.4rem; }
.menu .untested a { color: var(--muted); }

main { padding: 3rem clamp(1.25rem, 5vw, 4rem) 4rem; max-width: 56rem; }
.group > h2 { font: 600 2rem/1.15 var(--serif); margin: 0 0 1.5rem; letter-spacing: -0.015em; }
.group + .group { margin-top: 4.5rem; }
.endpoint { margin: 0 0 3.5rem; }
.endpoint h3 { font: 600 1.3rem/1.3 var(--serif); margin: 0 0 0.4rem; }
.endpoint h3 a { color: inherit; text-decoration: none; }
.endpoint h3 a:hover { text-decoration: underline; text-decoration-thickness: 1px; }
.route { display: flex; flex-wrap: wrap; gap: 0.6rem; align-items: baseline; margin: 0 0 1.25rem; }
.route code { font-size: 0.95rem; overflow-wrap: anywhere; }
.param { color: var(--accent); }

.method { font: 700 0.72rem/1 var(--mono); letter-spacing: 0.02em; }
.method.get { color: var(--get); }
.method.post { color: var(--post); }
.method.put { color: var(--put); }
.method.delete { color: var(--delete); }
.route .method { padding: 0.3rem 0.45rem; border-radius: 4px; border: 1px solid currentColor; }

.statuses { display: flex; flex-wrap: wrap; gap: 0.5rem; margin: 0 0 1rem; }
.statuses button { font: 600 0.85rem/1 var(--sans); padding: 0.5rem 0.8rem; border-radius: 999px;
  border: 1px solid var(--line); background: var(--panel); color: var(--muted); cursor: pointer; }
.statuses button[aria-selected="true"] { color: var(--panel); border-color: transparent; }
.statuses button.ok[aria-selected="true"] { background: var(--ok); }
.statuses button.redirect[aria-selected="true"],
.statuses button.client-error[aria-selected="true"] { background: var(--client-error); }
.statuses button.server-error[aria-selected="true"] { background: var(--server-error); }

/* The exchange: a request and its response, joined like the turns of a transcript. */
.exchange { background: var(--panel); border: 1px solid var(--line); border-radius: 8px; overflow: hidden; }
.turn { position: relative; padding: 1.1rem 1.25rem 1.1rem 2.6rem; }
.turn::before { content: ""; position: absolute; left: 1.25rem; top: 1.45rem; width: 0.55rem; height: 0.55rem;
  border-radius: 50%; border: 2px solid var(--accent); background: var(--panel); }
.request::after { content: ""; position: absolute; left: calc(1.25rem + 0.275rem - 1px); top: 2.2rem; bottom: -1.45rem;
  border-left: 2px solid var(--line); }
.response::before { background: var(--accent); }
.response { border-top: 1px dashed var(--line); }
.turn h4 { font: 600 0.8rem/1 var(--sans); color: var(--muted); margin: 0 0 0.6rem; letter-spacing: 0.01em; }
.line { font: 0.95rem/1.4 var(--mono); margin: 0 0 0.75rem; overflow-wrap: anywhere; }
.verb { font-weight: 700; }
.query { color: var(--muted); }
.status { font-weight: 700; }
.line .status.ok { color: var(--ok); }
.line .status.redirect, .line .status.client-error { color: var(--client-error); }
.line .status.server-error { color: var(--server-error); }
.headers { margin: 0 0 0.75rem; font: 0.82rem/1.5 var(--mono); }
.headers div { display: flex; flex-wrap: wrap; gap: 0 0.5rem; }
.headers dt { color: var(--muted); }
.headers dt::after { content: ":"; }
.headers dd { margin: 0; overflow-wrap: anywhere; }
.no-body { margin: 0; color: var(--muted); font-size: 0.875rem; font-style: italic; }
pre { margin: 0; padding: 0.9rem 1rem; background: var(--code); border-radius: 6px; overflow-x: auto;
  line-height: 1.5; tab-size: 2; }
.json .key { color: #1d3f75; }
.json .string { color: #1d6b34; }
.json .number { color: #8a3d00; }
.json .literal { color: #6a2f8f; }
.hidden-value { color: var(--muted); font-style: italic; }

.samples { border-top: 1px solid var(--line); background: #fbfcfd; padding: 0.9rem 1.25rem 1.1rem; }
.languages { display: flex; gap: 0.25rem; align-items: center; margin: 0 0 0.6rem; }
.languages button { font: 500 0.85rem/1 var(--sans); padding: 0.45rem 0.7rem; border: 0; border-radius: 4px;
  background: none; color: var(--muted); cursor: pointer; }
.languages button[aria-selected="true"] { color: var(--ink); background: var(--code); font-weight: 600; }
.languages .copy { margin-left: auto; border: 1px solid var(--line); background: var(--panel); color: var(--ink); }
.code { white-space: pre; }

footer { margin-top: 4rem; padding-top: 1.25rem; border-top: 1px solid var(--line); color: var(--muted); font-size: 0.85rem; }
.empty { font-size: 1.1rem; }
.description { margin: -0.25rem 0 1.25rem; max-width: 65ch; }
.no-example { margin: 0; padding: 1rem 1.25rem; border: 1px dashed #b4bcc8; border-radius: 8px;
  background: var(--panel); color: var(--muted); }
.no-example code { white-space: nowrap; }

@media (max-width: 900px) {
  .layout { display: block; }
  .sidebar { position: static; height: auto; border-right: 0; border-bottom: 1px solid var(--line); padding: 1.25rem; }
  .masthead p { margin-bottom: 0.75rem; }
  .menu summary { display: list-item; cursor: pointer; font-weight: 600; padding: 0.4rem 0; }
  .menu[open] nav { margin-top: 0.5rem; }
  main { padding-top: 2rem; }
  .group > h2 { font-size: 1.65rem; }
  .turn { padding: 1rem 1rem 1rem 2.3rem; }
  .turn::before { left: 1rem; }
  .request::after { left: calc(1rem + 0.275rem - 1px); }
  .samples { padding: 0.8rem 1rem 1rem; }
}
@media (prefers-reduced-motion: no-preference) {
  html { scroll-behavior: smooth; }
}
@media print {
  .sidebar, .languages, .statuses { display: none; }
  .layout { display: block; }
  .exchange[hidden], .code[hidden] { display: block; }
}
"#;

const SCRIPT: &str = r#"
(() => {
  const menu = document.querySelector(".menu");
  if (menu && window.matchMedia("(max-width: 900px)").matches) menu.open = false;
  document.querySelectorAll(".menu nav a").forEach((link) => link.addEventListener("click", () => {
    if (window.matchMedia("(max-width: 900px)").matches) menu.open = false;
  }));

  // Switching between a status's exchanges.
  document.querySelectorAll(".statuses").forEach((list) => {
    const tabs = [...list.querySelectorAll("[role=tab]")];
    const select = (chosen) => tabs.forEach((tab) => {
      const selected = tab === chosen;
      tab.setAttribute("aria-selected", selected);
      tab.tabIndex = selected ? 0 : -1;
      document.getElementById(tab.getAttribute("aria-controls")).hidden = !selected;
    });
    tabs.forEach((tab, index) => {
      tab.tabIndex = index === 0 ? 0 : -1;
      tab.addEventListener("click", () => select(tab));
      tab.addEventListener("keydown", (event) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
        if (!step) return;
        const next = tabs[(index + step + tabs.length) % tabs.length];
        select(next);
        next.focus();
      });
    });
  });

  // One language for every sample on the page, remembered between visits.
  const showLanguage = (language) => {
    document.querySelectorAll(".samples").forEach((samples) => {
      samples.querySelectorAll("[data-language]").forEach((element) => {
        const selected = element.dataset.language === language;
        if (element.tagName === "BUTTON") element.setAttribute("aria-selected", selected);
        else element.hidden = !selected;
      });
    });
    try { localStorage.setItem("testimony-language", language); } catch (_) {}
  };
  document.querySelectorAll(".languages button[data-language]").forEach((button) =>
    button.addEventListener("click", () => showLanguage(button.dataset.language)));
  try {
    const saved = localStorage.getItem("testimony-language");
    if (saved) showLanguage(saved);
  } catch (_) {}

  document.querySelectorAll(".copy").forEach((button) => button.addEventListener("click", async () => {
    const code = button.closest(".samples").querySelector(".code:not([hidden])");
    try {
      await navigator.clipboard.writeText(code.innerText);
      button.textContent = "Copied";
    } catch (_) {
      button.textContent = "Select the code to copy it";
    }
    setTimeout(() => { button.textContent = "Copy"; }, 2000);
  }));
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html() {
        assert_eq!(
            escape("<b a=\"1\">'&'</b>"),
            "&lt;b a=&quot;1&quot;&gt;&#39;&amp;&#39;&lt;/b&gt;"
        );
    }

    #[test]
    fn highlights_json() {
        assert_eq!(
            highlight(
                "{\n  \"a\": \"<x>\",\n  \"n\": -1.5,\n  \"t\": true,\n  \"p\": \"[hidden]\"\n}"
            ),
            "{\n  <span class=\"key\">&quot;a&quot;</span>: <span class=\"string\">&quot;&lt;x&gt;&quot;</span>,\n  \
             <span class=\"key\">&quot;n&quot;</span>: <span class=\"number\">-1.5</span>,\n  \
             <span class=\"key\">&quot;t&quot;</span>: <span class=\"literal\">true</span>,\n  \
             <span class=\"key\">&quot;p&quot;</span>: <span class=\"hidden-value\">&quot;[hidden]&quot;</span>\n}"
        );
    }

    #[test]
    fn names() {
        assert_eq!(group_name("/api/v2/order-items/{item}"), "Order items");
        assert_eq!(group_name("/api"), "General");
        assert_eq!(slug("GET /api/books/{book}"), "get-api-books-book");
        assert_eq!(status_text(422), "422 Unprocessable Content");
        assert_eq!(status_text(299), "299");
    }

    #[test]
    fn titles_use_plain_verbs() {
        let endpoint = |handler: &str, uri: &str| Endpoint {
            method: "GET".to_owned(),
            uri: uri.to_owned(),
            handler: handler.to_owned(),
            summary: None,
            description: None,
            examples: vec![],
        };
        for (handler, uri, title) in [
            (
                "app::books::destroy_book",
                "/api/books/{book}",
                "Delete book",
            ),
            ("app::books::index", "/api/books", "List books"),
            ("app::books::show", "/api/books/{book}", "Show book"),
            ("app::auth::login", "/api/login", "Login"),
            (
                "app::password::reset_password",
                "/api/reset",
                "Reset password",
            ),
            ("{{closure}}", "/api/ping", "GET /api/ping"),
            ("showBook", "/api/books/{id}", "Show book"),
            ("listAuthors", "/api/authors", "List authors"),
        ] {
            assert_eq!(super::title(&endpoint(handler, uri)), title, "{handler}");
        }

        let mut summarised = endpoint("app::books::show", "/api/books/{book}");
        summarised.summary = Some("Get one book".to_owned());
        assert_eq!(super::title(&summarised), "Get one book");
    }

    #[test]
    fn untested_endpoints_say_no_example_yet() {
        let examples = Examples {
            endpoints: vec![Endpoint {
                method: "GET".to_owned(),
                uri: "/api/authors".to_owned(),
                handler: "listAuthors".to_owned(),
                summary: None,
                description: Some("Every author, newest first.\n\nPaged by 20.".to_owned()),
                examples: vec![],
            }],
        };
        let page = render(&examples, &PageOptions::default());
        assert!(page.contains("No example yet."));
        assert!(page.contains("<li class=\"untested\">"));
        assert!(page.contains("<p class=\"description\">Paged by 20.</p>"));
        assert!(page.contains("List authors"));
        assert!(!page.contains("No examples yet. Run your tests"));
    }

    #[test]
    fn empty_page_says_how_to_record() {
        let page = render(&Examples { endpoints: vec![] }, &PageOptions::default());
        assert!(page.contains("TESTIMONY_RECORD=1 cargo test"));
        assert!(page.starts_with("<!DOCTYPE html>"));
    }
}
