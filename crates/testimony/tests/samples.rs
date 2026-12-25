//! The code samples must run as written. Each is checked by the real tool: `sh -n` for curl,
//! `node --check` for JavaScript and `php -l` for PHP.
//!
//! A missing tool skips its check, unless `TESTIMONY_SYNTAX_CHECK=1`, as CI sets it, which
//! makes a missing tool fail the test.

mod common;

use std::path::Path;
use std::process::Command;

use common::get;
use serde_json::json;
use testimony::{BodyFormat, Recording, samples};

/// Requests of every kind, with text that is awkward in each language.
fn requests() -> Vec<Recording> {
    let awkward =
        "it's \"quoted\" \\ $HOME `whoami` ${x} #{y} \n\t é 日本 🎉 </script> ?> \u{2028}";
    let mut all = Vec::new();
    for method in ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"] {
        let mut recording = get(
            "/api/books/{book}",
            "/api/books/7",
            json!({ "id": 7, "title": awkward }),
        );
        recording.method = method.to_owned();
        all.push(recording.clone());

        recording.request.query = Some("page=2&q=caf%C3%A9&tags[]=a&api_token=[hidden]".to_owned());
        recording.request.headers = vec![
            ("accept".to_owned(), "application/json".to_owned()),
            ("content-type".to_owned(), "application/json".to_owned()),
            ("authorization".to_owned(), "[hidden]".to_owned()),
            ("x-note".to_owned(), awkward.replace('\n', " ")),
        ];
        recording.request.body = Some(json!({
            "title": awkward,
            "password": "[hidden]",
            "nested": { "list": [1, 2.5, true, null, { "deep": [] }], "empty": {} },
            awkward: "as a key",
        }));
        all.push(recording.clone());

        // Each way of logging in, as the recorder saves it.
        for auth in [
            "Bearer [hidden]",
            "Basic [hidden]",
            "Digest [hidden]",
            "HMAC-SHA256 [hidden]",
        ] {
            let mut with_auth = recording.clone();
            with_auth.request.headers[2].1 = auth.to_owned();
            all.push(with_auth);
        }

        recording.response.body = serde_json::Value::Null;
        recording.request.body = Some(json!([]));
        all.push(recording.clone());

        // A form, an upload, and a body that wasn't recorded.
        let fields = json!({
            "title": awkward,
            "password": "[hidden]",
            "tags[]": ["a", awkward],
            awkward: "as a name",
            "@starts": "@/etc/passwd",
        });
        recording.request.body_format = BodyFormat::Form;
        recording.request.headers[1].1 = "application/x-www-form-urlencoded".to_owned();
        recording.request.body = Some(fields.clone());
        all.push(recording.clone());

        let mut upload = fields;
        upload["cover"] = json!({ "filename": "it's a \"cover\"; v2.png", "content_type": "image/png", "size": 4 });
        upload["pages[]"] = json!([
            { "filename": "a.txt", "content_type": "text/plain", "size": 1 },
            { "filename": "b.txt", "content_type": "", "size": 1 },
        ]);
        recording.request.body_format = BodyFormat::Multipart;
        recording.request.headers[1].1 = "multipart/form-data; boundary=x".to_owned();
        recording.request.body = Some(upload);
        all.push(recording.clone());

        recording.request.body_format = BodyFormat::Unrecorded;
        recording.request.headers[1].1 = "text/csv".to_owned();
        recording.request.body = None;
        all.push(recording);
    }
    all
}

fn strict() -> bool {
    std::env::var("TESTIMONY_SYNTAX_CHECK").is_ok_and(|value| value == "1")
}

/// Run `tool` on each sample, written to a file with this extension. `false` when skipped.
fn check_each(
    tool: &str,
    arguments: &[&str],
    extension: &str,
    wrap: impl Fn(&str) -> String,
) -> bool {
    let found = Command::new(tool).arg("--version").output().is_ok();
    if !found {
        assert!(!strict(), "{tool} is needed to check the samples");
        eprintln!("skipped: {tool} isn't installed");
        return false;
    }
    let directory = tempfile::tempdir().unwrap();
    for (index, recording) in requests().iter().enumerate() {
        let code = match extension {
            "sh" => samples::curl(recording, "https://api.test"),
            "mjs" => samples::javascript(recording, "https://api.test"),
            _ => samples::php(recording, "https://api.test"),
        };
        let path = directory.path().join(format!("sample-{index}.{extension}"));
        std::fs::write(&path, wrap(&code)).unwrap();
        let output = run(tool, arguments, &path);
        assert!(
            output.status.success(),
            "{tool} rejected sample {index}:\n{code}\n\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    true
}

fn run(tool: &str, arguments: &[&str], path: &Path) -> std::process::Output {
    Command::new(tool)
        .args(arguments)
        .arg(path)
        .output()
        .unwrap()
}

#[test]
fn curl_samples_are_valid_shell() {
    check_each("sh", &["-n"], "sh", str::to_owned);
}

#[test]
fn javascript_samples_are_valid_modules() {
    // A module, so the top-level `await` is allowed.
    check_each("node", &["--check"], "mjs", str::to_owned);
}

#[test]
fn php_samples_are_valid_php() {
    check_each("php", &["-l"], "php", |code| format!("<?php\n\n{code}\n"));
}

/// The shell must also read the curl command back as the same words, with every quote intact.
#[test]
fn curl_samples_keep_their_text() {
    let found = Command::new("sh").arg("-c").arg("true").output().is_ok();
    if !found {
        assert!(!strict(), "sh is needed to check the samples");
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    for recording in requests() {
        let code = samples::curl(&recording, "https://api.test");
        // Print each argument on its own line instead of running curl. The script goes in a
        // file, as passing it as an argument would quote it again on Windows.
        let script = directory.path().join("words.sh");
        std::fs::write(
            &script,
            format!("printf '%s\\n' {}", code.trim_start_matches("curl")),
        )
        .unwrap();
        let output = run("sh", &[], &script);
        assert!(output.status.success(), "{code}");
        let words = String::from_utf8(output.stdout).unwrap();
        let fields = || {
            let Some(serde_json::Value::Object(fields)) = &recording.request.body else {
                panic!("no fields in {code}");
            };
            fields.clone()
        };
        let sent = |flag: &str, name: &str, value: &str| {
            let value = if value == "[hidden]" {
                "YOUR_PASSWORD"
            } else {
                value
            };
            let word = format!("\n{flag}\n{name}={value}\n");
            assert!(words.contains(&word), "{word:?} isn't in {code}");
        };
        match recording.request.body_format {
            BodyFormat::Form | BodyFormat::Multipart => {
                let flag = if recording.request.body_format == BodyFormat::Form {
                    "--data-urlencode"
                } else {
                    "--form-string"
                };
                for (name, value) in fields() {
                    match value {
                        serde_json::Value::String(value) => sent(flag, &name, &value),
                        serde_json::Value::Array(values) => {
                            for value in values {
                                match value.as_str() {
                                    Some(value) => sent(flag, &name, value),
                                    None => sent("-F", &name, &file(&value)),
                                }
                            }
                        }
                        file_value => sent("-F", &name, &file(&file_value)),
                    }
                }
                assert!(!words.contains("Content-Type"), "{code}");
                continue;
            }
            BodyFormat::Unrecorded => {
                assert!(words.contains("\n--data-binary\n@YOUR_BODY_FILE"), "{code}");
                assert!(words.contains("Content-Type: text/csv"), "{code}");
                continue;
            }
            BodyFormat::Json => {}
        }
        if let Some(body) = &recording.request.body {
            let sent: serde_json::Value = serde_json::from_str(
                words
                    .split("\n-d\n")
                    .nth(1)
                    .unwrap_or_else(|| panic!("no body in {code}")),
            )
            .unwrap();
            let mut expected = body.clone();
            if let Some(password) = expected.get_mut("password") {
                *password = json!("YOUR_PASSWORD");
            }
            assert_eq!(sent, expected, "{code}");
        }
    }
}

/// How curl's `-F` names a file to upload: `@` and its name, and its type when it has one.
fn file(file: &serde_json::Value) -> String {
    let name = file["filename"].as_str().unwrap();
    let name = if name.contains([';', ',', '"', '\\']) {
        format!("\"{}\"", name.replace('\\', r"\\").replace('"', "\\\""))
    } else {
        name.to_owned()
    };
    match file["content_type"].as_str().unwrap() {
        "" => format!("@{name}"),
        content_type => format!("@{name};type={content_type}"),
    }
}
