//! The last few minutes of the server's own log, kept in memory for problem reports.
//!
//! A line here is not the line in the journal: it keeps the fixed words of the message, where in the
//! code it was written, numbers and codes. Names, titles, folders, addresses and error texts are
//! left out (see [`crate::redact`]), so a report can be read by someone fixing delune.

use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::sync::{Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use delune_core::api::ServerLogLine;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::{FilterFn, LevelFilter, filter_fn};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

use crate::redact::{self, HIDDEN};

/// Lines kept: well over five minutes on a busy server, under a megabyte.
const KEPT: usize = 4000;
/// Lines one report takes at most.
const PER_REPORT: usize = 300;
/// The longest line kept, in characters.
const LONGEST: usize = 400;

/// The latest lines, oldest first.
#[derive(Debug)]
struct Ring(VecDeque<ServerLogLine>);

impl Ring {
    fn push(&mut self, mut line: ServerLogLine) {
        // Whatever a line is made of, the ring and the reports cut from it stay small.
        if line.text.len() > LONGEST {
            line.text = line.text.chars().take(LONGEST).collect();
        }
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back(line);
    }

    fn between(&self, from: u64, to: u64, at: u64) -> Vec<ServerLogLine> {
        let mut lines: Vec<ServerLogLine> = self.0.iter().filter(|l| (from..=to).contains(&l.at_ms)).cloned().collect();
        if lines.len() > PER_REPORT {
            lines.sort_by_key(|l| l.at_ms.abs_diff(at));
            lines.truncate(PER_REPORT);
        }
        lines.sort_by_key(|l| l.at_ms);
        lines
    }
}

// One for the process, like the tracing subscriber that fills it.
static RING: Mutex<Ring> = Mutex::new(Ring(VecDeque::new()));

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn push(line: ServerLogLine) {
    RING.lock().unwrap_or_else(PoisonError::into_inner).push(line);
}

/// The lines from `from` to `to` (Unix milliseconds), oldest first. When there are too many, the
/// ones nearest `at`.
pub(crate) fn between(from: u64, to: u64, at: u64) -> Vec<ServerLogLine> {
    RING.lock().unwrap_or_else(PoisonError::into_inner).between(from, to, at)
}

/// Collects log lines for reports; add it to the process's tracing subscriber.
#[derive(Debug)]
pub struct Collect;

/// [`Collect`] with what it listens to: delune's own lines from `info`, everyone else's from `warn`.
#[must_use]
pub fn layer<S>() -> tracing_subscriber::filter::Filtered<Collect, FilterFn, S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    let wanted: FilterFn = filter_fn(|m| {
        // Failed requests have a line of their own ([`requests`]) with more in it.
        !m.is_span()
            && !m.target().starts_with("tower_http::trace")
            && *m.level() <= if m.target().starts_with("delune") { Level::INFO } else { Level::WARN }
    });
    Collect.with_filter(wanted.with_max_level_hint(LevelFilter::INFO))
}

impl<S: Subscriber> Layer<S> for Collect {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let meta = event.metadata();
        let ours = meta.target().starts_with("delune");
        let mut line = Line { ours, audited: meta.target().ends_with("::audit"), ..Line::default() };
        event.record(&mut line);
        // delune's files, from the crate on; other crates' would start with someone's home folder.
        let file = meta.file().unwrap_or_default().rsplit_once("crates/").map(|(_, f)| f);
        push(ServerLogLine {
            at_ms: now_ms(),
            level: meta.level().as_str().to_ascii_lowercase(),
            place: match (ours, file, meta.line()) {
                (true, Some(file), Some(line)) => format!("{file}:{line}"),
                _ => meta.target().to_owned(),
            },
            text: format!("{}{}", line.message, line.fields),
        });
    }
}

/// Fields holding one of a fixed set of words.
const CODES: [&str; 9] = ["area", "code", "ended", "kind", "outcome", "source", "state", "status", "which"];
/// Fields holding an error, whose kind is worth knowing.
const ERRORS: [&str; 6] = ["error", "message", "problem", "reason", "undo", "why"];

/// One event, as it may be shown.
#[derive(Default)]
struct Line {
    ours: bool,
    /// Written by [`crate::audit`], which already leaves private values out.
    audited: bool,
    message: String,
    fields: String,
}

impl Line {
    fn field(&mut self, name: &str, value: &str) {
        let _ = write!(self.fields, " {name}={value}");
    }

    fn text(&mut self, name: &str, value: &str) {
        if name == "message" {
            self.message = if self.ours {
                // The words before a colon are the code's own; what follows was filled in
                // (`every_message_reads_without_its_values` checks).
                value.split(':').next().unwrap_or_default().trim_end().to_owned()
            } else {
                String::new()
            };
            if let Some(kind) = redact::error_kind(value) {
                self.field("error", &kind);
            }
            return;
        }
        let shown = if redact::secret_name(name) {
            None
        } else if ERRORS.contains(&name) {
            redact::error_kind(value)
        } else if CODES.contains(&name) {
            redact::code(value).map(str::to_owned)
        } else if self.audited && name == "changed" {
            Some(value.to_owned())
        } else {
            None
        };
        self.field(name, shown.as_deref().unwrap_or(HIDDEN));
    }

    fn number(&mut self, name: &str, value: impl fmt::Display) {
        if redact::secret_name(name) { self.field(name, HIDDEN) } else { self.field(name, &value.to_string()) }
    }
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.text(field.name(), &format!("{value:?}"));
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        self.text(field.name(), value);
    }
    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.text(field.name(), &value.to_string());
    }
    fn record_f64(&mut self, field: &Field, value: f64) {
        self.number(field.name(), value);
    }
    fn record_i64(&mut self, field: &Field, value: i64) {
        self.number(field.name(), value);
    }
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.number(field.name(), value);
    }
    fn record_bool(&mut self, field: &Field, value: bool) {
        self.number(field.name(), value);
    }
}

/// Pictures come by the dozen and health checks all day; only their failures are worth a line.
const QUIET: [&str; 5] = [
    "/api/v1/artwork/image",
    "/api/v1/avatars/{username}",
    "/api/v1/health",
    "/api/v1/library/cover/{id}",
    "/api/v1/soulseek/users/{username}/picture",
];

/// Middleware: one line for each request to the API, by its route and never its address.
pub(crate) async fn requests(request: Request, next: Next) -> Response {
    let route = match request.extensions().get::<MatchedPath>() {
        Some(route) => Some(route.as_str().to_owned()),
        // An app newer than this server asks for things it doesn't have. The web UI's files aren't the API.
        None => Some(request.uri().path()).filter(|p| p.starts_with("/api/")).map(redact::path),
    };
    // Anyone can send any word as a method; only the usual ones are kept.
    let method = match request.method().as_str() {
        known @ ("GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS") => known.to_owned(),
        _ => "OTHER".to_owned(),
    };
    let started = Instant::now();
    let response = next.run(request).await;
    let status = response.status();
    if let Some(route) = route
        && (status.is_client_error() || status.is_server_error() || !QUIET.contains(&route.as_str()))
        // The app's question whether this server keeps reports: the refusal is the answer.
        && !(status.is_client_error() && route == "/api/v1/reports/{id}")
    {
        push(ServerLogLine {
            at_ms: now_ms(),
            level: if status.is_server_error() {
                "error"
            } else if status.is_client_error() {
                "warn"
            } else {
                "info"
            }
            .to_owned(),
            place: String::new(),
            text: format!(
                "{method} {} {} {} ms",
                route.trim_start_matches("/api/v1"),
                status.as_u16(),
                started.elapsed().as_millis()
            ),
        });
    }
    response
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;

    /// What this test logged: the ring is shared by every test in the process.
    fn logged(marker: u64, log: impl FnOnce()) -> Vec<ServerLogLine> {
        tracing::subscriber::with_default(tracing_subscriber::registry().with(layer()), log);
        let marker = format!("marker={marker}");
        between(0, u64::MAX, now_ms()).into_iter().filter(|l| l.text.contains(&marker)).collect()
    }

    #[test]
    fn lines_keep_codes_and_numbers_and_nothing_private() {
        let error = std::io::Error::other(
            "http://nd.example:4533/rest?u=sam&t=s3cr3t Paper Lanterns: Connection refused (os error 111)",
        );
        let lines = logged(7301, || {
            tracing::warn!(
                marker = 7301_u64, files = 12_usize, token = 48_151_623_u64, username = "sam", %error, code = "no-folder",
                outcome = "Paper Lanterns", folder = "/music/Sam/Paper Lanterns", api_key = "s3cr3t",
                "looking for an album: {}", "Paper Lanterns"
            );
            tracing::debug!(marker = 7301_u64, "too quiet to keep");
        });
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line.level, "warn");
        assert!(line.place.starts_with("delune-server/src/server_log.rs:"), "{}", line.place);
        for kept in ["looking for an album", "files=12", "connection refused, os error 111", "code=no-folder"] {
            assert!(line.text.contains(kept), "{kept} in {}", line.text);
        }
        let text = line.text.to_lowercase();
        for private in ["sam", "paper", "lanterns", "s3cr3t", "nd.example", "/music", "48151623"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
    }

    #[test]
    fn other_crates_say_only_that_something_happened() {
        let lines = logged(7302, || {
            tracing::warn!(target: "hyper::client", marker = 7302_u64, "can't reach music.example.com");
            tracing::info!(target: "hyper::client", marker = 7302_u64, "chatter");
        });
        assert_eq!(lines.len(), 1);
        assert_eq!((lines[0].place.as_str(), lines[0].text.as_str()), ("hyper::client", " marker=7302"));
    }

    #[tokio::test]
    async fn a_made_up_method_leaves_no_trace_of_itself() {
        use tower::ServiceExt as _;
        let app = axum::Router::new().layer(axum::middleware::from_fn(requests));
        let method = format!("SECRET-{}", "A".repeat(50_000));
        let request =
            Request::builder().method(method.as_str()).uri("/api/v1/zz-made-up").body(axum::body::Body::empty());
        app.oneshot(request.unwrap()).await.unwrap();
        let lines = between(0, u64::MAX, now_ms());
        let ours: Vec<_> = lines.iter().filter(|l| l.text.starts_with("OTHER ")).collect();
        assert_eq!(ours.len(), 1, "{lines:?}");
        assert!(!lines.iter().any(|l| l.text.contains("SECRET")));
    }

    #[test]
    fn a_long_line_is_cut() {
        let mut ring = Ring(VecDeque::new());
        ring.push(ServerLogLine { at_ms: 1, level: "info".into(), place: String::new(), text: "é".repeat(10_000) });
        assert_eq!(ring.0[0].text.chars().count(), LONGEST);
    }

    #[test]
    fn the_ring_stays_its_size_and_a_report_takes_the_nearest() {
        let line = |at_ms| ServerLogLine { at_ms, level: "info".into(), place: String::new(), text: String::new() };
        let mut ring = Ring(VecDeque::new());
        for at in 1..=400 {
            ring.push(line(at));
        }
        let near = ring.between(1, 400, 400);
        assert_eq!((near.len(), near[0].at_ms, near[PER_REPORT - 1].at_ms), (PER_REPORT, 101, 400));
        for at in 0..KEPT as u64 {
            ring.push(line(1000 + at));
        }
        assert_eq!(ring.0.len(), KEPT);
        assert!(ring.between(1, 400, 400).is_empty(), "the oldest went");
    }

    /// A value formatted into the message itself would get past the rules above, unless a colon
    /// comes first. Values belong in fields.
    #[test]
    fn every_message_reads_without_its_values() {
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        // Filled in from fixed words in the code.
        const FINE: [&str; 2] = ["Navidrome refused to {doing}", "couldn't read {name}_FILE"];
        let mut files = Vec::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".."), &mut files);
        let (mut seen, mut leaks) = (0, Vec::new());
        for file in files.iter().filter(|f| f.components().any(|c| c.as_os_str() == "src")) {
            let text = std::fs::read_to_string(file).unwrap();
            for level in ["info!(", "warn!(", "error!("] {
                for (at, _) in text.match_indices(&format!("tracing::{level}")) {
                    let call = &text[at..];
                    // The message is the call's last string that isn't a value: check each one.
                    let call = &call[..call.find(");").unwrap_or(call.len())];
                    seen += 1;
                    for string in call.split('"').skip(1).step_by(2) {
                        let filled = string.find('{').is_some_and(|b| string.find(':').is_none_or(|c| b < c));
                        if filled && !FINE.contains(&string) {
                            leaks.push(format!("{}: {string}", file.display()));
                        }
                    }
                }
            }
        }
        assert!(seen > 100, "found the log lines: {seen}");
        assert_eq!(leaks, Vec::<String>::new());
    }
}
