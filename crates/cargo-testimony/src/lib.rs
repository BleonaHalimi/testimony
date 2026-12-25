//! The `build` and `check` commands behind `cargo testimony`.
//!
//! `build` turns the recordings of a `TESTIMONY_RECORD=1 cargo test` run into a docs folder:
//! `index.html`, the page, and `testimony.json`, the stable examples it was built from. Commit
//! the folder. `check` builds the same folder in memory and fails when it differs from the one
//! committed, saying what changed, so CI catches docs that no longer match the API. A page that
//! differs only in how it's drawn, because another version of Testimony built it or it was
//! edited by hand, is a warning rather than a failure: the API it shows is the same.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use testimony::{Examples, PageOptions, Spec};

const USAGE: &str = "\
Usage: cargo testimony <command> [options]

Commands:
  build    Build the docs from the recordings of `TESTIMONY_RECORD=1 cargo test`
  check    Fail when the built docs no longer match the recordings

Options:
  --recordings <dir>   Where the tests saved recordings [default: target/testimony]
  --out <dir>          The docs folder to write or check [default: docs/api]
  --openapi <file>     An openapi.json listing endpoints, tested or not
  --title <text>       The page title [default: the last build's, or \"API reference\"]
  --base-url <url>     The address in code samples [default: the last build's, or
                       https://api.example.com]
  -h, --help           Show this help
  -V, --version        Show the version
";

/// The examples file in the docs folder.
pub const SNAPSHOT: &str = "testimony.json";
/// The page in the docs folder.
pub const PAGE: &str = "index.html";

/// What a command printed and the exit code: 0 when it worked, 1 when `check` found the docs
/// out of date, 2 for any other problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub code: u8,
    pub output: String,
}

impl Outcome {
    fn ok(output: String) -> Self {
        Self { code: 0, output }
    }

    fn error(message: impl std::fmt::Display) -> Self {
        Self {
            code: 2,
            output: format!("error: {message}\n"),
        }
    }
}

/// The options both commands take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub recordings: PathBuf,
    pub out: PathBuf,
    pub openapi: Option<PathBuf>,
    pub title: Option<String>,
    pub base_url: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            recordings: PathBuf::from("target/testimony"),
            out: PathBuf::from("docs/api"),
            openapi: None,
            title: None,
            base_url: None,
        }
    }
}

/// What `testimony.json` holds: the page options and the examples.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    title: String,
    base_url: String,
    #[serde(flatten)]
    examples: Examples,
}

impl Snapshot {
    fn to_json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).unwrap_or_default();
        json.push('\n');
        json
    }

    fn page(&self) -> String {
        testimony::render(
            &self.examples,
            &PageOptions {
                title: self.title.clone(),
                base_url: self.base_url.clone(),
            },
        )
    }
}

/// Run `cargo testimony` with its arguments, the program name left out. The `testimony` that
/// cargo passes first is skipped.
pub fn run(arguments: impl IntoIterator<Item = String>) -> Outcome {
    let mut arguments = arguments.into_iter().peekable();
    if arguments.peek().is_some_and(|first| first == "testimony") {
        arguments.next();
    }

    let mut command = None;
    let mut options = Options::default();
    while let Some(argument) = arguments.next() {
        let (flag, inline) = match argument.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_owned(), Some(value.to_owned()))
            }
            _ => (argument.clone(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| arguments.next())
                .ok_or_else(|| format!("{flag} needs a value\n\n{USAGE}"))
        };
        let result = match flag.as_str() {
            "-h" | "--help" | "help" => return Outcome::ok(USAGE.to_owned()),
            "-V" | "--version" => {
                return Outcome::ok(format!("cargo-testimony {}\n", env!("CARGO_PKG_VERSION")));
            }
            "--recordings" => value().map(|value| options.recordings = value.into()),
            "--out" => value().map(|value| options.out = value.into()),
            "--openapi" => value().map(|value| options.openapi = Some(value.into())),
            "--title" => value().map(|value| options.title = Some(value)),
            "--base-url" => value().map(|value| options.base_url = Some(value)),
            "build" | "check" if command.is_none() => {
                command = Some(argument.clone());
                Ok(())
            }
            other if other.starts_with('-') => Err(format!("there's no option {other}\n\n{USAGE}")),
            other => Err(format!("there's no command {other}\n\n{USAGE}")),
        };
        if let Err(message) = result {
            return Outcome::error(message);
        }
    }

    match command.as_deref() {
        Some("build") => build(&options),
        Some("check") => check(&options),
        _ => Outcome {
            code: 2,
            output: USAGE.to_owned(),
        },
    }
}

/// Write the docs folder.
#[must_use]
pub fn build(options: &Options) -> Outcome {
    let snapshot = match current(options) {
        Ok(snapshot) => snapshot,
        Err(message) => return Outcome::error(message),
    };
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(&options.out)?;
        std::fs::write(options.out.join(SNAPSHOT), snapshot.to_json())?;
        std::fs::write(options.out.join(PAGE), snapshot.page())
    };
    if let Err(error) = write() {
        return Outcome::error(format!("can't write {}: {error}", options.out.display()));
    }

    let count = snapshot.examples.endpoints.len();
    let untested = snapshot
        .examples
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.examples.is_empty())
        .count();
    let mut output = format!(
        "Built the docs for {count} endpoint{} in {}",
        if count == 1 { "" } else { "s" },
        options.out.display()
    );
    if untested > 0 {
        let _ = write!(output, ", {untested} with no example yet");
    }
    output.push_str(".\n");
    Outcome::ok(output)
}

/// Compare the docs folder with what `build` would write now.
#[must_use]
pub fn check(options: &Options) -> Outcome {
    let built = match read_snapshot(&options.out) {
        Ok(Some(built)) => built,
        Ok(None) => {
            return Outcome {
                code: 1,
                output: format!(
                    "There are no docs in {} yet. Run `cargo testimony build` and commit the folder.\n",
                    options.out.display()
                ),
            };
        }
        Err(message) => return Outcome::error(message),
    };
    let options = Options {
        title: options.title.clone().or(Some(built.title.clone())),
        base_url: options.base_url.clone().or(Some(built.base_url.clone())),
        ..options.clone()
    };
    let now = match current(&options) {
        Ok(now) => now,
        Err(message) => return Outcome::error(message),
    };

    let mut reasons: Vec<String> = testimony::compare(&built.examples, &now.examples)
        .iter()
        .map(ToString::to_string)
        .collect();
    if built.title != now.title {
        reasons.push(format!("the title is now \"{}\"", now.title));
    }
    if built.base_url != now.base_url {
        reasons.push(format!("the base URL is now {}", now.base_url));
    }
    let page_path = options.out.join(PAGE);
    let page = std::fs::read_to_string(&page_path).ok();
    if reasons.is_empty() && built.to_json() != now.to_json() {
        reasons.push(format!("{SNAPSHOT} differs from the recordings"));
    }
    if page.is_none() {
        reasons.push(format!("{} is missing", page_path.display()));
    }

    if reasons.is_empty() {
        let mut output = String::new();
        if page.as_deref().map(lf) != Some(now.page()) {
            // GitHub Actions shows a line in this form as a warning on the run.
            let prefix = if std::env::var_os("GITHUB_ACTIONS").is_some() {
                "::warning::"
            } else {
                "warning: "
            };
            let _ = writeln!(
                output,
                "{prefix}{} doesn't match {SNAPSHOT}: it was edited by hand or built by another \
                 version of Testimony. The API it shows is the same. Run `cargo testimony build` \
                 to redraw it.",
                page_path.display()
            );
        }
        let _ = writeln!(
            output,
            "The docs in {} are up to date.",
            options.out.display()
        );
        return Outcome::ok(output);
    }
    let mut output = format!(
        "The docs in {} are out of date. Since they were built:\n\n",
        options.out.display()
    );
    for reason in &reasons {
        let _ = writeln!(output, "  - {reason}");
    }
    let _ = writeln!(
        output,
        "\nIf the API changed on purpose, run `cargo testimony build` and commit {}.",
        options.out.display()
    );
    Outcome { code: 1, output }
}

/// The docs `build` would write now.
fn current(options: &Options) -> Result<Snapshot, String> {
    let previous = read_snapshot(&options.out).ok().flatten();
    let examples = match Examples::load(&options.recordings) {
        Ok(examples) => examples,
        Err(testimony::LoadError::Io(_, error)) if error.kind() == io::ErrorKind::NotFound => {
            return Err(no_recordings(&options.recordings));
        }
        Err(error) => return Err(error.to_string()),
    };
    if examples.endpoints.is_empty() {
        return Err(no_recordings(&options.recordings));
    }
    let examples = match &options.openapi {
        Some(path) => examples.with_spec(&Spec::load(path).map_err(|error| error.to_string())?),
        None => examples,
    };
    let defaults = PageOptions::default();
    Ok(Snapshot {
        title: options
            .title
            .clone()
            .or_else(|| previous.as_ref().map(|previous| previous.title.clone()))
            .unwrap_or(defaults.title),
        base_url: options
            .base_url
            .clone()
            .or_else(|| previous.as_ref().map(|previous| previous.base_url.clone()))
            .unwrap_or(defaults.base_url),
        examples,
    })
}

fn no_recordings(directory: &Path) -> String {
    format!(
        "there are no recordings in {}. Run `TESTIMONY_RECORD=1 cargo test` first, or pass \
         --recordings with the folder your tests save to. Only requests to routes in the `api` \
         group that get a JSON or empty response are recorded, so an app with only web routes \
         has nothing to record.",
        directory.display()
    )
}

fn read_snapshot(out: &Path) -> Result<Option<Snapshot>, String> {
    let path = out.join(SNAPSHOT);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|error| {
            format!(
                "{} isn't a Testimony docs file: {error}. Delete it and run `cargo testimony build`.",
                path.display()
            )
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("can't read {}: {error}", path.display())),
    }
}

/// Git may check text files out with CRLF line endings; compare them as LF.
fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}
