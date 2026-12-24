//! `delune reports`: read the problem reports apps sent to your server, as an admin.
//!
//! It signs in with what the terminal client saved, so a script (or Claude) can use it once
//! someone has signed in there. `TestFlight` feedback has no log in it; `--near` with the
//! feedback's time finds the report the app sent for the same moment.

use std::fmt::Write as _;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use delune_core::api::{ApiError, ProblemReport, ReportCrashKind, ReportEventKind, ReportSummary, ReportTrigger};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;

use crate::cli::same_server;
use crate::connect::{self, Saved};

/// How far apart feedback and its report may be: the feedback's time is when it was sent, after
/// typing, and the report's is when the screenshot was taken.
const NEAR: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, clap::Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct Args {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub find: Find,
}

#[derive(Debug, Clone, clap::Subcommand)]
pub enum Command {
    /// One line for each report, newest first (the default).
    List(Find),
    /// One report in full.
    Show {
        /// Its id, from the list.
        id: String,
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Debug, Clone, Default, clap::Args)]
pub struct Find {
    /// Show, in full, the reports from within ten minutes of this time, nearest first. Like
    /// `2026-12-24T10:11:12Z` or `"2026-12-24 10:11"` (UTC).
    #[arg(long, value_name = "TIME", value_parser = parse_time)]
    pub near: Option<Timestamp>,
    /// Only from this build of the app.
    #[arg(long, value_name = "NUMBER")]
    pub build: Option<String>,
    #[command(flatten)]
    pub output: Output,
}

#[derive(Debug, Clone, Default, clap::Args)]
pub struct Output {
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
    /// The server, when it isn't the one the terminal client used last.
    #[arg(long, env = "DELUNE_SERVER")]
    pub server: Option<String>,
}

fn parse_time(text: &str) -> Result<Timestamp, String> {
    let text = text.trim();
    if let Ok(time) = text.parse::<Timestamp>() {
        return Ok(time);
    }
    if let Some(time) = text.parse::<i64>().ok().and_then(|s| Timestamp::from_second(s).ok()) {
        return Ok(time);
    }
    // As scripts/tf-feedback-fetch.sh prints it, in UTC.
    text.parse::<jiff::civil::DateTime>()
        .ok()
        .and_then(|t| t.to_zoned_datetime(TimeZone::UTC).ok())
        .map(|t| t.timestamp())
        .ok_or_else(|| "a time looks like 2026-12-24T10:11:12Z or \"2026-12-24 10:11\" (UTC)".to_owned())
}

/// Print what was asked for.
///
/// # Errors
///
/// When there's no server or sign-in to use, the server refuses, or nothing matches `--near`.
pub async fn run(args: Args) -> Result<()> {
    let find = match args.command {
        Some(Command::Show { id, output }) => {
            let server = Server::connect(output.server).await?;
            let report: ProblemReport = server.get(&format!("/{}", path_segment(&id))).await?;
            print!("{}", if output.json { json(&report)? } else { render(&report) });
            return Ok(());
        }
        Some(Command::List(find)) => find,
        None => args.find,
    };
    let server = Server::connect(find.output.server.clone()).await?;
    let mut found: Vec<ReportSummary> = server.get("").await?;
    if let Some(build) = &find.build {
        found.retain(|r| r.build == *build);
    }
    let Some(near) = find.near else {
        print!("{}", if find.output.json { json(&found)? } else { found.iter().map(line).collect() });
        return Ok(());
    };
    nearest(&mut found, near);
    if found.is_empty() {
        bail!(
            "No report within ten minutes of {near}{}.",
            find.build.map_or(String::new(), |b| format!(" from build {b}"))
        );
    }
    let mut full: Vec<ProblemReport> = Vec::new();
    for summary in &found {
        full.push(server.get(&format!("/{}", path_segment(&summary.id))).await?);
    }
    print!("{}", if find.output.json { json(&full)? } else { full.iter().map(render).collect::<Vec<_>>().join("\n") });
    Ok(())
}

/// Only what's within [`NEAR`] of `time`, nearest first.
fn nearest(reports: &mut Vec<ReportSummary>, time: Timestamp) {
    let apart = |r: &ReportSummary| i64::try_from(r.at).unwrap_or(i64::MAX).abs_diff(time.as_second());
    reports.retain(|r| apart(r) <= NEAR.as_secs());
    reports.sort_by_key(apart);
}

/// Report ids are letters, digits and dashes; anything else can't name one.
fn path_segment(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

fn json<T: serde::Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)? + "\n")
}

struct Server {
    base: String,
    http: Client,
}

impl Server {
    async fn connect(given: Option<String>) -> Result<Self> {
        let mut saved = Saved::load();
        let Some(given) = given.or_else(|| saved.server.clone()) else {
            bail!("No server yet. Run `delune tui <its address>` once and sign in as an admin.");
        };
        let base = if saved.server.as_deref() == Some(given.as_str()) {
            connect::settle(&given).await
        } else {
            connect::find(&given).await?
        };
        let base = base.trim_end_matches('/').to_owned();
        // A saved session only goes to the server that gave it.
        let known = same_server(saved.server.as_deref(), &base);
        let token = saved.token.take().filter(|_| known);
        let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let (http, fresh) =
            crate::auth::signed_in(&base, env("DELUNE_USERNAME"), env("DELUNE_PASSWORD"), token.as_deref()).await?;
        if fresh != token {
            saved.server = Some(base.clone());
            saved.token = fresh;
            if let Err(e) = saved.save() {
                eprintln!("Couldn't remember the sign-in for next time: {e}");
            }
        }
        Ok(Self { base, http })
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let url = format!("{}/api/v1/reports{path}", self.base);
        let response = self.http.get(url).send().await.context("can't reach the server")?;
        let status = response.status();
        if status.is_success() {
            return response.json().await.context("unexpected answer from the server");
        }
        match response.json::<ApiError>().await {
            Ok(error) => bail!(error.message),
            Err(_) if status == StatusCode::NOT_FOUND => bail!("This server is too old to keep problem reports."),
            Err(_) => bail!("The server answered {status}."),
        }
    }
}

fn time(ms: u64, format: &str) -> String {
    i64::try_from(ms)
        .ok()
        .and_then(|ms| Timestamp::from_millisecond(ms).ok())
        .map_or_else(|| "?".to_owned(), |t| t.to_zoned_datetime(TimeZone::UTC).strftime(format).to_string())
}

/// Printed text can't move the cursor or change colours.
fn safe(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

fn line(r: &ReportSummary) -> String {
    let mut line = format!(
        "{}  {}  build {}  {}  {}  {} errors",
        r.id,
        time(r.at.saturating_mul(1000), "%Y-%m-%dT%H:%M:%SZ"),
        r.build,
        r.from,
        r.screen.as_deref().unwrap_or("-"),
        r.errors
    );
    if let Some(crash) = r.crash {
        line.push_str(if crash == ReportCrashKind::Crash { ", crash" } else { ", hang" });
    }
    if let Some(note) = &r.note {
        let _ = write!(line, "  \"{}\"", note.chars().take(80).collect::<String>());
    }
    safe(&line) + "\n"
}

/// The whole report: what it is, then what the app and the server did, in one timeline.
fn render(r: &ProblemReport) -> String {
    let (report, app) = (&r.report, &r.report.app);
    let mut out = String::new();
    let mut row = |name: &str, value: &str| {
        let _ = writeln!(out, "{name:<9}{}", safe(value));
    };
    row("Report", &r.id);
    row("At", &time(report.at.saturating_mul(1000), "%Y-%m-%dT%H:%M:%SZ"));
    let how = if report.trigger == ReportTrigger::Screenshot { "screenshot" } else { "Report a problem" };
    row("From", &format!("{}, {how}", r.from));
    row("App", &format!("{} build {}, {}, {}", app.version, app.build, app.system, app.device));
    row("Server", &format!("{} {}", r.server_version, r.server_commit.as_deref().unwrap_or("(commit unknown)")));
    row("Screen", report.screen.as_deref().unwrap_or("-"));
    if let Some(note) = &report.note {
        row("Note", note);
    }
    if let Some(crash) = &report.crash {
        let kind = if crash.kind == ReportCrashKind::Crash { "Crash" } else { "Hang" };
        let at = time(crash.at.saturating_mul(1000), "%Y-%m-%dT%H:%M:%SZ");
        row(kind, &format!("build {}, reported {at}: {}", crash.build, crash.reason));
        if let Some(image) = &crash.image {
            row("Binary", image);
        }
        for frame in &crash.frames {
            row("", frame);
        }
    }
    let mut timeline: Vec<(u64, String)> = Vec::new();
    for e in &report.events {
        let what = match e.kind {
            ReportEventKind::Screen => "screen",
            ReportEventKind::Request => "",
            ReportEventKind::Error if e.name == "decoding" => "couldn't read the answer:",
            ReportEventKind::Error => "error shown at",
            ReportEventKind::Phase => "app",
        };
        let name = if e.name == "decoding" { "" } else { &e.name };
        let mut text: Vec<String> = [what, e.method.as_deref().unwrap_or(""), name].map(str::to_owned).to_vec();
        text.extend(e.status.map(|s| s.to_string()));
        text.extend(e.ms.map(|ms| format!("{ms} ms")));
        text.extend(e.code.clone());
        if e.kind == ReportEventKind::Request && e.status.is_none() && e.code.is_none() {
            text.push("no answer yet".into());
        }
        text.extend(e.count.map(|n| format!("x{n}")));
        text.retain(|t| !t.is_empty());
        timeline.push((e.at_ms, format!("app     {}", text.join(" "))));
    }
    for l in &r.server_log {
        let text = [l.level.as_str(), &l.place, l.text.trim()].into_iter().filter(|t| !t.is_empty());
        timeline.push((l.at_ms, format!("server  {}", text.collect::<Vec<_>>().join(" "))));
    }
    timeline.sort_by_key(|(at, _)| *at);
    out.push('\n');
    for (at, text) in timeline {
        let _ = writeln!(out, "{}  {}", time(at, "%H:%M:%S%.3f"), safe(&text));
    }
    out
}

#[cfg(test)]
mod tests {
    use delune_core::api::{NewReport, ReportApp, ReportEvent, ServerLogLine};

    use super::*;

    fn summary(id: &str, at: u64) -> ReportSummary {
        ReportSummary {
            id: id.into(),
            from: "sam".into(),
            at,
            trigger: ReportTrigger::Screenshot,
            version: "0.3.0".into(),
            build: "31".into(),
            screen: Some("downloads".into()),
            note: None,
            errors: 1,
            crash: None,
        }
    }

    #[test]
    fn times_read_the_ways_feedback_gives_them() {
        let want = "2026-12-24T10:11:00Z".parse::<Timestamp>().unwrap();
        for text in ["2026-12-24T10:11:00Z", "2026-12-24T03:11:00-07:00", "2026-12-24 10:11", "1798107060"] {
            assert_eq!(parse_time(text), Ok(want), "{text}");
        }
        assert!(parse_time("yesterday").is_err());
    }

    #[test]
    fn near_takes_ten_minutes_either_way_nearest_first() {
        let mut reports =
            vec![summary("late", 1601), summary("far", 900), summary("edge", 400), summary("closest", 1010)];
        nearest(&mut reports, Timestamp::from_second(1000).unwrap());
        assert_eq!(reports.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["closest", "far", "edge"]);
    }

    #[test]
    fn a_report_reads_as_one_timeline() {
        let event = |at_ms, kind, name: &str| ReportEvent {
            at_ms,
            kind,
            name: name.into(),
            method: None,
            status: None,
            ms: None,
            code: None,
            count: None,
        };
        let report = ProblemReport {
            id: "report-1".into(),
            from: "sam".into(),
            received_at: 1000,
            server_version: "0.3.0".into(),
            server_commit: None,
            report: NewReport {
                at: 1000,
                trigger: ReportTrigger::Button,
                app: ReportApp { version: "0.3.0".into(), build: "31".into(), ..ReportApp::default() },
                screen: Some("downloads".into()),
                note: Some("It\u{1b}[2J spins".into()),
                events: vec![
                    ReportEvent {
                        method: Some("GET".into()),
                        ms: Some(9000),
                        ..event(991_000, ReportEventKind::Request, "/hunts")
                    },
                    event(999_000, ReportEventKind::Error, "DownloadsView.swift:12"),
                ],
                crash: None,
            },
            server_log: vec![ServerLogLine {
                at_ms: 995_000,
                level: "warn".into(),
                place: "delune-server/src/hunts.rs:657".into(),
                text: "hunt found no complete copy id=…".into(),
            }],
        };
        let text = render(&report);
        assert!(!text.contains('\u{1b}'));
        let timeline: Vec<&str> = text.lines().skip_while(|l| !l.is_empty()).skip(1).collect();
        assert_eq!(
            timeline,
            [
                "00:16:31.000  app     GET /hunts 9000 ms no answer yet",
                "00:16:35.000  server  warn delune-server/src/hunts.rs:657 hunt found no complete copy id=…",
                "00:16:39.000  app     error shown at DownloadsView.swift:12",
            ]
        );
    }
}
