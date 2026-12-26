//! Code samples that send a recorded request again: curl, JavaScript and PHP.
//!
//! A value that was hidden when it was recorded becomes a placeholder the reader fills in, such as
//! `YOUR_TOKEN` or `YOUR_PASSWORD`. So does a file to upload, and a body that wasn't recorded.

use serde_json::Value;

use crate::recording::{BodyFormat, Recording};
use crate::redact::HIDDEN;

/// A request, ready to be written as code.
struct Call {
    method: String,
    url: String,
    /// The headers worth showing a reader, without `Authorization`.
    headers: Vec<(String, String)>,
    /// How the request logged in, when it sent `Authorization`.
    auth: Option<Auth>,
    body: Option<Value>,
    format: BodyFormat,
}

/// The `Authorization` a request sent. Its credentials were hidden, so the reader fills them in.
enum Auth {
    /// The token, `YOUR_TOKEN` when it was hidden.
    Bearer(String),
    Basic,
    Digest,
    /// Another scheme, and its credentials.
    Other(String, String),
}

impl Auth {
    /// A saved value: `Basic [hidden]`, or `[hidden]` alone from a version that didn't keep the
    /// scheme, which is taken as a bearer token.
    fn of(value: &str) -> Self {
        let credentials = |credentials: &str| {
            if credentials.trim() == HIDDEN {
                "YOUR_TOKEN".to_owned()
            } else {
                credentials.trim().to_owned()
            }
        };
        let Some(scheme) = crate::redact::scheme(value) else {
            return Self::Bearer(credentials(value));
        };
        let rest = &value.trim()[scheme.len()..];
        match scheme.to_ascii_lowercase().as_str() {
            "bearer" => Self::Bearer(credentials(rest)),
            "basic" => Self::Basic,
            "digest" => Self::Digest,
            _ => Self::Other(
                scheme.to_owned(),
                credentials(rest).replace("YOUR_TOKEN", "YOUR_CREDENTIALS"),
            ),
        }
    }

    /// The `Authorization` header to send, for clients that are given it as a header.
    fn header(&self) -> String {
        match self {
            Self::Bearer(token) => format!("Bearer {token}"),
            Self::Basic => "Basic YOUR_CREDENTIALS".to_owned(),
            Self::Digest => "Digest YOUR_CREDENTIALS".to_owned(),
            Self::Other(scheme, credentials) => format!("{scheme} {credentials}"),
        }
    }
}

const USERNAME: &str = "YOUR_USERNAME";
const PASSWORD: &str = "YOUR_PASSWORD";

/// One field of a form or upload, in the order sent.
enum Field {
    Text(String, String),
    /// A file to upload: the field's name, the file's name and its content type.
    File(String, String, String),
}

impl Call {
    /// The fields of a form or multipart body, one for each value sent.
    fn fields(&self) -> Vec<Field> {
        let mut fields = Vec::new();
        let Some(Value::Object(body)) = &self.body else {
            return fields;
        };
        for (name, value) in body {
            let values = match value {
                Value::Array(values) => values.iter().collect(),
                value => vec![value],
            };
            for value in values {
                fields.push(match value {
                    Value::Object(file) => {
                        let text = |key: &str| {
                            file.get(key)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned()
                        };
                        Field::File(name.clone(), text("filename"), text("content_type"))
                    }
                    Value::String(text) => Field::Text(name.clone(), text.clone()),
                    other => Field::Text(name.clone(), other.to_string()),
                });
            }
        }
        fields
    }

    /// The `Content-Type` the request sent, for a body that wasn't recorded.
    fn content_type(&self) -> &str {
        self.headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map_or("application/octet-stream", |(_, value)| value.as_str())
    }
}

/// `cover` as `YOUR_COVER_FILE`, a file the reader picks.
fn file_placeholder(name: &str) -> String {
    format!("{}_FILE", placeholder(name.trim_end_matches("[]")))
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
        let mut auth = None;
        for (name, value) in &recording.request.headers {
            let lowercase = name.to_ascii_lowercase();
            if lowercase == "authorization" {
                auth = Some(Auth::of(value));
            } else if shows_header(&lowercase) {
                let value = if value == HIDDEN {
                    placeholder(name)
                } else {
                    value.clone()
                };
                headers.push((header_case(name), value));
            }
        }
        let format = recording.request.body_format;
        match format {
            // Each client writes a form's or an upload's type itself, and an upload's boundary
            // must be the one the client chose.
            BodyFormat::Form | BodyFormat::Multipart => {
                headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
            }
            BodyFormat::Json
                if recording.request.body.is_some()
                    && !headers
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case("content-type")) =>
            {
                headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
            }
            BodyFormat::Json | BodyFormat::Unrecorded => {}
        }

        let body = recording.request.body.clone().map(|mut body| {
            placeholders_in_json(&mut body, None);
            body
        });

        Self {
            method: recording.method.to_ascii_uppercase(),
            url,
            headers,
            auth,
            body,
            format,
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
    // `-X HEAD` would wait for a body that never comes; `-I` sends a `HEAD` and expects none.
    let mut lines = vec![match call.method.as_str() {
        "GET" => format!("curl {}", shell_quote(&call.url)),
        "HEAD" => format!("curl -I {}", shell_quote(&call.url)),
        method => format!("curl -X {} {}", shell_word(method), shell_quote(&call.url)),
    }];
    match &call.auth {
        Some(Auth::Basic) => lines.push(format!(
            "-u {}",
            shell_quote(&format!("{USERNAME}:{PASSWORD}"))
        )),
        Some(Auth::Digest) => lines.push(format!(
            "--digest -u {}",
            shell_quote(&format!("{USERNAME}:{PASSWORD}"))
        )),
        Some(auth) => lines.push(format!(
            "-H {}",
            shell_quote(&format!("Authorization: {}", auth.header()))
        )),
        None => {}
    }
    for (name, value) in &call.headers {
        lines.push(format!("-H {}", shell_quote(&format!("{name}: {value}"))));
    }
    match call.format {
        BodyFormat::Json => {
            if let Some(body) = &call.body {
                lines.push(format!("-d {}", indent(&shell_quote(&pretty(body)), "  ")));
            }
        }
        BodyFormat::Form => {
            for field in call.fields() {
                if let Field::Text(name, value) = field {
                    lines.push(format!(
                        "--data-urlencode {}",
                        shell_quote(&format!("{name}={value}"))
                    ));
                }
            }
        }
        // `--form-string`, so a value that starts with `@` or `<` isn't read as a file.
        BodyFormat::Multipart => {
            for field in call.fields() {
                lines.push(match field {
                    Field::Text(name, value) => {
                        format!("--form-string {}", shell_quote(&format!("{name}={value}")))
                    }
                    Field::File(name, filename, content_type) => {
                        let mut file = format!("{name}=@{}", curl_file_name(&filename));
                        if !content_type.is_empty() {
                            file.push_str(";type=");
                            file.push_str(&content_type);
                        }
                        format!("-F {}", shell_quote(&file))
                    }
                });
            }
        }
        BodyFormat::Unrecorded => lines.push("--data-binary @YOUR_BODY_FILE".to_owned()),
    }
    lines.join(" \\\n  ")
}

/// A file name as curl's `-F` reads it: in double quotes when it holds a character `-F` gives
/// a meaning, such as the `;` before `type=`.
fn curl_file_name(name: &str) -> String {
    if name.contains([';', ',', '"', '\\']) {
        format!("\"{}\"", name.replace('\\', r"\\").replace('"', "\\\""))
    } else {
        name.to_owned()
    }
}

/// A word for the shell as it is when it's only letters, as an HTTP method usually is, and quoted
/// otherwise. A method may hold `|`, `&` or `$`, which the shell would act on.
fn shell_word(text: &str) -> String {
    if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        text.to_owned()
    } else {
        shell_quote(text)
    }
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
    if let Some(auth) = &call.auth {
        let value = match auth {
            Auth::Basic => format!(
                "\"Basic \" + btoa({})",
                js_string(&format!("{USERNAME}:{PASSWORD}"))
            ),
            auth => js_string(&auth.header()),
        };
        headers.insert(0, format!("    Authorization: {value},"));
    }
    if !headers.is_empty() {
        options.push(format!("  headers: {{\n{}\n  }},", headers.join("\n")));
    }
    let mut before = String::new();
    match call.format {
        BodyFormat::Json => {
            if let Some(body) = &call.body {
                options.push(format!(
                    "  body: JSON.stringify({}),",
                    indent(&pretty(body), "  ")
                ));
            }
        }
        BodyFormat::Form => {
            let pairs: Vec<String> = call
                .fields()
                .into_iter()
                .filter_map(|field| match field {
                    Field::Text(name, value) => Some(format!(
                        "    [{}, {}],",
                        js_string(&name),
                        js_string(&value)
                    )),
                    Field::File(..) => None,
                })
                .collect();
            options.push(format!(
                "  body: new URLSearchParams([\n{}\n  ]),",
                pairs.join("\n")
            ));
        }
        BodyFormat::Multipart => {
            before.push_str("const form = new FormData();\n");
            for field in call.fields() {
                let line = match field {
                    Field::Text(name, value) => {
                        format!("form.append({}, {});", js_string(&name), js_string(&value))
                    }
                    Field::File(name, filename, _) => format!(
                        "form.append({}, {}, {});",
                        js_string(&name),
                        file_placeholder(&name),
                        js_string(&filename)
                    ),
                };
                before.push_str(&line);
                before.push('\n');
            }
            before.push('\n');
            options.push("  body: form,".to_owned());
        }
        BodyFormat::Unrecorded => options.push("  body: YOUR_BODY,".to_owned()),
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
    format!("{before}const response = await {request};{read}")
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

    match &call.auth {
        Some(Auth::Bearer(token)) => call_on(format!("withToken({})", php_string(token))),
        Some(Auth::Basic) => call_on(format!(
            "withBasicAuth({}, {})",
            php_string(USERNAME),
            php_string(PASSWORD)
        )),
        Some(Auth::Digest) => call_on(format!(
            "withDigestAuth({}, {})",
            php_string(USERNAME),
            php_string(PASSWORD)
        )),
        Some(Auth::Other(scheme, credentials)) => call_on(format!(
            "withToken({}, {})",
            php_string(credentials),
            php_string(scheme)
        )),
        None => {}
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

    // A form's fields, or an upload's text fields, go in the data array, with a name sent more
    // than once as an array: `tags[]` as `'tags' => [...]`.
    let mut data = serde_json::Map::new();
    match call.format {
        BodyFormat::Json => {}
        BodyFormat::Form => call_on("asForm()".to_owned()),
        BodyFormat::Multipart => {
            for field in call.fields() {
                if let Field::File(name, filename, content_type) = field {
                    let mut arguments = vec![
                        php_string(&name),
                        format!("file_get_contents({})", php_string(&filename)),
                        php_string(&filename),
                    ];
                    if !content_type.is_empty() {
                        arguments
                            .push(format!("['Content-Type' => {}]", php_string(&content_type)));
                    }
                    call_on(format!("attach({})", arguments.join(", ")));
                }
            }
        }
        BodyFormat::Unrecorded => call_on(format!(
            "withBody(file_get_contents('YOUR_BODY_FILE'), {})",
            php_string(call.content_type())
        )),
    }
    if matches!(call.format, BodyFormat::Form | BodyFormat::Multipart) {
        for field in call.fields() {
            if let Field::Text(name, value) = field {
                let key = name.strip_suffix("[]").unwrap_or(&name).to_owned();
                let value = Value::String(value);
                match data.get_mut(&key) {
                    Some(Value::Array(values)) => values.push(value),
                    Some(existing) => {
                        let first = existing.take();
                        *existing = Value::Array(vec![first, value]);
                    }
                    None if name.ends_with("[]") => {
                        data.insert(key, Value::Array(vec![value]));
                    }
                    None => {
                        data.insert(key, value);
                    }
                }
            }
        }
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
    match call.format {
        BodyFormat::Json => {
            if let Some(body) = &call.body {
                arguments.push(indent(&php_value(body, 1), "    "));
            }
        }
        BodyFormat::Form | BodyFormat::Multipart if !data.is_empty() => {
            arguments.push(indent(&php_value(&Value::Object(data), 1), "    "));
        }
        BodyFormat::Form | BodyFormat::Multipart | BodyFormat::Unrecorded => {}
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
                body_format: Default::default(),
            },
            response: RecordedResponse {
                status: 201,
                headers: vec![],
                body: json!({ "id": 1 }),
            },
        }
    }

    const URL: &str = "https://api.example.com/";

    fn with_auth(value: &str) -> Recording {
        let mut recording = store();
        recording.request.headers[0].1 = value.to_owned();
        recording.request.body = None;
        recording.request.query = None;
        recording
    }

    /// The scheme is kept when the credentials are hidden, so each sample logs in the same way.
    #[test]
    fn each_way_of_logging_in() {
        let samples = |value: &str| {
            let recording = with_auth(value);
            [
                curl(&recording, URL),
                javascript(&recording, URL),
                php(&recording, URL),
            ]
            .map(|code| code.lines().take(4).collect::<Vec<_>>().join("\n"))
        };
        let [curl, javascript, php] = samples("Basic [hidden]");
        assert!(
            curl.contains("\n  -u 'YOUR_USERNAME:YOUR_PASSWORD' \\"),
            "{curl}"
        );
        assert!(
            javascript
                .contains("Authorization: \"Basic \" + btoa(\"YOUR_USERNAME:YOUR_PASSWORD\"),"),
            "{javascript}"
        );
        assert!(
            php.contains("Http::withBasicAuth('YOUR_USERNAME', 'YOUR_PASSWORD')"),
            "{php}"
        );

        let [curl, _, php] = samples("Digest [hidden]");
        assert!(
            curl.contains("--digest -u 'YOUR_USERNAME:YOUR_PASSWORD'"),
            "{curl}"
        );
        assert!(php.contains("withDigestAuth("), "{php}");

        for value in ["Bearer [hidden]", "[hidden]"] {
            let [curl, javascript, php] = samples(value);
            assert!(
                curl.contains("'Authorization: Bearer YOUR_TOKEN'"),
                "{curl}"
            );
            assert!(javascript.contains("\"Bearer YOUR_TOKEN\""), "{javascript}");
            assert!(php.contains("withToken('YOUR_TOKEN')"), "{php}");
        }

        let [curl, javascript, php] = samples("HMAC-SHA256 [hidden]");
        assert!(
            curl.contains("'Authorization: HMAC-SHA256 YOUR_CREDENTIALS'"),
            "{curl}"
        );
        assert!(
            javascript.contains("\"HMAC-SHA256 YOUR_CREDENTIALS\""),
            "{javascript}"
        );
        assert!(
            php.contains("withToken('YOUR_CREDENTIALS', 'HMAC-SHA256')"),
            "{php}"
        );
    }

    /// `curl -X HEAD` waits for a body that never comes.
    /// A method is a token that may hold `|`, `&` or `$`, so it's quoted unless it's only letters.
    #[test]
    fn a_method_the_shell_would_act_on_is_quoted() {
        let mut recording = store();
        recording.method = "PURGE".to_owned();
        assert!(curl(&recording, URL).starts_with("curl -X PURGE 'https://"));
        recording.method = "X|id&$HOME".to_owned();
        assert!(
            curl(&recording, URL).starts_with("curl -X 'X|ID&$HOME' 'https://"),
            "{}",
            curl(&recording, URL)
        );
    }

    #[test]
    fn a_head_request_uses_curl_i() {
        let mut recording = with_auth("Bearer [hidden]");
        recording.method = "HEAD".to_owned();
        assert!(curl(&recording, URL).starts_with("curl -I 'https://api.example.com/api/books'"));
    }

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

    /// A request with this body, sent as `format` with this content type. Field names are in
    /// order, so the samples are the same whether or not serde_json keeps the order it was given.
    fn sent_as(format: BodyFormat, content_type: &str, body: Option<Value>) -> Recording {
        let mut recording = store();
        recording.request.query = None;
        recording.request.headers = vec![
            ("accept".to_owned(), "application/json".to_owned()),
            ("content-type".to_owned(), content_type.to_owned()),
        ];
        recording.request.body = body;
        recording.request.body_format = format;
        recording
    }

    #[test]
    fn a_form() {
        let recording = sent_as(
            BodyFormat::Form,
            "application/x-www-form-urlencoded",
            Some(json!({ "password": HIDDEN, "tags[]": ["a", "b"], "title": "It's Emma" })),
        );
        assert_eq!(
            curl(&recording, URL),
            "curl -X POST 'https://api.example.com/api/books' \\\n  \
             -H 'Accept: application/json' \\\n  \
             --data-urlencode 'password=YOUR_PASSWORD' \\\n  \
             --data-urlencode 'tags[]=a' \\\n  \
             --data-urlencode 'tags[]=b' \\\n  \
             --data-urlencode 'title=It'\\''s Emma'"
        );
        assert_eq!(
            javascript(&recording, URL),
            "const response = await fetch(\"https://api.example.com/api/books\", {\n  \
             method: \"POST\",\n  headers: {\n    \"Accept\": \"application/json\",\n  },\n  \
             body: new URLSearchParams([\n    [\"password\", \"YOUR_PASSWORD\"],\n    \
             [\"tags[]\", \"a\"],\n    [\"tags[]\", \"b\"],\n    [\"title\", \"It's Emma\"],\n  ]),\n});\n\
             const data = await response.json();"
        );
        assert_eq!(
            php(&recording, URL),
            "use Illuminate\\Support\\Facades\\Http;\n\n$response = Http::acceptJson()\n    \
             ->asForm()\n    ->post('https://api.example.com/api/books', [\n        \
             'password' => 'YOUR_PASSWORD',\n        'tags' => [\n            'a',\n            'b',\n        ],\n        \
             'title' => 'It\\'s Emma',\n    ]);\n\n$data = $response->json();"
        );
    }

    #[test]
    fn an_upload() {
        let recording = sent_as(
            BodyFormat::Multipart,
            "multipart/form-data; boundary=laravel-rust-test-boundary",
            Some(json!({
                "cover": { "content_type": "image/png", "filename": "cover.png", "size": 4 },
                "title": "@Dune",
            })),
        );
        assert_eq!(
            curl(&recording, URL),
            "curl -X POST 'https://api.example.com/api/books' \\\n  \
             -H 'Accept: application/json' \\\n  \
             -F 'cover=@cover.png;type=image/png' \\\n  \
             --form-string 'title=@Dune'"
        );
        assert_eq!(
            javascript(&recording, URL),
            "const form = new FormData();\nform.append(\"cover\", YOUR_COVER_FILE, \"cover.png\");\n\
             form.append(\"title\", \"@Dune\");\n\n\
             const response = await fetch(\"https://api.example.com/api/books\", {\n  \
             method: \"POST\",\n  headers: {\n    \"Accept\": \"application/json\",\n  },\n  \
             body: form,\n});\nconst data = await response.json();"
        );
        assert_eq!(
            php(&recording, URL),
            "use Illuminate\\Support\\Facades\\Http;\n\n$response = Http::acceptJson()\n    \
             ->attach('cover', file_get_contents('cover.png'), 'cover.png', ['Content-Type' => 'image/png'])\n    \
             ->post('https://api.example.com/api/books', [\n        'title' => '@Dune',\n    ]);\n\n\
             $data = $response->json();"
        );
    }

    #[test]
    fn a_body_that_wasnt_recorded() {
        let recording = sent_as(BodyFormat::Unrecorded, "text/csv", None);
        assert_eq!(
            curl(&recording, URL),
            "curl -X POST 'https://api.example.com/api/books' \\\n  \
             -H 'Accept: application/json' \\\n  \
             -H 'Content-Type: text/csv' \\\n  \
             --data-binary @YOUR_BODY_FILE"
        );
        assert!(
            javascript(&recording, URL)
                .contains("    \"Content-Type\": \"text/csv\",\n  },\n  body: YOUR_BODY,\n});")
        );
        assert!(php(&recording, URL).contains(
            "->withBody(file_get_contents('YOUR_BODY_FILE'), 'text/csv')\n    ->post('https://api.example.com/api/books');"
        ));
    }

    #[test]
    fn curl_quotes_file_names_it_would_misread() {
        assert_eq!(curl_file_name("cover.png"), "cover.png");
        assert_eq!(
            curl_file_name(r#"a;b "c" \d.png"#),
            r#""a;b \"c\" \\d.png""#
        );
    }
}
