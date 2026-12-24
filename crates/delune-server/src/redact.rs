//! What may leave a log line or a settings file for someone else to read.
//!
//! Everything here keeps a short list of things known to be harmless (route patterns, codes,
//! kinds of error) and drops the rest, so a new log line or field can't leak by being forgotten.

use std::collections::HashSet;
use std::sync::OnceLock;

use utoipa::OpenApi;

/// Shown for a value that was left out.
pub const HIDDEN: &str = "…";

/// Setting and field names whose values are secrets.
#[must_use]
pub fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["PASSWORD", "TOKEN", "SECRET", "KEY", "INVITE", "CREDENTIAL"].iter().any(|s| name.contains(s))
}

struct Routes {
    /// Every route split at its slashes, without `/api/v1`.
    patterns: Vec<Vec<String>>,
    /// The fixed words in them.
    words: HashSet<String>,
}

fn routes() -> &'static Routes {
    static ROUTES: OnceLock<Routes> = OnceLock::new();
    ROUTES.get_or_init(|| {
        let doc = crate::openapi::ApiDoc::openapi();
        let patterns: Vec<Vec<String>> = doc
            .paths
            .paths
            .keys()
            .map(|p| p.trim_start_matches("/api/v1").split('/').skip(1).map(str::to_owned).collect())
            .collect();
        let words = patterns.iter().flatten().filter(|s| !s.starts_with('{')).cloned().collect();
        Routes { patterns, words }
    })
}

/// A path as the route it belongs to: `/api/v1/soulseek/users/sam?x=y` is `/soulseek/users/{username}`.
/// In a path no route has, every part that isn't a word from the API reads `*`.
#[must_use]
pub fn path(raw: &str) -> String {
    let raw = raw.split(['?', '#']).next().unwrap_or_default().trim_start_matches("/api/v1");
    let parts: Vec<&str> = raw.split('/').skip(1).take(12).collect();
    let routes = routes();
    let best = routes
        .patterns
        .iter()
        .filter(|p| p.len() == parts.len())
        .filter(|p| p.iter().zip(&parts).all(|(want, got)| want.starts_with('{') || want == got))
        .min_by_key(|p| p.iter().filter(|s| s.starts_with('{')).count());
    let shown: Vec<&str> = match best {
        Some(pattern) => pattern.iter().map(String::as_str).collect(),
        None => parts.iter().map(|p| if routes.words.contains(*p) { *p } else { "*" }).collect(),
    };
    format!("/{}", shown.join("/"))
}

/// `text` if it's one short word such as `offline`, `Some(Done)` or `DownloadJob.files`: no spaces,
/// quotes or slashes, so no title, address or sentence gets through.
#[must_use]
pub fn code(text: &str) -> Option<&str> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '(' | ')');
    (!text.is_empty() && text.len() <= 64 && text.chars().all(ok)).then_some(text)
}

/// The kinds of failure worth naming, looked for in an error's text.
const KINDS: [&str; 24] = [
    "timed out",
    "didn't answer in time",
    "operation timeout",
    "connection refused",
    "connection reset",
    "connection closed",
    "broken pipe",
    "dns error",
    "certificate",
    "permission denied",
    "no such file",
    "file exists",
    "directory not empty",
    "no space left",
    "read-only file system",
    "too many open files",
    "cross-device link",
    "database is locked",
    "disk i/o error",
    "constraint failed",
    "error decoding response body",
    "missing field",
    "invalid type",
    "unexpected end",
];

/// What kind of error a message is about, without its words: `connection refused, os error 111`.
#[must_use]
pub fn error_kind(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    let mut found: Vec<String> = KINDS.iter().filter(|k| text.contains(*k)).map(|k| (*k).to_owned()).collect();
    for (before, digits) in [("os error ", 1..=5), ("status client error (", 3..=3), ("status server error (", 3..=3)] {
        let number: String = text
            .split_once(before)
            .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
            .unwrap_or_default();
        if digits.contains(&number.len()) {
            found.push(format!("{} {number}", if before == "os error " { "os error" } else { "status" }));
        }
    }
    (!found.is_empty()).then(|| found.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_become_their_routes() {
        for (raw, want) in [
            ("/api/v1/downloads", "/downloads"),
            ("/downloads/job-17/review", "/downloads/{id}/review"),
            ("/downloads/*/review", "/downloads/{id}/review"),
            ("/api/v1/soulseek/users/moonlit", "/soulseek/users/{username}"),
            // A fixed route wins over one that takes anything there.
            ("/soulseek/uploads/clear", "/soulseek/uploads/clear"),
            ("/search?q=paper+lanterns", "/search"),
            // A route this server doesn't have: its own words stay, the rest goes.
            ("/downloads/job-17/paper-lanterns", "/downloads/*/*"),
            ("https://music.example.com/x", "/*/*/*"),
            ("", "/"),
        ] {
            assert_eq!(path(raw), want, "{raw}");
        }
    }

    #[test]
    fn codes_are_one_word() {
        assert_eq!(code("too-many-hunts"), Some("too-many-hunts"));
        assert_eq!(code("Some(Done)"), Some("Some(Done)"));
        for text in ["", "Paper Lanterns", "/music/Sam", "\"x\"", &"a".repeat(65)] {
            assert_eq!(code(text), None, "{text}");
        }
    }

    #[test]
    fn errors_keep_their_kind_and_lose_their_words() {
        let error = "error sending request for url (http://nd.example:4533/rest?u=sam&t=abc): tcp connect error: \
                     Connection refused (os error 111)";
        assert_eq!(error_kind(error).as_deref(), Some("connection refused, os error 111"));
        let error = "HTTP status client error (429 Too Many Requests) for url (https://api.example/Paper%20Lanterns)";
        assert_eq!(error_kind(error).as_deref(), Some("status 429"));
        assert_eq!(error_kind("Sam's Paper Lanterns isn't there"), None);
    }
}
