//! Reads a request body into what a recording keeps: JSON as it was sent, a form's fields, or the
//! fields and files of a multipart upload. Any other body isn't kept, only that there was one.

use serde_json::{Map, Value};

use crate::recording::BodyFormat;

/// The body as a recording keeps it, from the request's `content-type` and the bytes it sent.
///
/// An empty body is no body, whatever its type. A file's contents are never kept: only its name,
/// type and size.
#[must_use]
pub fn read(content_type: Option<&str>, bytes: &[u8]) -> (BodyFormat, Option<Value>) {
    if bytes.is_empty() {
        return (BodyFormat::Json, None);
    }
    let (essence, parameters) = media_type(content_type.unwrap_or_default());
    let read = if essence == "application/json" || essence.ends_with("+json") {
        serde_json::from_slice(bytes)
            .ok()
            .map(|json| (BodyFormat::Json, json))
    } else if essence == "application/x-www-form-urlencoded" {
        Some((BodyFormat::Form, form(bytes)))
    } else if essence == "multipart/form-data" {
        parameters
            .iter()
            .find(|(name, _)| name == "boundary")
            .and_then(|(_, boundary)| multipart(bytes, boundary))
            .map(|fields| (BodyFormat::Multipart, fields))
    } else {
        None
    };
    match read {
        Some((format, body)) => (format, Some(body)),
        None => (BodyFormat::Unrecorded, None),
    }
}

/// The type in lowercase, such as `multipart/form-data`, and its parameters, such as
/// `boundary`, with their names in lowercase and quotes taken off their values. A `;` inside
/// quotes is part of the value, as in `filename="a;b.png"`, and so is a quote after a `\`.
fn media_type(content_type: &str) -> (String, Vec<(String, String)>) {
    let (essence, mut rest) = content_type.split_once(';').unwrap_or((content_type, ""));
    let mut parameters = Vec::new();
    while !rest.is_empty() {
        let (name, after) = match rest.find(['=', ';']) {
            Some(at) if rest[at..].starts_with('=') => (&rest[..at], &rest[at + 1..]),
            // A parameter with no value.
            Some(at) => {
                rest = &rest[at + 1..];
                continue;
            }
            None => break,
        };
        let after = after.trim_start();
        let (value, after) = if let Some(quoted) = after.strip_prefix('"') {
            quoted_string(quoted)
        } else {
            let end = after.find(';').unwrap_or(after.len());
            (after[..end].trim().to_owned(), &after[end..])
        };
        parameters.push((name.trim().to_ascii_lowercase(), value));
        rest = after.split_once(';').map_or("", |(_, rest)| rest);
    }
    (essence.trim().to_ascii_lowercase(), parameters)
}

/// The text of a quoted string, which `text` starts just inside of, and what follows it. `\"`
/// and `\\` are escapes; any other `\` is kept, because browsers send a Windows path as it is.
fn quoted_string(text: &str) -> (String, &str) {
    let mut value = String::new();
    let mut characters = text.char_indices().peekable();
    while let Some((at, character)) = characters.next() {
        match character {
            '"' => return (value, &text[at + 1..]),
            '\\' if matches!(characters.peek(), Some((_, '"' | '\\'))) => {
                if let Some((_, escaped)) = characters.next() {
                    value.push(escaped);
                }
            }
            character => value.push(character),
        }
    }
    // No closing quote: the rest is the value.
    (value, "")
}

/// A `filename*` value, as RFC 5987 writes it: `UTF-8''` and the name percent-encoded.
fn extended_value(value: &str) -> Option<String> {
    let mut parts = value.splitn(3, '\'');
    let charset = parts.next()?;
    let _language = parts.next()?;
    let encoded = parts.next()?;
    let is_utf8 = charset.eq_ignore_ascii_case("utf-8");
    (is_utf8 || charset.eq_ignore_ascii_case("us-ascii"))
        .then(|| decode(encoded.replace('+', "%2B").as_bytes()))
}

/// A form's fields, in the order they were sent. A name sent more than once, such as `tags[]`,
/// holds an array of its values.
fn form(bytes: &[u8]) -> Value {
    let mut fields = Map::new();
    for pair in bytes
        .split(|&byte| byte == b'&')
        .filter(|pair| !pair.is_empty())
    {
        let (name, value) = match pair.iter().position(|&byte| byte == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &[][..]),
        };
        add(&mut fields, decode(name), Value::String(decode(value)));
    }
    Value::Object(fields)
}

/// A form value with its `+` and `%XX` escapes decoded.
fn decode(text: &[u8]) -> String {
    let hex = |byte: u8| char::from(byte).to_digit(16);
    let mut bytes = Vec::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        match text[index] {
            b'+' => bytes.push(b' '),
            b'%' => match (text.get(index + 1), text.get(index + 2)) {
                (Some(&high), Some(&low)) if hex(high).is_some() && hex(low).is_some() => {
                    // Two hex digits make a byte, so the cast can't truncate.
                    #[allow(clippy::cast_possible_truncation)]
                    bytes.push((hex(high).unwrap_or(0) * 16 + hex(low).unwrap_or(0)) as u8);
                    index += 2;
                }
                _ => bytes.push(b'%'),
            },
            byte => bytes.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A multipart body's fields, or `None` when it isn't one. A text field is a string, as in a
/// form; a file is an object of its `filename`, `content_type` and `size`.
fn multipart(bytes: &[u8], boundary: &str) -> Option<Value> {
    let delimiter = format!("--{boundary}").into_bytes();
    let mut fields = Map::new();
    let mut at = find(bytes, &delimiter, 0)? + delimiter.len();
    loop {
        // After a delimiter: `--` ends the body, a line break starts a part.
        if bytes[at..].starts_with(b"--") {
            return Some(Value::Object(fields));
        }
        at += line_break(&bytes[at..])?;
        let next = find(bytes, &[b"\r\n", &delimiter[..]].concat(), at)?;
        let part = &bytes[at..next];
        at = next + 2 + delimiter.len();

        let split = find(part, b"\r\n\r\n", 0).map(|end| (end, end + 4));
        // A part with no headers starts with the blank line.
        let split = split.or_else(|| part.starts_with(b"\r\n").then_some((0, 2)))?;
        let (headers, contents) = (&part[..split.0], &part[split.1..]);
        let headers = String::from_utf8_lossy(headers);

        let mut name = None;
        let mut filename = None;
        let mut content_type = None;
        for line in headers.split("\r\n") {
            let Some((header, value)) = line.split_once(':') else {
                continue;
            };
            match header.trim().to_ascii_lowercase().as_str() {
                "content-disposition" => {
                    let (_, parameters) = media_type(value);
                    let mut extended = None;
                    for (parameter, value) in parameters {
                        match parameter.as_str() {
                            "name" => name = Some(value),
                            "filename" => filename = Some(value),
                            "filename*" => extended = extended_value(&value),
                            _ => {}
                        }
                    }
                    // `filename*` can hold any character, so it's the better name when sent.
                    filename = extended.or(filename);
                }
                "content-type" => content_type = Some(value.trim().to_owned()),
                _ => {}
            }
        }
        let Some(name) = name else {
            continue;
        };
        let value = match filename {
            Some(filename) => {
                let mut file = Map::new();
                file.insert("filename".to_owned(), Value::String(filename));
                file.insert(
                    "content_type".to_owned(),
                    Value::String(
                        content_type.unwrap_or_else(|| "application/octet-stream".to_owned()),
                    ),
                );
                file.insert("size".to_owned(), Value::from(contents.len()));
                Value::Object(file)
            }
            None => Value::String(String::from_utf8_lossy(contents).into_owned()),
        };
        add(&mut fields, name, value);
    }
}

/// The length of the line break at the start, `\r\n` or a bare `\n`, or `None` when there's none.
fn line_break(bytes: &[u8]) -> Option<usize> {
    if bytes.starts_with(b"\r\n") {
        Some(2)
    } else if bytes.starts_with(b"\n") {
        Some(1)
    } else {
        None
    }
}

/// Where `needle` first appears in `haystack`, from `from` on. The search takes time in
/// proportion to the haystack's length, whatever the needle, so a body crafted to match a long
/// boundary almost everywhere can't make it slow.
fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    memchr::memmem::find(haystack.get(from..)?, needle).map(|at| at + from)
}

/// Add a field, turning a name sent more than once into an array of its values.
fn add(fields: &mut Map<String, Value>, name: String, value: Value) {
    match fields.get_mut(&name) {
        Some(Value::Array(values)) => values.push(value),
        Some(existing) => {
            let first = existing.take();
            *existing = Value::Array(vec![first, value]);
        }
        None => {
            fields.insert(name, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_json() {
        assert_eq!(
            read(Some("application/json; charset=utf-8"), br#"{"a":1}"#),
            (BodyFormat::Json, Some(json!({ "a": 1 })))
        );
        assert_eq!(
            read(Some("application/vnd.api+json"), b"[1]"),
            (BodyFormat::Json, Some(json!([1])))
        );
    }

    #[test]
    fn an_empty_body_is_no_body() {
        assert_eq!(read(Some("text/csv"), b""), (BodyFormat::Json, None));
        assert_eq!(read(None, b""), (BodyFormat::Json, None));
    }

    #[test]
    fn keeps_no_other_body() {
        for (content_type, body) in [
            (Some("application/json"), &b"{not json"[..]),
            (Some("text/csv"), b"a,b\n1,2"),
            (Some("application/xml"), b"<a/>"),
            (None, b"raw"),
            (Some("multipart/form-data"), b"no boundary"),
            (Some("multipart/form-data; boundary=x"), b"not multipart"),
        ] {
            assert_eq!(
                read(content_type, body),
                (BodyFormat::Unrecorded, None),
                "{content_type:?}"
            );
        }
    }

    #[test]
    fn reads_a_form() {
        assert_eq!(
            read(
                Some("application/x-www-form-urlencoded"),
                b"title=It%27s+Emma&tags%5B%5D=a&tags%5B%5D=b&tags%5B%5D=c&empty=&flag&bad=%zz&utf=%C3%A9"
            ),
            (
                BodyFormat::Form,
                Some(json!({
                    "title": "It's Emma",
                    "tags[]": ["a", "b", "c"],
                    "empty": "",
                    "flag": "",
                    "bad": "%zz",
                    "utf": "é",
                }))
            )
        );
    }

    #[test]
    fn reads_a_multipart_upload_without_the_files_contents() {
        let body = "preamble\r\n--XyZ\r\n\
            Content-Disposition: form-data; name=\"title\"\r\n\r\n\
            Dune\r\nSecond line\r\n\
            --XyZ\r\n\
            content-disposition: form-data; name=\"cover\"; filename=\"cover.png\"\r\n\
            Content-Type: image/png\r\n\r\n\
            \u{1}\u{2}\u{3}\u{4}\r\n\
            --XyZ\r\n\
            Content-Disposition: form-data; name=\"pages\"; filename=\"a.txt\"\r\n\r\n\
            abc\r\n\
            --XyZ\r\n\
            Content-Disposition: form-data; name=\"pages\"; filename=\"b.txt\"\r\n\r\n\
            de\r\n\
            --XyZ--\r\n";
        assert_eq!(
            read(
                Some("multipart/form-data; boundary=\"XyZ\""),
                body.as_bytes()
            ),
            (
                BodyFormat::Multipart,
                Some(json!({
                    "title": "Dune\r\nSecond line",
                    "cover": { "filename": "cover.png", "content_type": "image/png", "size": 4 },
                    "pages": [
                        { "filename": "a.txt", "content_type": "application/octet-stream", "size": 3 },
                        { "filename": "b.txt", "content_type": "application/octet-stream", "size": 2 },
                    ],
                }))
            )
        );
    }

    /// A `;` or an escaped quote inside a quoted file name is part of the name.
    #[test]
    fn file_names_with_semicolons_quotes_and_other_characters() {
        let upload = |disposition: &str| {
            let body = format!(
                "--b\r\nContent-Disposition: form-data; {disposition}\r\n\r\nab\r\n--b--\r\n"
            );
            let (format, fields) = read(Some("multipart/form-data; boundary=b"), body.as_bytes());
            assert_eq!(format, BodyFormat::Multipart, "{disposition}");
            fields.unwrap()["cover"]["filename"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        for (disposition, filename) in [
            (r#"name="cover"; filename="a;b.png""#, "a;b.png"),
            (
                r#"name="cover"; filename="say \"hi\".png""#,
                r#"say "hi".png"#,
            ),
            (
                r#"name="cover"; filename="C:\photos\a.png""#,
                r"C:\photos\a.png",
            ),
            (
                r#"name="cover"; filename="back\\slash.png""#,
                r"back\slash.png",
            ),
            (r#"name="cover"; filename="a=b; c.png"; x=1"#, "a=b; c.png"),
            ("name=cover; filename=plain.png", "plain.png"),
            (
                r#"name="cover"; filename="fallback.png"; filename*=UTF-8''caf%C3%A9%3B.png"#,
                "café;.png",
            ),
            (r#"name="cover"; filename="unclosed.png"#, "unclosed.png"),
        ] {
            assert_eq!(upload(disposition), filename, "{disposition}");
        }
    }

    #[test]
    fn media_types_and_their_parameters() {
        assert_eq!(
            media_type(r#"Multipart/Form-Data; Boundary="a;b"; charset=utf-8"#),
            (
                "multipart/form-data".to_owned(),
                vec![
                    ("boundary".to_owned(), "a;b".to_owned()),
                    ("charset".to_owned(), "utf-8".to_owned())
                ]
            )
        );
        assert_eq!(media_type("text/plain"), ("text/plain".to_owned(), vec![]));
        assert_eq!(
            media_type("text/plain; flag; a = 1 ;"),
            (
                "text/plain".to_owned(),
                vec![("a".to_owned(), "1".to_owned())]
            )
        );
    }

    /// A boundary that the body nearly matches at every byte would make a naive search take
    /// the body's length times the boundary's. This one would take minutes that way.
    #[test]
    fn a_body_crafted_against_its_boundary_is_read_quickly() {
        let boundary = format!("{}b", "a".repeat(8_000));
        let body = format!("--{boundary}\r\n\r\n{}", "a".repeat(4 * 1024 * 1024));
        let started = std::time::Instant::now();
        assert_eq!(
            read(
                Some(&format!("multipart/form-data; boundary={boundary}")),
                body.as_bytes()
            ),
            (BodyFormat::Unrecorded, None)
        );
        assert!(started.elapsed().as_secs() < 10, "{:?}", started.elapsed());
    }

    #[test]
    fn a_multipart_body_with_no_closing_delimiter_isnt_read() {
        let body = "--b\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1";
        assert_eq!(
            read(Some("multipart/form-data; boundary=b"), body.as_bytes()),
            (BodyFormat::Unrecorded, None)
        );
    }
}
