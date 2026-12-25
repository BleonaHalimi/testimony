//! The page shows what an API returned, and an API can return anything: markup in a response
//! must be shown as text and never run.

mod common;

use common::get;
use serde_json::json;
use testimony::{Endpoint, Examples, PageOptions, Recording, render};

const ATTACKS: [&str; 8] = [
    "<script>alert('xss')</script>",
    "<img src=x onerror=alert(1)>",
    "\"><svg onload=alert(1)>",
    "'><iframe src=javascript:alert(1)>",
    "</code></pre><script>alert(2)</script>",
    "</script><script>alert(3)</script>",
    "&lt;script&gt;alert(4)&lt;/script&gt;",
    "<!-- --><style>body{display:none}</style>",
];

/// A recording with `attack` in every place the page shows.
fn attacked(attack: &str) -> Recording {
    let mut recording = get(
        &format!("/api/{attack}/{{book}}"),
        &format!("/api/{attack}/7"),
        json!({
            "title": attack,
            attack: "as a key",
            "list": [attack, { "nested": attack }],
            "quotes": "it's \"quoted\" \\ backslashed\nnew line\ttab",
            "unicode": "café 日本語 🎉 \u{2028}\u{2029}",
            "long": attack.repeat(500),
        }),
    );
    recording.handler = format!("app::{attack}::show");
    recording.method = "GET".to_owned();
    recording.request.query = Some(format!("q={attack}"));
    recording.request.body = Some(json!({ "comment": attack }));
    recording
        .request
        .headers
        .push(("x-note".to_owned(), attack.to_owned()));
    recording
        .response
        .headers
        .push((format!("x-{attack}"), attack.to_owned()));
    recording
}

fn page(attack: &str) -> String {
    let recording = attacked(attack);
    let mut examples = Examples::from_recordings(&[recording]);
    examples.endpoints[0].summary = Some(attack.to_owned());
    examples.endpoints[0].description = Some(format!("{attack}\n\n{attack}"));
    examples.endpoints.push(Endpoint {
        method: "POST".to_owned(),
        uri: format!("/api/{attack}"),
        handler: attack.to_owned(),
        summary: None,
        description: Some(attack.to_owned()),
        group: Some(attack.to_owned()),
        examples: Vec::new(),
        other_fields: Default::default(),
    });
    render(
        &examples,
        &PageOptions {
            title: attack.to_owned(),
            base_url: format!("https://api.test/{attack}"),
        },
    )
}

#[test]
fn markup_from_the_api_is_shown_as_text() {
    for attack in ATTACKS {
        let page = page(attack);
        let lowercase = page.to_ascii_lowercase();
        // The page's own two scripts are the only ones, and no tag from the API made it in.
        assert_eq!(lowercase.matches("<script").count(), 2, "{attack}");
        assert_eq!(lowercase.matches("</script").count(), 2, "{attack}");
        // The theme button's two icons are the only SVG.
        assert_eq!(lowercase.matches("<svg").count(), 2, "{attack}");
        for tag in ["<img", "<iframe", "<!-- -->", "<style>body"] {
            assert!(
                !lowercase.contains(tag),
                "{tag} from {attack} reached the page"
            );
        }
        assert!(
            !page.contains(attack),
            "{attack} reached the page unescaped"
        );
        // The page has one `<style>` of its own.
        assert_eq!(lowercase.matches("<style").count(), 1, "{attack}");
    }
}

#[test]
fn escaped_text_is_escaped_again() {
    let page = page("&lt;b&gt;");
    assert!(page.contains("&amp;lt;b&amp;gt;"));
    assert!(!page.contains("<b>"));
}

#[test]
fn links_only_point_inside_the_page() {
    for attack in ATTACKS {
        let page = page(attack);
        for (index, _) in page.match_indices("href=\"") {
            let target = &page[index + 6..];
            assert!(
                target.starts_with('#'),
                "{attack}: {}",
                &target[..40.min(target.len())]
            );
        }
    }
}

#[test]
fn ids_are_plain_slugs() {
    let page = page("\"><svg onload=alert(1)>");
    for (index, _) in page.match_indices(" id=\"") {
        let id: String = page[index + 5..]
            .chars()
            .take_while(|c| *c != '"')
            .collect();
        assert!(
            id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "{id}"
        );
    }
}

#[test]
fn a_page_with_thousands_of_endpoints() {
    let recordings: Vec<Recording> = (0..2_000)
        .map(|index| {
            get(
                &format!("/api/resource-{index}/{{id}}"),
                &format!("/api/resource-{index}/{index}"),
                json!({ "id": index, "name": format!("Resource {index}") }),
            )
        })
        .collect();
    let examples = Examples::from_recordings(&recordings);
    assert_eq!(examples.endpoints.len(), 2_000);
    let page = render(&examples, &PageOptions::default());
    assert_eq!(page.matches("<script").count(), 2);
}
