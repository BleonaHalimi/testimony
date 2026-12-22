//! Code samples that send a recorded request again: curl, JavaScript and PHP.
//!
//! A value that was hidden when it was recorded becomes a placeholder the reader fills in, such as
//! `YOUR_TOKEN` or `YOUR_PASSWORD`.

use serde_json::Value;

use crate::recording::Recording;
use crate::redact::HIDDEN;

/// A request, ready to be written as code.
struct Call {
    method: String,
    url: String,
    /// The headers worth showing a reader, without `Authorization`.
    headers: Vec<(String, String)>,
    /// The bearer token, when the request sent one.
    token: Option<String>,
    body: Option<Value>,
}

impl Call {
    fn of(recording: &Recording, base_url: &str) -> Self {
        let mut url = format!(
            "{}{}",
            base_url.trim_end_matches('/'),
            recording.request.path
        );
        if let Some(query) = recording
            .request
            .query
            .as_deref()
            .filter(|query| !query.is_empty())
        {
            url.push('?');
            url.push_str(&placeholders_in_query(query));
        }

        let mut headers = Vec::new();
        let mut token = None;
        for (name, value) in &recording.request.headers {
            let lowercase = name.to_ascii_lowercase();
            if lowercase == "authorization" {
                token = Some(if value == HIDDEN {
                    "YOUR_TOKEN".to_owned()
                } else {
                    value.trim_start_matches("Bearer ").to_owned()
                });
            } else if shows_header(&lowercase) {
                let value = if value == HIDDEN {
                    placeholder(name)
                } else {
                    value.clone()
                };
                headers.push((header_case(name), value));
            }
        }
        if recording.request.body.is_some()
            && !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }

        let body = recording.request.body.clone().map(|mut body| {
            placeholders_in_json(&mut body, None);
            body
        });

        Self {
            method: recording.method.to_ascii_uppercase(),
            url,
            headers,
            token,
            body,
        }
    }
}

/// Whether a reader needs this request header to send the request. Headers a client sends for
/// itself, cookies and tracing headers are left out.
fn shows_header(name: &str) -> bool {
    match name {
        "accept" | "content-type" | "x-api-key" | "idempotency-key" => true,
        "cookie" | "host" | "user-agent" | "content-length" | "connection" | "accept-encoding" => {
            false
        }
        _ => {
            name.starts_with("x-")
                && !name.starts_with("x-forwarded")
                && !["x-request-id", "x-trace", "x-real-ip"].contains(&name)
        }
    }
}

/// `x-api-key` as `X-Api-Key`.
fn header_case(name: &str) -> String {
    name.split('-')
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_else(String::new, |first| {
                first
                    .to_uppercase()
                    .chain(characters.flat_map(char::to_lowercase))
                    .collect()
            })
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// `api_token` as `YOUR_API_TOKEN`.
fn placeholder(name: &str) -> String {
    let words: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let words = words.trim_matches('_').trim_start_matches("X_");
    format!("YOUR_{words}")
}

fn placeholders_in_query(query: &str) -> String {
    query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, HIDDEN)) => format!("{name}={}", placeholder(name)),
            _ => pair.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn placeholders_in_json(value: &mut Value, name: Option<&str>) {
    match value {
        Value::Object(fields) => {
            for (field_name, field) in fields.iter_mut() {
                placeholders_in_json(field, Some(field_name));
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| placeholders_in_json(item, name)),
        Value::String(text) if text == HIDDEN => {
            *text = placeholder(name.unwrap_or("value"));
        }
        _ => {}
    }
}

/// The request as a curl command.
#[must_use]
pub fn curl(recording: &Recording, base_url: &str) -> String {
    let call = Call::of(recording, base_url);
    let mut lines = vec![if call.method == "GET" {
        format!("curl {}", shell_quote(&call.url))
    } else {
        format!("curl -X {} {}", call.method, shell_quote(&call.url))
    }];
    if let Some(token) = &call.token {
        lines.push(format!(
            "-H {}",
            shell_quote(&format!("Authorization: Bearer {token}"))
        ));
    }
    for (name, value) in &call.headers {
        lines.push(format!("-H {}", shell_quote(&format!("{name}: {value}"))));
    }
    if let Some(body) = &call.body {
        lines.push(format!("-d {}", indent(&shell_quote(&pretty(body)), "  ")));
    }
    lines.join(" \\\n  ")
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The request with JavaScript's `fetch`.
#[must_use]
pub fn javascript(recording: &Recording, base_url: &str) -> String {
    let call = Call::of(recording, base_url);
    let mut options = Vec::new();
    if call.method != "GET" {
        options.push(format!("  method: {},", js_string(&call.method)));
    }
    let mut headers: Vec<String> = call
        .headers
        .iter()
        .map(|(name, value)| format!("    {}: {},", js_string(name), js_string(value)))
        .collect();
    if let Some(token) = &call.token {
        headers.insert(
            0,
            format!(
                "    Authorization: {},",
                js_string(&format!("Bearer {token}"))
            ),
        );
    }
    if !headers.is_empty() {
        options.push(format!("  headers: {{\n{}\n  }},", headers.join("\n")));
    }
    if let Some(body) = &call.body {
        options.push(format!(
            "  body: JSON.stringify({}),",
            indent(&pretty(body), "  ")
        ));
    }

    let request = if options.is_empty() {
        format!("fetch({})", js_string(&call.url))
    } else {
        format!(
            "fetch({}, {{\n{}\n}})",
            js_string(&call.url),
            options.join("\n")
        )
    };
    let read = if expects_json(recording) {
        "\nconst data = await response.json();"
    } else {
        ""
    };
    format!("const response = await {request};{read}")
}

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// The request with Laravel's HTTP client, in PHP.
#[must_use]
pub fn php(recording: &Recording, base_url: &str) -> String {
    let call = Call::of(recording, base_url);
    let mut chain = vec!["Http::".to_owned()];
    let mut first = true;
    let mut call_on = |code: String| {
        if first {
            chain[0].push_str(&code);
            first = false;
        } else {
            chain.push(format!("    ->{code}"));
        }
    };

    if let Some(token) = &call.token {
        call_on(format!("withToken({})", php_string(token)));
    }
    let mut headers = Vec::new();
    let mut accepts_json = false;
    for (name, value) in &call.headers {
        match name.as_str() {
            "Accept" if value == "application/json" => accepts_json = true,
            // The client sends an array body as JSON, with this header, by itself.
            "Content-Type" if value == "application/json" => {}
            _ => headers.push(format!(
                "        {} => {},",
                php_string(name),
                php_string(value)
            )),
        }
    }
    if accepts_json {
        call_on("acceptJson()".to_owned());
    }
    if !headers.is_empty() {
        call_on(format!("withHeaders([\n{}\n    ])", headers.join("\n")));
    }

    let verb = match call.method.as_str() {
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" => call.method.to_ascii_lowercase(),
        _ => "send".to_owned(),
    };
    let mut arguments = Vec::new();
    if verb == "send" {
        arguments.push(php_string(&call.method));
    }
    arguments.push(php_string(&call.url));
    if let Some(body) = &call.body {
        arguments.push(indent(&php_value(body, 1), "    "));
    }
    call_on(format!("{verb}({})", arguments.join(", ")));

    let read = if expects_json(recording) {
        "\n\n$data = $response->json();"
    } else {
        ""
    };
    format!(
        "use Illuminate\\Support\\Facades\\Http;\n\n$response = {};{read}",
        chain.join("\n")
    )
}

fn php_string(text: &str) -> String {
    format!("'{}'", text.replace('\\', r"\\").replace('\'', r"\'"))
}

/// A JSON value as a PHP array literal, indented by `depth` levels of four spaces.
fn php_value(value: &Value, depth: usize) -> String {
    let inner = "    ".repeat(depth);
    let outer = "    ".repeat(depth - 1);
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => php_string(text),
        Value::Array(items) if items.is_empty() => "[]".to_owned(),
        Value::Array(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| format!("{inner}{},", php_value(item, depth + 1)))
                .collect();
            format!("[\n{}\n{outer}]", items.join("\n"))
        }
        Value::Object(fields) if fields.is_empty() => "[]".to_owned(),
        Value::Object(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, field)| {
                    format!(
                        "{inner}{} => {},",
                        php_string(name),
                        php_value(field, depth + 1)
                    )
                })
                .collect();
            format!("[\n{}\n{outer}]", fields.join("\n"))
        }
    }
}

fn expects_json(recording: &Recording) -> bool {
    !recording.response.body.is_null()
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// Indent every line after the first.
fn indent(text: &str, by: &str) -> String {
    text.replace('\n', &format!("\n{by}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::recording::{RecordedRequest, RecordedResponse};

    fn store() -> Recording {
        Recording {
            method: "POST".to_owned(),
            uri: "/api/books".to_owned(),
            handler: "app::books::store".to_owned(),
            request: RecordedRequest {
                path: "/api/books".to_owned(),
                query: Some("api_token=[hidden]&draft=1".to_owned()),
                headers: vec![
                    ("authorization".to_owned(), HIDDEN.to_owned()),
                    ("accept".to_owned(), "application/json".to_owned()),
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("cookie".to_owned(), HIDDEN.to_owned()),
                    ("user-agent".to_owned(), "laravel-test".to_owned()),
                ],
                body: Some(json!({ "title": "It's Emma", "password": HIDDEN, "tags": [1, 2] })),
            },
            response: RecordedResponse {
                status: 201,
                headers: vec![],
                body: json!({ "id": 1 }),
            },
        }
    }

    const URL: &str = "https://api.example.com/";

    #[test]
    fn curl_command() {
        let code = curl(&store(), URL);
        assert!(
            code.starts_with(
                "curl -X POST 'https://api.example.com/api/books?api_token=YOUR_API_TOKEN&draft=1' \\\n  -H 'Authorization: Bearer YOUR_TOKEN' \\\n  -H 'Accept: application/json' \\\n  -H 'Content-Type: application/json' \\\n  -d '{\n"
            ),
            "{code}"
        );
        // A quote in the body is escaped for the shell.
        assert!(code.contains(r#""title": "It'\''s Emma""#), "{code}");
        assert!(code.contains(r#""password": "YOUR_PASSWORD""#), "{code}");
        assert!(code.ends_with("}'"), "{code}");
        assert!(
            !code.contains("Cookie") && !code.contains("laravel-test"),
            "{code}"
        );
    }

    #[test]
    fn javascript_fetch() {
        let code = javascript(&store(), URL);
        assert!(code.starts_with(
            "const response = await fetch(\"https://api.example.com/api/books?api_token=YOUR_API_TOKEN&draft=1\", {\n  method: \"POST\",\n  headers: {\n    Authorization: \"Bearer YOUR_TOKEN\",\n    \"Accept\": \"application/json\",\n    \"Content-Type\": \"application/json\",\n  },\n  body: JSON.stringify({\n"
        ), "{code}");
        assert!(code.contains("\"password\": \"YOUR_PASSWORD\""), "{code}");
        assert!(
            code.ends_with("}),\n});\nconst data = await response.json();"),
            "{code}"
        );
        assert!(
            !code.contains("cookie") && !code.contains("laravel-test"),
            "{code}"
        );
    }

    #[test]
    fn php_laravel_client() {
        let code = php(&store(), URL);
        assert!(code.starts_with(
            "use Illuminate\\Support\\Facades\\Http;\n\n$response = Http::withToken('YOUR_TOKEN')\n    ->acceptJson()\n    ->post('https://api.example.com/api/books?api_token=YOUR_API_TOKEN&draft=1', [\n"
        ), "{code}");
        assert!(code.contains("        'title' => 'It\\'s Emma',"), "{code}");
        assert!(
            code.contains("        'tags' => [\n            1,\n            2,\n        ],"),
            "{code}"
        );
        assert!(
            code.ends_with("    ]);\n\n$data = $response->json();"),
            "{code}"
        );
    }

    #[test]
    fn get_without_body_or_headers() {
        let mut recording = store();
        recording.method = "GET".to_owned();
        recording.request.query = None;
        recording.request.headers.clear();
        recording.request.body = None;
        recording.response.body = Value::Null;
        assert_eq!(
            curl(&recording, URL),
            "curl 'https://api.example.com/api/books'"
        );
        assert_eq!(
            javascript(&recording, URL),
            "const response = await fetch(\"https://api.example.com/api/books\");"
        );
        assert_eq!(
            php(&recording, URL),
            "use Illuminate\\Support\\Facades\\Http;\n\n$response = Http::get('https://api.example.com/api/books');"
        );
    }
}
