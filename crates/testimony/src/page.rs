//! The docs page: one self-contained HTML file, with no external files.
//!
//! Each endpoint is shown as the exchange that was recorded: the request, then the response.
//! An endpoint that answered with several status codes has one exchange for each, and every
//! exchange has code samples that send its request again.
//!
//! The page is built to stay usable with hundreds of endpoints: the menu can be searched and
//! its groups folded, and the browser only lays out the endpoints on screen.

use std::collections::HashMap;
use std::fmt::Write as _;

use serde_json::Value;

use crate::examples::{Endpoint, Examples};
use crate::openapi;
use crate::recording::{BodyFormat, RecordedRequest, Recording};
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

/// Up to this many endpoints, the menu starts with every group open. With more, it starts with
/// them folded, so the group names fit on a screen.
const OPEN_MENU_UP_TO: usize = 40;

/// A group of more endpoints than this, named by its path, is split by the path's next word, so
/// `/api/admin/users` and `/api/admin/orders` make the groups `Admin users` and `Admin orders`.
const SPLIT_GROUPS_OVER: usize = 15;

/// The docs page for these examples.
#[must_use]
pub fn render(examples: &Examples, options: &PageOptions) -> String {
    let groups = groups(examples);
    let count = examples.endpoints.len();
    let open = if count <= OPEN_MENU_UP_TO {
        " open"
    } else {
        ""
    };
    let mut nav = String::new();
    let mut content = String::new();
    // Every exchange is numbered, to give its code samples short ids.
    let mut exchanges = 0;

    for (name, endpoints) in &groups {
        let group_id = slug(name);
        let _ = write!(
            nav,
            "<li><details class=\"nav-group\"{open}><summary>{}<span class=\"count\">{}<span class=\"visually-hidden\"> endpoints</span></span></summary><ul>",
            text(name),
            endpoints.len()
        );
        let _ = write!(
            content,
            "<section class=\"group\" id=\"{group_id}\" aria-labelledby=\"{group_id}-title\"><h2 id=\"{group_id}-title\">{}</h2>",
            text(name)
        );
        for endpoint in endpoints {
            let id = endpoint_id(endpoint);
            let untested = if endpoint.examples.is_empty() {
                " class=\"untested\""
            } else {
                ""
            };
            let title = title(endpoint);
            let search =
                format!("{} {} {title} {name}", endpoint.method, endpoint.uri).to_lowercase();
            let _ = write!(
                nav,
                "<li{untested} data-search=\"{}\"><a href=\"#{id}\" title=\"{}\"><span class=\"method {}\">{}</span> {}</a></li>",
                escape(&search),
                escape(&format!("{} {}", endpoint.method, endpoint.uri)),
                method_class(&endpoint.method),
                text(&endpoint.method),
                text(&title)
            );
            content.push_str(&endpoint_section(endpoint, &id, options, &mut exchanges));
        }
        nav.push_str("</ul></details></li>");
        content.push_str("</section>");
    }

    let untested = examples
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.examples.is_empty())
        .count();
    // Short, under the title: how many endpoints, and how many no test called.
    let endpoints = match count {
        1 => "1 endpoint".to_owned(),
        _ => format!("{count} endpoints"),
    };
    let summary = match untested {
        0 => endpoints,
        1 => format!("{endpoints} · 1 without an example"),
        _ => format!("{endpoints} · {untested} without examples"),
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
<meta name="color-scheme" content="light dark">
<title>{title}</title>
<script>try{{var t=localStorage.getItem("testimony-theme");if(t==="light"||t==="dark")document.documentElement.dataset.theme=t}}catch(e){{}}</script>
<style>{STYLE}</style>
</head>
<body>
<a class="skip" href="#content">Skip to the endpoints</a>
<div class="layout">
<aside class="sidebar">
<header class="masthead">
<div class="title-row"><h1>{title}</h1><button type="button" class="theme" aria-label="Dark mode" aria-pressed="false" hidden>{THEME_ICONS}</button></div>
<p>{summary}</p>
</header>
<details class="menu" open>
<summary>Endpoints<span class="menu-current"></span></summary>
<div class="menu-panel">
<div class="search" role="search" hidden>
<label class="visually-hidden" for="search">Search endpoints</label>
<input id="search" type="search" placeholder="Search endpoints" autocomplete="off" spellcheck="false" aria-describedby="search-status">
<kbd aria-hidden="true">/</kbd>
</div>
<p class="search-status" id="search-status" role="status" data-total="{count}"></p>
<nav aria-label="Endpoints"><ul>{nav}</ul></nav>
</div>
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
        title = text(&options.title),
    )
}

/// The endpoints in their groups, ordered by group name. An endpoint's group is the first tag
/// of its OpenAPI operation, or else the first word of its path after `api` and any version,
/// such as `Books` for `/api/v1/books/{book}`. Within a group, endpoints are ordered by path,
/// then by method in the order an API is usually read: GET, POST, PUT, PATCH, DELETE.
fn groups(examples: &Examples) -> Vec<(String, Vec<&Endpoint>)> {
    let by_path: Vec<(String, Option<String>)> = examples
        .endpoints
        .iter()
        .map(|endpoint| {
            let (first, next) = path_words(&endpoint.uri);
            (
                sentence(&first.unwrap_or("General").replace(['-', '_'], " ")),
                next.map(|next| next.replace(['-', '_'], " ").to_lowercase()),
            )
        })
        .collect();

    // A large group named by its path is split by the next word of its paths, where at least
    // two endpoints share that word. The rest stay in the group.
    let mut sizes: HashMap<&str, usize> = HashMap::new();
    let mut splits: HashMap<(&str, &str), usize> = HashMap::new();
    for (endpoint, (first, next)) in examples.endpoints.iter().zip(&by_path) {
        if endpoint.group.is_none() {
            *sizes.entry(first).or_default() += 1;
            if let Some(next) = next {
                *splits.entry((first, next)).or_default() += 1;
            }
        }
    }
    let name = |endpoint: &Endpoint, (first, next): &(String, Option<String>)| {
        if let Some(group) = &endpoint.group {
            return group.clone();
        }
        match next {
            Some(next)
                if sizes[first.as_str()] > SPLIT_GROUPS_OVER
                    && splits[&(first.as_str(), next.as_str())] > 1 =>
            {
                format!("{first} {next}")
            }
            _ => first.clone(),
        }
    };

    let mut endpoints: Vec<(String, &Endpoint)> = examples
        .endpoints
        .iter()
        .zip(&by_path)
        .map(|(endpoint, words)| (name(endpoint, words), endpoint))
        .collect();
    // Compared with parameters written as `{}`, so a route from an OpenAPI document that calls
    // `{author}` `{id}` sorts beside the recorded one.
    endpoints.sort_by_cached_key(|(group, endpoint)| {
        let (_, shape) = openapi::route_key(&endpoint.method, &endpoint.uri);
        (
            natural(group),
            group.clone(),
            shape.len(),
            shape,
            method_rank(&endpoint.method),
        )
    });

    let mut groups: Vec<(String, Vec<&Endpoint>)> = Vec::new();
    for (name, endpoint) in endpoints {
        match groups.last_mut() {
            Some((last, members)) if *last == name => members.push(endpoint),
            _ => groups.push((name, vec![endpoint])),
        }
    }
    groups
}

/// A name to sort by, in lowercase, with each number padded so `Step 2` comes before `Step 10`.
fn natural(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    let mut digits = String::new();
    let flush = |digits: &mut String, key: &mut String| {
        if !digits.is_empty() {
            let _ = write!(key, "{:0>20}", digits.trim_start_matches('0'));
            digits.clear();
        }
    };
    for character in name.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
        } else {
            flush(&mut digits, &mut key);
            key.extend(character.to_lowercase());
        }
    }
    flush(&mut digits, &mut key);
    key
}

/// The first word of a path after `api` and any version, and the word right after it when
/// that isn't a parameter: `admin` and `users` for `/api/v1/admin/users/{user}`.
fn path_words(uri: &str) -> (Option<&str>, Option<&str>) {
    let segments: Vec<&str> = uri
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let is_word = |segment: &&str| {
        !segment.starts_with('{')
            && *segment != "api"
            && !(segment.starts_with('v') && segment[1..].bytes().all(|b| b.is_ascii_digit()))
    };
    let Some(at) = segments.iter().position(is_word) else {
        return (None, None);
    };
    let next = segments
        .get(at + 1)
        .copied()
        .filter(|segment| !segment.starts_with('{'));
    (Some(segments[at]), next)
}

fn group_name(uri: &str) -> String {
    sentence(
        &path_words(uri)
            .0
            .unwrap_or("General")
            .replace(['-', '_'], " "),
    )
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

fn endpoint_section(
    endpoint: &Endpoint,
    id: &str,
    options: &PageOptions,
    exchanges: &mut usize,
) -> String {
    let mut html = format!(
        "<article class=\"endpoint\" id=\"{id}\" aria-labelledby=\"{id}-title\">\
         <header><h3 id=\"{id}-title\"><a href=\"#{id}\">{}</a></h3>\
         <p class=\"route\"><span class=\"method {}\">{}</span><code>{}</code></p></header>",
        text(&title(endpoint)),
        method_class(&endpoint.method),
        text(&endpoint.method),
        route_pattern(&endpoint.uri),
    );
    if let Some(description) = &endpoint.description {
        for paragraph in description
            .split("\n\n")
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let _ = write!(html, "<p class=\"description\">{}</p>", text(paragraph));
        }
    }
    if endpoint.examples.is_empty() {
        html.push_str(
            "<p class=\"no-example\">No example yet. No test called this endpoint while recording. \
             Add one, then run <code>TESTIMONY_RECORD=1 cargo test</code> again.</p>",
        );
    }

    let tabbed = endpoint.examples.len() > 1;
    if tabbed {
        html.push_str(
            "<div class=\"statuses\" role=\"tablist\" aria-label=\"Recorded responses\">",
        );
        for (index, example) in endpoint.examples.iter().enumerate() {
            let status = example.response.status;
            let _ = write!(
                html,
                "<button type=\"button\" role=\"tab\" class=\"status {}\" id=\"{id}-tab-{status}\" aria-controls=\"{id}-{status}\" aria-selected=\"{}\"{}>{}</button>",
                status_class(status),
                index == 0,
                if index == 0 { "" } else { " tabindex=\"-1\"" },
                text(&status_text(status)),
            );
        }
        html.push_str("</div>");
    }

    for (index, example) in endpoint.examples.iter().enumerate() {
        let status = example.response.status;
        let tab = tabbed.then(|| format!("{id}-tab-{status}"));
        *exchanges += 1;
        html.push_str(&exchange(
            example,
            &Ids {
                exchange: format!("{id}-{status}"),
                tab,
                samples: format!("s{exchanges}"),
            },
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
            let _ = write!(html, "<span class=\"param\">{}</span>", text(segment));
        } else {
            html.push_str(&text(segment));
        }
    }
    html
}

/// The ids an exchange's parts are known by.
struct Ids {
    /// The endpoint's id and the status, such as `get-api-books-book-404`, to link to.
    exchange: String,
    /// The id of the exchange's status tab, when the endpoint has more than one.
    tab: Option<String>,
    /// A short id its code samples' ids start with. They're never linked to, and short ids keep
    /// a page with thousands of samples smaller.
    samples: String,
}

fn exchange(example: &Recording, ids: &Ids, first: bool, options: &PageOptions) -> String {
    let request = &example.request;
    let response = &example.response;
    let id = &ids.exchange;
    let role = ids.tab.as_ref().map_or_else(String::new, |tab| {
        format!(" role=\"tabpanel\" aria-labelledby=\"{tab}\"")
    });
    let hidden = if ids.tab.is_some() && !first {
        " hidden"
    } else {
        ""
    };

    let mut target = text(&request.path);
    if let Some(query) = request.query.as_deref().filter(|query| !query.is_empty()) {
        let _ = write!(target, "<span class=\"query\">?{}</span>", text(query));
    }

    let mut html = format!(
        "<div class=\"exchange\" id=\"{id}\"{role}{hidden}>\
         <section class=\"turn request\" aria-label=\"Request\"><h4>Request</h4>\
         <p class=\"line\"><span class=\"verb\">{}</span> {target}</p>{}{}</section>\
         <section class=\"turn response\" aria-label=\"Response\"><h4>Response</h4>\
         <p class=\"line\"><span class=\"status {}\">{}</span></p>{}{}</section>",
        text(&example.method),
        headers(
            request
                .headers
                .iter()
                .filter(|(name, _)| shows_request_header(name))
        ),
        request_body(request),
        status_class(response.status),
        text(&status_text(response.status)),
        headers(response.headers.iter()),
        body(Some(&response.body)),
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
    let samples_id = &ids.samples;
    html.push_str(
        "<section class=\"samples\" aria-label=\"Code samples\"><div class=\"languages\" role=\"tablist\" aria-label=\"Language\">",
    );
    for (index, (key, label, _)) in samples.iter().enumerate() {
        let _ = write!(
            html,
            "<button type=\"button\" role=\"tab\" data-language=\"{key}\" id=\"{samples_id}-{key}-tab\" aria-controls=\"{samples_id}-{key}\" aria-selected=\"{}\"{}>{label}</button>",
            index == 0,
            if index == 0 { "" } else { " tabindex=\"-1\"" },
        );
    }
    html.push_str("<button type=\"button\" class=\"copy\">Copy</button></div>");
    for (index, (key, _, code)) in samples.iter().enumerate() {
        let hidden = if index == 0 { "" } else { " hidden" };
        let _ = write!(
            html,
            "<pre class=\"code\" id=\"{samples_id}-{key}\" role=\"tabpanel\" aria-labelledby=\"{samples_id}-{key}-tab\" data-language=\"{key}\" tabindex=\"0\"{hidden}><code>{}</code></pre>",
            text(code)
        );
    }
    html.push_str("</section></div>");
    html
}

fn shows_request_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    !matches!(
        name.as_str(),
        "host" | "user-agent" | "content-length" | "accept-encoding" | "connection" | "referer"
    ) && !name.starts_with("x-forwarded")
        && !name.starts_with("sec-")
}

fn header_case(name: &str) -> String {
    name.split('-').map(sentence).collect::<Vec<_>>().join("-")
}

fn headers<'a>(headers: impl Iterator<Item = &'a (String, String)>) -> String {
    let mut html = String::new();
    for (name, value) in headers {
        let _ = write!(
            html,
            "<div><dt>{}</dt><dd>{}</dd></div>",
            text(&header_case(name)),
            value_or_hidden(value)
        );
    }
    if html.is_empty() {
        html
    } else {
        format!("<dl class=\"headers\">{html}</dl>")
    }
}

/// A header's value, with each hidden part, as in `Basic [hidden]` or `?token=[hidden]`, shown
/// as hidden.
fn value_or_hidden(value: &str) -> String {
    text(value).replace(
        HIDDEN,
        &format!("<span class=\"hidden-value\">{HIDDEN}</span>"),
    )
}

/// The request's body, as it was sent: JSON, a form's fields, or an upload's fields and files.
fn request_body(request: &RecordedRequest) -> String {
    match request.body_format {
        BodyFormat::Json => body(request.body.as_ref()),
        BodyFormat::Form | BodyFormat::Multipart => fields(request),
        BodyFormat::Unrecorded => {
            let content_type = request
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                .map(|(_, value)| value.as_str());
            let is_json = content_type.is_some_and(|value| {
                let essence = value.split(';').next().unwrap_or_default().trim();
                essence.eq_ignore_ascii_case("application/json") || essence.ends_with("+json")
            });
            if is_json {
                "<p class=\"no-body\">A body that isn't valid JSON, so it isn't shown.</p>"
                    .to_owned()
            } else {
                format!(
                    "<p class=\"no-body\">A body of type <code>{}</code>, which isn't shown. \
                     Testimony shows JSON, form and file upload bodies.</p>",
                    text(content_type.unwrap_or("unknown"))
                )
            }
        }
    }
}

/// A form's or an upload's fields, one line for each value sent.
fn fields(request: &RecordedRequest) -> String {
    let Some(Value::Object(fields)) = &request.body else {
        return "<p class=\"no-body\">No fields</p>".to_owned();
    };
    let label = match request.body_format {
        BodyFormat::Multipart => "Multipart form",
        _ => "Form",
    };
    let mut html =
        format!("<div class=\"form\"><p class=\"form-label\">{label}</p><dl class=\"fields\">");
    for (name, value) in fields {
        let values = match value {
            Value::Array(values) => values.iter().collect(),
            value => vec![value],
        };
        for value in values {
            let shown = match value {
                Value::Object(file) => {
                    let detail =
                        |key: &str| file.get(key).and_then(Value::as_str).unwrap_or_default();
                    let size = file.get("size").and_then(Value::as_u64).unwrap_or_default();
                    format!(
                        "<span class=\"file\">{}</span> <span class=\"file-detail\">file, {}, {}</span>",
                        text(detail("filename")),
                        text(detail("content_type")),
                        file_size(size)
                    )
                }
                Value::String(value) => value_or_hidden(value),
                other => text(&other.to_string()),
            };
            let _ = write!(html, "<div><dt>{}</dt><dd>{shown}</dd></div>", text(name));
        }
    }
    if fields.is_empty() {
        html.push_str("<div><dd class=\"no-body\">No fields</dd></div>");
    }
    html.push_str("</dl></div>");
    html
}

/// A file's size, as people read it: `512 bytes`, `2.4 KB`, `1.2 MB`.
fn file_size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let size = bytes as f64;
    match bytes {
        1 => "1 byte".to_owned(),
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", size / 1_000.0),
        _ => format!("{:.1} MB", size / 1_000_000.0),
    }
}

fn body(body: Option<&Value>) -> String {
    match body {
        None | Some(Value::Null) => "<p class=\"no-body\">No body</p>".to_owned(),
        Some(value) => format!(
            "<pre class=\"json\" tabindex=\"0\"><code>{}</code></pre>",
            highlight(&serde_json::to_string_pretty(value).unwrap_or_default())
        ),
    }
}

/// Pretty JSON with its strings, numbers and literals marked for colour. Keys are left in the
/// text's own colour: they're most of a body, and marking them would make the page much larger.
fn highlight(json: &str) -> String {
    let mut html = String::with_capacity(json.len() * 2);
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
                let string = &json[start..end];
                if json[end..].trim_start().starts_with(':') {
                    html.push_str(&text(string));
                } else {
                    let class = if string == format!("\"{HIDDEN}\"") {
                        "h"
                    } else {
                        "s"
                    };
                    let _ = write!(html, "<span class={class}>{}</span>", text(string));
                }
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
                let _ = write!(html, "<span class=n>{}</span>", &json[start..end]);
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
                    html.push_str(&text(&character.to_string()));
                } else {
                    let _ = write!(html, "<span class=l>{word}</span>");
                }
            }
            other => html.push(other),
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

/// Text for an attribute's value, or for content: every character HTML gives a meaning is
/// escaped.
fn escape(content: &str) -> String {
    let mut escaped = String::with_capacity(content.len());
    for character in content.chars() {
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

/// Text for an element's content, where only `&`, `<` and `>` need escaping. Quotes stay as
/// they are, which keeps JSON and code samples, full of quotes, much smaller.
fn text(content: &str) -> String {
    let mut escaped = String::with_capacity(content.len());
    for character in content.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The theme button's icons: a moon to turn dark mode on, a sun to turn it off.
const THEME_ICONS: &str = r#"<svg class="moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg><svg class="sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>"#;

const STYLE: &str = r#"
/* Each colour is light, then dark. The page follows the reader's system unless they choose. */
:root {
  color-scheme: light dark;
  --paper: light-dark(#f6f7f9, #0f141b);
  --panel: light-dark(#ffffff, #161c25);
  --ink: light-dark(#1b2330, #e3e8ef);
  --muted: light-dark(#5b6575, #9aa5b5);
  --line: light-dark(#d8dde5, #2a3340);
  --dashed: light-dark(#b4bcc8, #3d4756);
  --accent: light-dark(#0d6c68, #4fc1b7);
  --accent-soft: light-dark(#e3f1f0, #143331);
  --code: light-dark(#f0f3f7, #1c2430);
  --samples: light-dark(#fbfcfd, #131921);
  --shadow: light-dark(rgb(27 35 48 / 0.14), rgb(0 0 0 / 0.5));
  --get: light-dark(#0d6c68, #4fc1b7);
  --post: light-dark(#4136a3, #a9a1ff);
  --put: light-dark(#8a5200, #e3a857);
  --delete: light-dark(#b0261e, #ff8d84);
  --ok: light-dark(#1d6b34, #62d08a);
  --client-error: light-dark(#8a5200, #e3a857);
  --server-error: light-dark(#b0261e, #ff8d84);
  --json-string: light-dark(#1d6b34, #86dba0);
  --json-number: light-dark(#8a3d00, #f2a86f);
  --json-literal: light-dark(#6a2f8f, #d6aaf6);
  --serif: Charter, "Bitstream Charter", "Sitka Text", Cambria, Georgia, serif;
  --sans: system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
  --mono: ui-monospace, "Cascadia Code", "SF Mono", Menlo, Consolas, "Liberation Mono", monospace;
}
:root[data-theme="light"] { color-scheme: light; }
:root[data-theme="dark"] { color-scheme: dark; }
* { box-sizing: border-box; }
html { scroll-padding-top: 1.5rem; }
body { margin: 0; background: var(--paper); color: var(--ink); font: 16px/1.55 var(--sans); }
a { color: var(--accent); }
:focus-visible { outline: 3px solid var(--accent); outline-offset: 2px; border-radius: 3px; }
code, pre { font-family: var(--mono); font-size: 0.875rem; }
[hidden] { display: none !important; }
.visually-hidden { position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px; overflow: hidden;
  clip: rect(0, 0, 0, 0); white-space: nowrap; border: 0; }
.skip { position: absolute; left: -999px; top: 0; padding: 0.5rem 1rem; background: var(--panel); }
.skip:focus { left: 1rem; top: 1rem; z-index: 10; }

.layout { display: grid; grid-template-columns: 17rem minmax(0, 1fr); min-height: 100vh; }
.sidebar { position: sticky; top: 0; align-self: start; height: 100vh; overflow-y: auto; overscroll-behavior: contain;
  border-right: 1px solid var(--line); background: var(--panel); padding: 2rem 1.25rem; }
.masthead h1 { font: 600 1.6rem/1.2 var(--serif); margin: 0 0 0.5rem; letter-spacing: -0.01em; }
.title-row { display: flex; align-items: flex-start; gap: 0.75rem; }
.title-row h1 { flex: 1; min-width: 0; overflow-wrap: anywhere; }
.theme { flex: none; display: grid; place-items: center; width: 2.25rem; height: 2.25rem; margin: -0.2rem -0.4rem 0 0; padding: 0;
  border: 1px solid transparent; border-radius: 6px; background: none; color: var(--muted); cursor: pointer; }
.theme:hover { color: var(--ink); border-color: var(--line); }
.theme svg { width: 1.15rem; height: 1.15rem; }
.theme .sun, .theme[aria-pressed="true"] .moon { display: none; }
.theme[aria-pressed="true"] .sun { display: block; }
.masthead p { margin: 0 0 1.25rem; color: var(--muted); font-size: 0.875rem; }
.menu > summary { display: none; }
.menu-current { display: none; }
.menu ul { list-style: none; margin: 0; padding: 0; }

.search { position: relative; margin: 0 0 0.4rem; }
.search input { width: 100%; font: 0.9rem/1.2 var(--sans); padding: 0.55rem 2rem 0.55rem 0.7rem; color: var(--ink);
  background: var(--paper); border: 1px solid var(--line); border-radius: 6px; }
.search input:focus { background: var(--panel); border-color: var(--accent); outline: none; box-shadow: 0 0 0 3px var(--accent-soft); }
.search input::-webkit-search-cancel-button { display: none; }
.search kbd { position: absolute; right: 0.55rem; top: 50%; transform: translateY(-50%); font: 0.75rem/1 var(--mono);
  color: var(--muted); padding: 0.15rem 0.35rem; border: 1px solid var(--line); border-radius: 4px; background: var(--panel); }
.search input:focus + kbd, .search input:not(:placeholder-shown) + kbd { display: none; }
.search-status { margin: 0 0 0.5rem; min-height: 1.2rem; color: var(--muted); font-size: 0.8rem; }
.search[hidden] + .search-status { display: none; }

.nav-group > summary { display: flex; align-items: baseline; gap: 0.5rem; padding: 0.35rem 0.5rem 0.35rem 0;
  font-weight: 600; font-size: 0.9rem; cursor: pointer; list-style: none; border-radius: 4px; }
.nav-group > summary::-webkit-details-marker { display: none; }
.nav-group > summary::before { content: ""; flex: none; width: 0.4rem; height: 0.4rem; margin: 0 0.15rem 0 0.1rem;
  border-right: 2px solid var(--muted); border-bottom: 2px solid var(--muted); transform: translateY(-0.1rem) rotate(-45deg); }
.nav-group[open] > summary::before { transform: translateY(-0.2rem) rotate(45deg); }
.nav-group > summary:hover { color: var(--accent); }
.nav-group.current:not([open]) > summary { color: var(--accent); }
.nav-group .count { margin-left: auto; font: 500 0.75rem/1 var(--sans); color: var(--muted); }
.nav-group ul { margin: 0.1rem 0 0.6rem; }
.menu nav a { display: flex; gap: 0.5rem; align-items: baseline; padding: 0.3rem 0.5rem;
  border-radius: 4px; color: var(--ink); text-decoration: none; font-size: 0.9rem; }
.menu nav a:hover { background: var(--paper); }
.menu nav a[aria-current] { background: var(--accent-soft); }
.menu .method { min-width: 3.4rem; }
.menu .untested a { color: var(--muted); }

main { padding: 3rem clamp(1.25rem, 5vw, 4rem) 4rem; max-width: 56rem; }
.group > h2 { font: 600 2rem/1.15 var(--serif); margin: 0 0 1.5rem; letter-spacing: -0.015em; }
.group + .group { margin-top: 4.5rem; }
/* The browser lays out only the endpoints near the screen, which keeps a long page quick. */
.endpoint { margin: 0 0 3.5rem; content-visibility: auto; contain-intrinsic-size: auto 40rem; }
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
.headers, .fields { margin: 0 0 0.75rem; font: 0.82rem/1.5 var(--mono); }
.headers div, .fields div { display: flex; flex-wrap: wrap; gap: 0 0.5rem; }
.headers dt, .fields dt { color: var(--muted); }
.headers dt::after { content: ":"; }
.headers dd, .fields dd { margin: 0; overflow-wrap: anywhere; white-space: pre-wrap; }
.form { padding: 0.75rem 1rem; background: var(--code); border-radius: 6px; }
.form-label { margin: 0 0 0.4rem; font: 600 0.75rem/1 var(--sans); color: var(--muted); }
.fields { margin: 0; font-size: 0.875rem; }
.fields dt::after { content: " ="; }
.fields .file { font-weight: 600; }
.fields .file-detail { color: var(--muted); font-family: var(--sans); font-size: 0.8rem; }
.no-body { margin: 0; color: var(--muted); font-size: 0.875rem; font-style: italic; }
.no-body code { font-style: normal; }
pre { margin: 0; padding: 0.9rem 1rem; background: var(--code); border-radius: 6px; overflow-x: auto;
  line-height: 1.5; tab-size: 2; }
.json .s { color: var(--json-string); }
.json .n { color: var(--json-number); }
.json .l { color: var(--json-literal); }
.json .h, .hidden-value { color: var(--muted); font-style: italic; }

.samples { border-top: 1px solid var(--line); background: var(--samples); padding: 0.9rem 1.25rem 1.1rem; }
.languages { display: flex; gap: 0.25rem; align-items: center; margin: 0 0 0.6rem; }
.languages button { font: 500 0.85rem/1 var(--sans); padding: 0.45rem 0.7rem; border: 0; border-radius: 4px;
  background: none; color: var(--muted); cursor: pointer; }
.languages button[aria-selected="true"] { color: var(--ink); background: var(--code); font-weight: 600; }
.languages .copy { margin-left: auto; border: 1px solid var(--line); background: var(--panel); color: var(--ink); }
.code { white-space: pre; }

footer { margin-top: 4rem; padding-top: 1.25rem; border-top: 1px solid var(--line); color: var(--muted); font-size: 0.85rem; }
.empty { font-size: 1.1rem; }
.description { margin: -0.25rem 0 1.25rem; max-width: 65ch; }
.no-example { margin: 0; padding: 1rem 1.25rem; border: 1px dashed var(--dashed); border-radius: 8px;
  background: var(--panel); color: var(--muted); }
.no-example code { white-space: nowrap; }

@media (max-width: 900px) {
  .layout { display: block; }
  .sidebar { position: static; height: auto; border-right: 0; border-bottom: 1px solid var(--line); padding: 1.25rem; }
  .masthead p { margin-bottom: 0.75rem; }
  .menu > summary { display: list-item; cursor: pointer; font-weight: 600; padding: 0.4rem 0; }
  .menu[open] > summary { margin-bottom: 0.5rem; }
  .search kbd { display: none; }

  /* With the script, the menu is a bar that stays at the top of the screen, and opens over the
     page instead of pushing it down. */
  .js { scroll-padding-top: 4rem; }
  .js .sidebar { position: sticky; top: calc(-1 * var(--masthead, 100vh)); z-index: 5; overflow: visible; padding: 0; }
  .js .masthead { padding: 1.25rem 1.25rem 0.25rem; }
  .js .masthead p { margin: 0; }
  .js .menu { position: relative; }
  .js .menu > summary { display: flex; align-items: center; gap: 0.6rem; min-height: 3rem; margin: 0; padding: 0 1.25rem;
    list-style: none; }
  .js .menu > summary::-webkit-details-marker { display: none; }
  .js .menu > summary::before { content: ""; flex: none; width: 0.45rem; height: 0.45rem; border-right: 2px solid currentColor;
    border-bottom: 2px solid currentColor; transform: translateY(-0.1rem) rotate(45deg); }
  .js .menu[open] > summary::before { transform: translateY(0.15rem) rotate(-135deg); }
  .js .menu-current { display: block; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    font-weight: 400; color: var(--muted); }
  .js .menu-current:not(:empty)::before { content: "· "; }
  .js .menu-panel { position: absolute; left: 0; right: 0; top: 100%; max-height: calc(100vh - 3rem); max-height: calc(100dvh - 3rem);
    overflow-y: auto; overscroll-behavior: contain; padding: 0.25rem 1.25rem 1rem; background: var(--panel);
    border-top: 1px solid var(--line); border-bottom: 1px solid var(--line); box-shadow: 0 16px 32px var(--shadow); }
  main { padding-top: 2rem; }
  .group > h2 { font-size: 1.65rem; }
  .turn { padding: 1rem 1rem 1rem 2.3rem; }
  .turn::before { left: 1rem; }
  .request::after { left: calc(1rem + 0.275rem - 1px); }
  .samples { padding: 0.8rem 1rem 1rem; }
}
/* Fingers need bigger targets than a mouse. */
@media (pointer: coarse) {
  .languages button { min-height: 2.75rem; padding: 0 0.85rem; }
  .statuses button { min-height: 2.75rem; }
  .menu nav a { padding-top: 0.6rem; padding-bottom: 0.6rem; }
  .nav-group > summary { min-height: 2.75rem; align-items: center; }
}
@media print {
  .sidebar, .languages, .statuses { display: none; }
  .layout { display: block; }
  .endpoint { content-visibility: visible; }
  .exchange[hidden], .code[hidden] { display: block !important; }
}
"#;

const SCRIPT: &str = r#"
(() => {
  const root = document.documentElement;
  root.classList.add("js");

  // Light or dark: the system's, until the reader chooses with the button.
  const theme = document.querySelector(".theme");
  const systemDark = window.matchMedia("(prefers-color-scheme: dark)");
  const isDark = () => (root.dataset.theme || (systemDark.matches ? "dark" : "light")) === "dark";
  const showTheme = () => theme.setAttribute("aria-pressed", isDark());
  theme.hidden = false;
  showTheme();
  systemDark.addEventListener("change", showTheme);
  theme.addEventListener("click", () => {
    root.dataset.theme = isDark() ? "light" : "dark";
    showTheme();
    try { localStorage.setItem("testimony-theme", root.dataset.theme); } catch (_) {}
  });
  const narrow = window.matchMedia("(max-width: 900px)");
  const menu = document.querySelector(".menu");
  const sidebar = document.querySelector(".sidebar");
  if (menu && narrow.matches) menu.open = false;

  // On a narrow screen, the masthead scrolls away and the menu bar stays.
  const masthead = document.querySelector(".masthead");
  const measure = () => {
    document.documentElement.style.setProperty("--masthead", `${masthead.offsetHeight}px`);
  };
  measure();
  window.addEventListener("resize", measure);
  const menuCurrent = document.querySelector(".menu-current");

  // Tabs: the exchange for each status, and the language of every sample on the page.
  const selectStatus = (chosen) => {
    chosen.closest(".statuses").querySelectorAll("[role=tab]").forEach((tab) => {
      const selected = tab === chosen;
      tab.setAttribute("aria-selected", selected);
      tab.tabIndex = selected ? 0 : -1;
      document.getElementById(tab.getAttribute("aria-controls")).hidden = !selected;
    });
  };
  const showLanguage = (language) => {
    document.querySelectorAll(".languages [data-language]").forEach((tab) => {
      const selected = tab.dataset.language === language;
      tab.setAttribute("aria-selected", selected);
      tab.tabIndex = selected ? 0 : -1;
    });
    document.querySelectorAll(".code[data-language]").forEach((code) => {
      code.hidden = code.dataset.language !== language;
    });
    try { localStorage.setItem("testimony-language", language); } catch (_) {}
  };
  const select = (tab) => {
    if (tab.closest(".statuses")) selectStatus(tab);
    else if (tab.dataset.language) showLanguage(tab.dataset.language);
  };
  try {
    const saved = localStorage.getItem("testimony-language");
    if (saved && saved !== "curl") showLanguage(saved);
  } catch (_) {}

  const copy = async (button) => {
    const code = button.closest(".samples").querySelector(".code:not([hidden])");
    try {
      await navigator.clipboard.writeText(code.innerText);
      button.textContent = "Copied";
    } catch (_) {
      button.textContent = "Select the code to copy it";
    }
    setTimeout(() => { button.textContent = "Copy"; }, 2000);
  };

  document.addEventListener("click", (event) => {
    const target = event.target;
    const tab = target.closest("[role=tab]");
    if (tab) select(tab);
    const button = target.closest(".copy");
    if (button) copy(button);
    // A link chosen, or a tap outside the open menu, closes it.
    if (narrow.matches && menu.open && (target.closest(".menu nav a") || !target.closest(".menu"))) {
      menu.open = false;
    }
  });
  document.addEventListener("keydown", (event) => {
    const tab = event.target.closest && event.target.closest("[role=tab]");
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    if (!tab || !step) return;
    const tabs = [...tab.parentElement.querySelectorAll("[role=tab]")];
    const next = tabs[(tabs.indexOf(tab) + step + tabs.length) % tabs.length];
    select(next);
    next.focus();
    event.preventDefault();
  });

  // The menu: the endpoint being read is marked, and its group opens when it's linked to.
  const links = new Map();
  document.querySelectorAll(".menu li[data-search] > a").forEach((link) => {
    links.set(link.getAttribute("href").slice(1), link);
  });
  let current = null;
  const mark = (id) => {
    const link = links.get(id);
    if (!link || link === current) return;
    if (current) {
      current.removeAttribute("aria-current");
      current.closest(".nav-group").classList.remove("current");
    }
    current = link;
    link.setAttribute("aria-current", "location");
    menuCurrent.textContent = link.lastChild.textContent.trim();
    const group = link.closest(".nav-group");
    group.classList.add("current");
    if (!group.open || narrow.matches) return;
    const box = sidebar.getBoundingClientRect();
    const at = link.getBoundingClientRect();
    if (at.top < box.top + 48 || at.bottom > box.bottom - 48) {
      sidebar.scrollTop += at.top - box.top - box.height / 3;
    }
  };
  // The endpoint marked is the one under a point near the top of the screen. After a jump to a
  // link, the link stays marked until the page moves on: the last endpoints on a page can't
  // scroll to the top, and the one above would be marked instead.
  let pinnedAt = null;
  let frame = 0;
  const follow = () => {
    frame = 0;
    if (pinnedAt !== null) {
      if (Math.abs(window.scrollY - pinnedAt) < 40) return;
      pinnedAt = null;
    }
    const main = document.getElementById("content").getBoundingClientRect();
    const under = document.elementFromPoint(main.left + main.width / 2, window.innerHeight * 0.2);
    const endpoint = under && under.closest(".endpoint");
    if (endpoint) mark(endpoint.id);
  };
  window.addEventListener("scroll", () => {
    if (!frame) frame = requestAnimationFrame(follow);
  }, { passive: true });
  const reveal = () => {
    let id;
    try { id = decodeURIComponent(location.hash.slice(1)); } catch (_) { return; }
    const target = id && document.getElementById(id);
    if (!target) return;
    // A link to one status's exchange shows that exchange.
    if (target.matches(".exchange[role=tabpanel]")) {
      selectStatus(document.getElementById(target.getAttribute("aria-labelledby")));
    }
    const endpoint = target.closest(".endpoint");
    const link = endpoint && links.get(endpoint.id);
    if (link) {
      link.closest(".nav-group").open = true;
      mark(endpoint.id);
      pinnedAt = window.scrollY;
    }
  };
  window.addEventListener("hashchange", reveal);
  reveal();
  if (!current) follow();

  // Searching the menu, by method, path, name or group. Every word typed must match.
  const search = document.getElementById("search");
  if (!search) return;
  search.parentElement.hidden = false;
  const status = document.getElementById("search-status");
  const total = Number(status.dataset.total);
  const groups = [...document.querySelectorAll(".menu .nav-group")].map((group) => ({
    group,
    item: group.closest("li"),
    entries: [...group.querySelectorAll("li[data-search]")],
    count: group.querySelector(".count").firstChild,
  }));
  let wasOpen = null;
  let first = null;
  const filter = () => {
    const words = search.value.toLowerCase().split(/\s+/).filter(Boolean);
    if (words.length && !wasOpen) wasOpen = groups.map(({ group }) => group.open);
    let shown = 0;
    first = null;
    groups.forEach(({ group, item, entries, count }) => {
      let any = false;
      let matches = 0;
      entries.forEach((entry) => {
        const match = words.every((word) => entry.dataset.search.includes(word));
        entry.hidden = !match;
        if (match) {
          any = true;
          matches += 1;
          shown += 1;
          first = first || entry;
        }
      });
      item.hidden = !any;
      count.nodeValue = String(words.length ? matches : entries.length);
      if (words.length) group.open = any;
    });
    if (!words.length && wasOpen) {
      groups.forEach(({ group }, index) => { group.open = wasOpen[index]; });
      wasOpen = null;
    }
    status.textContent = !words.length ? ""
      : shown === 0 ? "No endpoints match"
      : shown === 1 ? `1 of ${total} endpoints`
      : `${shown} of ${total} endpoints`;
  };
  search.addEventListener("input", filter);
  search.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && first) {
      event.preventDefault();
      const link = first.querySelector("a");
      location.hash = link.getAttribute("href");
      if (narrow.matches) menu.open = false;
    } else if (event.key === "Escape" && search.value) {
      event.preventDefault();
      search.value = "";
      filter();
    } else if (event.key === "Escape" && narrow.matches) {
      menu.open = false;
      menu.querySelector("summary").focus();
    }
  });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "/" || event.ctrlKey || event.metaKey || event.altKey) return;
    const target = event.target;
    if (target.closest("input, textarea, select, [contenteditable]")) return;
    event.preventDefault();
    menu.open = true;
    search.focus();
  });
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
                "{\n  \"a\": \"<x>\",\n  \"n\": -1.5,\n  \"t\": true,\n  \"p\": \"[hidden]\",\n  \"<k>\": null\n}"
            ),
            "{\n  \"a\": <span class=s>\"&lt;x&gt;\"</span>,\n  \
             \"n\": <span class=n>-1.5</span>,\n  \
             \"t\": <span class=l>true</span>,\n  \
             \"p\": <span class=h>\"[hidden]\"</span>,\n  \
             \"&lt;k&gt;\": <span class=l>null</span>\n}"
        );
    }

    #[test]
    fn text_keeps_quotes_and_attributes_dont() {
        assert_eq!(
            text("<a href=\"x\">'&'</a>"),
            "&lt;a href=\"x\"&gt;'&amp;'&lt;/a&gt;"
        );
    }

    #[test]
    fn names() {
        assert_eq!(group_name("/api/v2/order-items/{item}"), "Order items");
        assert_eq!(group_name("/api/{tenant}/v1/books"), "Books");
        assert_eq!(group_name("/api"), "General");
        assert_eq!(
            path_words("/api/v1/admin/users/{user}"),
            (Some("admin"), Some("users"))
        );
        assert_eq!(
            path_words("/api/books/{book}/reviews"),
            (Some("books"), None)
        );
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
            group: None,
            examples: vec![],
            other_fields: Default::default(),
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
                group: None,
                examples: vec![],
                other_fields: Default::default(),
            }],
        };
        let page = render(&examples, &PageOptions::default());
        assert!(page.contains("No example yet."));
        assert!(page.contains(
            "<li class=\"untested\" data-search=\"get /api/authors list authors authors\">"
        ));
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

    fn endpoint(method: &str, uri: &str, group: Option<&str>) -> Endpoint {
        Endpoint {
            method: method.to_owned(),
            uri: uri.to_owned(),
            handler: String::new(),
            summary: None,
            description: None,
            group: group.map(str::to_owned),
            examples: vec![],
            other_fields: Default::default(),
        }
    }

    fn group_names(endpoints: Vec<Endpoint>) -> Vec<(String, usize)> {
        groups(&Examples { endpoints })
            .into_iter()
            .map(|(name, members)| (name, members.len()))
            .collect()
    }

    #[test]
    fn groups_take_the_openapi_tag_before_the_path() {
        assert_eq!(
            group_names(vec![
                endpoint("GET", "/api/books", None),
                endpoint("GET", "/api/books/{book}", Some("Library")),
                endpoint("GET", "/api/authors", Some("Library")),
            ]),
            [("Books".to_owned(), 1), ("Library".to_owned(), 2)]
        );
    }

    #[test]
    fn a_large_group_is_split_by_the_next_word_of_its_paths() {
        let mut endpoints = Vec::new();
        for resource in ["users", "orders", "invoices", "refunds"] {
            for method in ["GET", "POST"] {
                endpoints.push(endpoint(method, &format!("/api/admin/{resource}"), None));
                endpoints.push(endpoint(
                    method,
                    &format!("/api/admin/{resource}/{{id}}"),
                    None,
                ));
            }
        }
        endpoints.push(endpoint("GET", "/api/admin/stats", None));
        endpoints.push(endpoint("GET", "/api/admin/{tenant}", None));
        endpoints.push(endpoint("GET", "/api/books/{book}/reviews", None));
        assert_eq!(
            group_names(endpoints.clone()),
            [
                ("Admin".to_owned(), 2),
                ("Admin invoices".to_owned(), 4),
                ("Admin orders".to_owned(), 4),
                ("Admin refunds".to_owned(), 4),
                ("Admin users".to_owned(), 4),
                ("Books".to_owned(), 1),
            ]
        );

        // A group of no more than 15 isn't split.
        endpoints.truncate(SPLIT_GROUPS_OVER);
        assert_eq!(
            group_names(endpoints),
            [("Admin".to_owned(), SPLIT_GROUPS_OVER)]
        );
    }

    #[test]
    fn the_menu_folds_its_groups_when_there_are_many_endpoints() {
        let page = |count: usize| {
            let endpoints = (0..count)
                .map(|index| endpoint("GET", &format!("/api/things-{}/{index}", index % 3), None))
                .collect();
            render(&Examples { endpoints }, &PageOptions::default())
        };
        assert_eq!(
            page(OPEN_MENU_UP_TO)
                .matches("<details class=\"nav-group\" open>")
                .count(),
            3
        );
        let folded = page(OPEN_MENU_UP_TO + 1);
        assert!(!folded.contains("<details class=\"nav-group\" open>"));
        assert_eq!(folded.matches("<details class=\"nav-group\">").count(), 3);
        // The search box is shown by the script, so a page without it has none.
        assert!(folded.contains("<div class=\"search\" role=\"search\" hidden>"));
        assert!(folded.contains("data-total=\"41\""));
    }

    #[test]
    fn groups_sort_numbers_by_value() {
        assert_eq!(
            group_names(vec![
                endpoint("GET", "/api/step-10", None),
                endpoint("GET", "/api/step-2", None),
                endpoint("GET", "/api/Step-1", None),
                endpoint("GET", "/api/alpha", None),
            ]),
            [
                ("Alpha".to_owned(), 1),
                ("Step 1".to_owned(), 1),
                ("Step 2".to_owned(), 1),
                ("Step 10".to_owned(), 1),
            ]
        );
    }

    #[test]
    fn file_sizes() {
        assert_eq!(file_size(0), "0 bytes");
        assert_eq!(file_size(1), "1 byte");
        assert_eq!(file_size(999), "999 bytes");
        assert_eq!(file_size(2_400), "2.4 KB");
        assert_eq!(file_size(1_250_000), "1.2 MB");
    }
}
