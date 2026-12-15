//! `delune doctor`: check an install from the outside, without the server running.
//!
//! Each check prints one line. Anything that would stop delune working is a
//! failure and makes the command exit 1. `--bundle` writes the same report plus
//! redacted settings, for attaching to a bug report.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use delune_server::diagnostics::{free_space, human_bytes};

const GB: u64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug)]
pub struct Line {
    pub state: State,
    pub what: &'static str,
    pub detail: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub lines: Vec<Line>,
}

impl Report {
    fn push(&mut self, state: State, what: &'static str, detail: impl Into<String>) {
        self.lines.push(Line { state, what, detail: detail.into() });
    }

    #[must_use]
    pub fn failed(&self) -> bool {
        self.lines.iter().any(|l| l.state == State::Fail)
    }

    #[must_use]
    pub fn render(&self) -> String {
        let mut out =
            format!("delune {} on {} {}\n\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
        for line in &self.lines {
            let mark = match line.state {
                State::Ok => "ok  ",
                State::Warn => "warn",
                State::Fail => "FAIL",
            };
            let _ = writeln!(out, "  {mark}  {:<14} {}", line.what, line.detail);
        }
        let _ = writeln!(
            out,
            "\n{}",
            if self.failed() { "Something needs fixing before delune works properly." } else { "All good." }
        );
        out
    }
}

/// What doctor looks at. `config` is `Err` when the settings themselves are broken.
pub struct Inputs {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    pub config: Result<delune_server::ServerConfig, String>,
}

pub async fn run(inputs: Inputs) -> Report {
    let mut report = Report::default();
    match &inputs.config {
        Ok(_) => report.push(State::Ok, "Settings", "environment and config.toml read fine"),
        Err(e) => report.push(State::Fail, "Settings", e.clone()),
    }
    data_folder(&mut report, &inputs.data_dir);
    let config = inputs.config.as_ref().ok();
    music_folder(&mut report, config.and_then(|c| c.library.library_dir.as_deref()));
    server(&mut report, inputs.bind);
    if let Some((url, creds)) = config.and_then(|c| c.navidrome.as_ref()) {
        navidrome(&mut report, url, creds.clone()).await;
    } else if config.is_some() {
        report.push(State::Warn, "Navidrome", "not connected; imports won't trigger a rescan");
    }
    if config.is_some_and(|c| c.soulseek.is_some()) {
        soulseek(&mut report).await;
    } else if config.is_some() {
        report.push(State::Warn, "Soulseek", "no account; search is off");
    }
    report
}

fn space(report: &mut Report, what: &'static str, path: &Path, prefix: &str) {
    match free_space(path) {
        Some(free) if free < 2 * GB => {
            report.push(State::Fail, what, format!("{prefix}only {} free", human_bytes(free)));
        }
        Some(free) if free < 10 * GB => report.push(State::Warn, what, format!("{prefix}{} free", human_bytes(free))),
        Some(free) => report.push(State::Ok, what, format!("{prefix}{} free", human_bytes(free))),
        None => report.push(State::Ok, what, prefix.trim_end_matches(", ").to_owned()),
    }
}

fn data_folder(report: &mut Report, dir: &Path) {
    let shown = dir.display();
    if !dir.is_dir() {
        // `serve` creates it, so a fresh install is fine; the parent must be writable.
        report.push(State::Warn, "Data folder", format!("{shown} doesn't exist yet; delune creates it on first start"));
        return;
    }
    if let Err(e) = crate::writable(dir) {
        report.push(State::Fail, "Data folder", format!("{shown} isn't writable: {e}"));
        return;
    }
    space(report, "Data folder", dir, &format!("{shown}, "));
    if dir.join("delune.db").is_file() {
        match delune_server::store::quick_check(dir) {
            Ok(()) => report.push(State::Ok, "Database", "intact"),
            Err(e) => report.push(State::Fail, "Database", e),
        }
    }
}

fn music_folder(report: &mut Report, dir: Option<&Path>) {
    let Some(dir) = dir else {
        report.push(State::Warn, "Music folder", "not set; imports have nowhere to go");
        return;
    };
    let shown = dir.display();
    if !dir.is_dir() {
        report.push(State::Fail, "Music folder", format!("{shown} doesn't exist"));
        return;
    }
    if let Err(e) = crate::writable(dir) {
        report.push(State::Fail, "Music folder", format!("{shown} isn't writable: {e}"));
        return;
    }
    // An empty music folder usually means the wrong volume was mounted.
    if std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none()) {
        report.push(State::Warn, "Music folder", format!("{shown} is empty; is it the folder Navidrome scans?"));
        return;
    }
    space(report, "Music folder", dir, &format!("{shown}, "));
}

fn server(report: &mut Report, bind: SocketAddr) {
    if crate::healthy(bind) {
        report.push(State::Ok, "Server", format!("running on port {}", bind.port()));
        return;
    }
    match std::net::TcpListener::bind(bind) {
        Ok(_) => report.push(State::Warn, "Server", format!("not running; port {} is free for it", bind.port())),
        Err(e) => report.push(
            State::Fail,
            "Server",
            format!("not answering, and port {} is taken ({e}); something else may be using it", bind.port()),
        ),
    }
}

async fn navidrome(report: &mut Report, url: &str, creds: delune_navidrome::Credentials) {
    let client = match delune_navidrome::Client::new(url, creds) {
        Ok(client) => client,
        Err(e) => return report.push(State::Fail, "Navidrome", e.to_string()),
    };
    match tokio::time::timeout(Duration::from_secs(15), client.ping()).await {
        Ok(Ok(info)) => report.push(
            State::Ok,
            "Navidrome",
            format!("{url} answers{}", info.server_version.map(|v| format!(", version {v}")).unwrap_or_default()),
        ),
        Ok(Err(e)) if e.is_bad_credentials() => {
            report.push(State::Fail, "Navidrome", format!("{url} rejected the username or password"));
        }
        Ok(Err(e)) => report.push(State::Fail, "Navidrome", format!("{url}: {e}")),
        Err(_) => report.push(State::Fail, "Navidrome", format!("{url} didn't answer within 15s")),
    }
}

/// Only checks the Soulseek server can be reached: signing in from here would kick
/// the running server's session off.
async fn soulseek(report: &mut Report) {
    let host = delune_soulseek::DEFAULT_SERVER;
    match tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect(host)).await {
        Ok(Ok(_)) => report.push(State::Ok, "Soulseek", format!("{host} is reachable")),
        Ok(Err(e)) => report.push(State::Fail, "Soulseek", format!("can't reach {host}: {e}")),
        Err(_) => report.push(State::Fail, "Soulseek", format!("{host} didn't answer within 10s")),
    }
}

/// Environment variable names whose values are secrets.
fn secret_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    ["PASSWORD", "TOKEN", "SECRET", "KEY", "INVITE", "CREDENTIAL"].iter().any(|s| name.contains(s))
}

fn redact_value(name: &str, value: &str) -> String {
    // A URL with `user:pass@` in it is a secret too.
    if secret_name(name) || value.contains('@') { "(set, hidden)".to_owned() } else { value.to_owned() }
}

/// The config file with every secret value hidden. Line by line, so a file that
/// doesn't parse still shows what's in it, minus the secrets.
fn redact_config(text: &str) -> String {
    text.lines()
        .map(|line| match line.split_once('=') {
            Some((key, value)) if secret_name(key.trim()) || value.contains('@') => {
                format!("{key}= \"(hidden)\"")
            }
            _ => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The report plus settings (secrets hidden) and what's in the data folder.
pub fn bundle(report: &Report, data_dir: &Path) -> String {
    let mut out = report.render();
    out.push_str("\nEnvironment\n");
    let mut vars: Vec<(String, String)> = std::env::vars().filter(|(name, _)| name.starts_with("DELUNE_")).collect();
    vars.sort();
    for (name, value) in vars {
        let _ = writeln!(out, "  {name}={}", redact_value(&name, &value));
    }
    out.push_str("\nconfig.toml\n");
    match std::fs::read_to_string(data_dir.join("config.toml")) {
        Ok(text) => {
            for line in redact_config(&text).lines() {
                let _ = writeln!(out, "  {line}");
            }
        }
        Err(e) => {
            let _ = writeln!(out, "  (not read: {e})");
        }
    }
    let _ = writeln!(out, "\nData folder ({})", data_dir.display());
    match std::fs::read_dir(data_dir) {
        Ok(entries) => {
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| {
                    let size = e.metadata().ok().filter(std::fs::Metadata::is_file).map(|m| human_bytes(m.len()));
                    let name = e.file_name().to_string_lossy().into_owned();
                    size.map_or_else(|| format!("{name}/"), |size| format!("{name}  {size}"))
                })
                .collect();
            names.sort();
            for name in names {
                let _ = writeln!(out, "  {name}");
            }
        }
        Err(e) => {
            let _ = writeln!(out, "  (not read: {e})");
        }
    }
    out
}

/// Write the bundle where only its owner can read it; `-` prints it instead.
pub fn write_bundle(text: &str, dest: &Path) -> std::io::Result<()> {
    if dest == Path::new("-") {
        print!("{text}");
        return Ok(());
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(dest)?, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_never_show_secrets() {
        let config = "library_dir = \"/music\"\n[soulseek]\nusername = \"moon\"\npassword = \"hunter2\"\n\
                      [navidrome]\nurl = \"http://me:pw@nd:4533\"\napi_key=abc";
        let redacted = redact_config(config);
        assert!(
            !redacted.contains("hunter2") && !redacted.contains("me:pw") && !redacted.contains("abc"),
            "{redacted}"
        );
        assert!(redacted.contains("username = \"moon\"") && redacted.contains("/music"), "{redacted}");

        assert_eq!(redact_value("DELUNE_SLSK_PASSWORD", "hunter2"), "(set, hidden)");
        assert_eq!(redact_value("DELUNE_PUSH_RELAY_INVITE", "x"), "(set, hidden)");
        assert_eq!(redact_value("DELUNE_NAVIDROME_URL", "http://a:b@nd"), "(set, hidden)");
        assert_eq!(redact_value("DELUNE_BIND", "0.0.0.0:7474"), "0.0.0.0:7474");
    }

    #[cfg(unix)]
    #[test]
    fn bundles_are_private_files() {
        use std::os::unix::fs::PermissionsExt as _;
        let path = std::env::temp_dir().join(format!("delune-bundle-{}.txt", std::process::id()));
        write_bundle("report", &path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_file(&path).unwrap();
    }

    #[tokio::test]
    async fn broken_settings_and_missing_music_fail() {
        let data = std::env::temp_dir().join(format!("delune-doctor-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let mut config = delune_server::ServerConfig { data_dir: data.clone(), ..Default::default() };
        config.library.library_dir = Some("/definitely/not/here".into());
        let report =
            run(Inputs { bind: "127.0.0.1:9".parse().unwrap(), data_dir: data.clone(), config: Ok(config) }).await;
        let music = report.lines.iter().find(|l| l.what == "Music folder").unwrap();
        assert_eq!(music.state, State::Fail);
        assert!(report.failed());

        let report = run(Inputs {
            bind: "127.0.0.1:9".parse().unwrap(),
            data_dir: data.clone(),
            config: Err("DELUNE_NAMING_TEMPLATE is invalid".into()),
        })
        .await;
        assert_eq!(report.lines[0].state, State::Fail);
        assert!(report.render().contains("FAIL  Settings"));
        std::fs::remove_dir_all(&data).unwrap();
    }
}
