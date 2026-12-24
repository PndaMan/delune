//! `delune` — one binary for the server and the terminal client.
//!
//! ```text
//! delune                       # the terminal client, against the server you used last
//! delune tui myserver          # the terminal client, against that server
//! delune serve                 # run the server next to Navidrome
//! ```

use std::net::SocketAddr;

use anyhow::Result;
use clap::{Parser, Subcommand};

mod alive;
mod doctor;
mod setup;

#[derive(Debug, Parser)]
#[command(name = "delune", version, about, long_about = None)]
struct Cli {
    /// Without a command, delune opens the terminal client.
    #[command(subcommand)]
    command: Option<Command>,
}

// Parsed once at startup, so the size difference between variants doesn't matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
enum Command {
    /// Run the delune server (API, web UI, Soulseek client).
    Serve(ServeArgs),
    /// Set delune up: a guided wizard for folders, Navidrome, Soulseek and a service.
    Setup {
        /// Where delune keeps its data (asked for too).
        #[arg(long, env = "DELUNE_DATA_DIR")]
        data_dir: Option<std::path::PathBuf>,
    },
    /// Run a push relay: lets delune servers without the iPhone app's APNs key send to the
    /// app through this one. Needs the same `DELUNE_APNS_*` key settings as a server.
    Relay {
        /// Address to listen on. Put HTTPS in front of it.
        #[arg(long, env = "DELUNE_RELAY_BIND", default_value = "0.0.0.0:7475")]
        bind: SocketAddr,
        /// Where the relay keeps the servers that registered.
        #[arg(long, env = "DELUNE_DATA_DIR", default_value = "delune-relay")]
        data_dir: std::path::PathBuf,
    },
    /// Open the terminal client (the default). `delune-tui` is the same program.
    Tui(delune_tui::cli::Args),
    /// Read the problem reports the iPhone app sent to your server (admins). Uses the
    /// terminal client's sign-in.
    Reports(delune_tui::reports::Args),
    /// Exit 0 when the server on this machine answers, 1 when it doesn't. For
    /// container health checks and service monitors.
    Healthcheck {
        /// The address the server listens on.
        #[arg(long, env = "DELUNE_BIND", default_value = "0.0.0.0:7474")]
        bind: SocketAddr,
    },
    /// Check this install (folders, disk space, database, Navidrome, Soulseek) without
    /// needing the server running. Exits 1 when something needs fixing.
    Doctor {
        #[command(flatten)]
        serve: ServeArgs,
        /// Also write a report to attach to a bug report, secrets hidden (`-` prints it).
        #[arg(long, value_name = "FILE")]
        bundle: Option<std::path::PathBuf>,
    },
    /// Copy delune's data (a consistent database copy, settings, profile pictures)
    /// into a folder, while the server runs. For backups.
    Snapshot {
        /// Where delune keeps its data.
        #[arg(long, env = "DELUNE_DATA_DIR", default_value = "delune-data")]
        data_dir: std::path::PathBuf,
        /// The folder to write. An earlier snapshot there is replaced; anything else is refused.
        dest: std::path::PathBuf,
    },
}

#[derive(Debug, clap::Args)]
struct ServeArgs {
    /// Address to listen on.
    #[arg(long, env = "DELUNE_BIND", default_value = "0.0.0.0:7474")]
    bind: SocketAddr,
    /// Where delune keeps staged downloads and its own data.
    #[arg(long, env = "DELUNE_DATA_DIR", default_value = "delune-data")]
    data_dir: std::path::PathBuf,
    /// Where people reach delune from anywhere, like `https://delune.tail1234.ts.net`.
    /// Phones pair with this address.
    #[arg(long, env = "DELUNE_PUBLIC_URL")]
    public_url: Option<String>,
    #[command(flatten)]
    soulseek: SoulseekArgs,
    #[command(flatten)]
    library: LibraryArgs,
    #[command(flatten)]
    navidrome: NavidromeArgs,
}

impl ServeArgs {
    /// Flags and environment variables win; the config file fills in the rest.
    fn resolve(self) -> Result<(SocketAddr, delune_server::ServerConfig)> {
        let Self { bind, data_dir, public_url, mut soulseek, mut library, mut navidrome } = self;
        let locked = delune_server::setup::Locked {
            library: library.library_dir.is_some(),
            soulseek: soulseek.slsk_username.is_some(),
            navidrome: navidrome.navidrome_url.is_some(),
        };
        let file_path = delune_server::setup::FileConfig::path(&data_dir);
        let file = delune_server::setup::FileConfig::load(&file_path).map_err(anyhow::Error::msg)?;
        if !locked.library {
            library.library_dir = file.library_dir;
        }
        if let (false, Some(file)) = (locked.soulseek, file.soulseek) {
            soulseek.slsk_username = Some(file.username);
            soulseek.slsk_password = Some(file.password);
            if let Some(port) = file.port {
                soulseek.slsk_port = port;
            }
        }
        if let (false, Some(file)) = (locked.navidrome, file.navidrome) {
            navidrome.navidrome_url = Some(file.url);
            navidrome.navidrome_username = Some(file.username);
            navidrome.navidrome_password = Some(file.password);
        }
        let template = delune_library::Template::parse(&library.naming_template)
            .map_err(|e| anyhow::anyhow!("DELUNE_NAMING_TEMPLATE is invalid: {e}"))?;
        let navidrome = match (navidrome.navidrome_url, navidrome.navidrome_username, navidrome.navidrome_password) {
            (Some(url), Some(username), Some(password)) => {
                Some((url, delune_navidrome::Credentials { username, password }))
            }
            _ => None,
        };
        let public_url = public_url.map(|url| check_public_url(&url)).transpose()?;
        let config = delune_server::ServerConfig {
            soulseek: soulseek.into_config(),
            data_dir,
            library: delune_server::review::LibrarySettings {
                library_dir: library.library_dir,
                template,
                options: delune_library::NamingOptions::default(),
            },
            navidrome,
            locked,
            public_url,
        };
        Ok((bind, config))
    }
}

/// `https://host[:port]`, without a trailing slash. Anything else would end up in
/// pairing links phones follow.
fn check_public_url(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(host) if !host.is_empty() && !host.contains(['/', '@', '?', '#', ' ']) => Ok(url.to_owned()),
        _ => anyhow::bail!("DELUNE_PUBLIC_URL must be just an address like https://delune.example.ts.net, not {url:?}"),
    }
}

// Field names become the `--slsk-*` flags, so the shared prefix is the point.
#[allow(clippy::struct_field_names)]
#[derive(Debug, clap::Args)]
struct SoulseekArgs {
    /// Soulseek account name. Search is disabled without one.
    #[arg(long, env = "DELUNE_SLSK_USERNAME", requires = "slsk_password")]
    slsk_username: Option<String>,
    /// Soulseek account password.
    #[arg(long, env = "DELUNE_SLSK_PASSWORD", hide_env_values = true, requires = "slsk_username")]
    slsk_password: Option<String>,
    /// Port other Soulseek users connect to. Forward it on your router for more
    /// and faster results.
    #[arg(long, env = "DELUNE_SLSK_PORT", default_value_t = 2234)]
    slsk_port: u16,
}

impl SoulseekArgs {
    fn into_config(self) -> Option<delune_soulseek::Config> {
        let (Some(username), Some(password)) = (self.slsk_username, self.slsk_password) else { return None };
        let mut config = delune_soulseek::Config::new(username, password);
        config.listen_port = Some(self.slsk_port);
        Some(config)
    }
}

#[derive(Debug, clap::Args)]
struct LibraryArgs {
    /// Your music folder (the one Navidrome scans). Approved imports are moved here.
    #[arg(long, env = "DELUNE_LIBRARY_DIR")]
    library_dir: Option<std::path::PathBuf>,
    /// How imported files are named, until naming is saved from the Settings page
    /// (which can also match an existing library).
    #[arg(long, env = "DELUNE_NAMING_TEMPLATE", default_value = delune_server::review::DEFAULT_TEMPLATE)]
    naming_template: String,
}

// Field names become the `--navidrome-*` flags.
#[allow(clippy::struct_field_names)]
#[derive(Debug, clap::Args)]
#[group(requires_all = ["navidrome_url", "navidrome_username", "navidrome_password"], multiple = true)]
struct NavidromeArgs {
    /// Navidrome's address, such as `http://localhost:4533`. Enables library checks and rescans.
    #[arg(long, env = "DELUNE_NAVIDROME_URL")]
    navidrome_url: Option<String>,
    /// A Navidrome admin account (rescans need admin rights).
    #[arg(long, env = "DELUNE_NAVIDROME_USERNAME")]
    navidrome_username: Option<String>,
    #[arg(long, env = "DELUNE_NAVIDROME_PASSWORD", hide_env_values = true)]
    navidrome_password: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let command = cli.command.unwrap_or_else(|| {
        Command::Tui(delune_tui::cli::Args {
            server: env("DELUNE_SERVER"),
            username: env("DELUNE_USERNAME"),
            password: env("DELUNE_PASSWORD"),
            forget: false,
        })
    });
    match command {
        Command::Serve(args) => {
            init_logging();
            preflight(&args.data_dir)?;
            let (bind, config) = args.resolve()?;
            if let Some(dir) = &config.library.library_dir {
                check_library_dir(dir)?;
            }
            alive::start();
            alive::notify("READY=1");
            delune_server::serve(bind, config)
                .await
                .map_err(|e| anyhow::anyhow!("couldn't start the server on {bind}: {e}. Is another delune (or something else) using that port? Change it with DELUNE_BIND."))?;
        }
        Command::Doctor { serve, bundle } => {
            let (bind, data_dir) = (serve.bind, serve.data_dir.clone());
            let config = serve.resolve().map(|(_, config)| config).map_err(|e| e.to_string());
            let report = doctor::run(doctor::Inputs { bind, data_dir: data_dir.clone(), config }).await;
            if bundle.as_deref() != Some(std::path::Path::new("-")) {
                print!("{}", report.render());
            }
            if let Some(dest) = bundle {
                doctor::write_bundle(&doctor::bundle(&report, &data_dir), &dest)
                    .map_err(|e| anyhow::anyhow!("couldn't write {}: {e}", dest.display()))?;
                if dest != std::path::Path::new("-") {
                    println!("Report saved to {}. Passwords and tokens are left out.", dest.display());
                }
            }
            std::process::exit(i32::from(report.failed()));
        }
        Command::Snapshot { data_dir, dest } => {
            delune_server::store::snapshot(&data_dir, &dest).map_err(anyhow::Error::msg)?;
        }
        Command::Setup { data_dir } => setup::run(data_dir)?,
        Command::Relay { bind, data_dir } => {
            init_logging();
            delune_server::relay::serve(bind, &data_dir).await?;
        }
        Command::Tui(args) => delune_tui::cli::run(args).await?,
        Command::Reports(args) => delune_tui::reports::run(args).await?,
        Command::Healthcheck { bind } => std::process::exit(i32::from(!healthy(bind))),
    }
    Ok(())
}

/// The data folder must exist and be writable before anything else starts, so a
/// wrong volume or ownership shows up as one clear line instead of a database error.
fn preflight(data_dir: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(data_dir).map_err(|e| {
        anyhow::anyhow!(
            "can't create the data folder {}: {e}. Point DELUNE_DATA_DIR somewhere delune's user can write.",
            data_dir.display()
        )
    })?;
    writable(data_dir).map_err(|e| {
        anyhow::anyhow!(
            "can't write to the data folder {}: {e}. In Docker, the volume must belong to uid 65532 \
             (chown -R 65532:65532 on the host folder); elsewhere, to the user delune runs as.",
            data_dir.display()
        )
    })
}

/// The music folder is where imports land: missing or read-only means every import
/// would fail later, so say so now.
fn check_library_dir(dir: &std::path::Path) -> Result<()> {
    if !dir.is_dir() {
        anyhow::bail!(
            "the music folder {} doesn't exist. Set DELUNE_LIBRARY_DIR (or library_dir in the config) to the \
             folder Navidrome scans; in Docker, check the volume mounted at /music.",
            dir.display()
        );
    }
    writable(dir).map_err(|e| {
        anyhow::anyhow!(
            "can't write to the music folder {}: {e}. Imports move files there, so delune's user needs write \
             access (in Docker: uid 65532, or run the container with --user matching the folder's owner).",
            dir.display()
        )
    })
}

fn writable(dir: &std::path::Path) -> std::io::Result<()> {
    let probe = dir.join(format!(".delune-write-check-{}", std::process::id()));
    std::fs::write(&probe, b"")?;
    std::fs::remove_file(&probe)
}

/// Ask the local server for `/api/v1/health` over plain TCP: no TLS or HTTP client
/// needed, which keeps this usable from a distroless image.
fn healthy(bind: SocketAddr) -> bool {
    use std::io::{Read, Write};
    use std::time::Duration;
    let target = match bind.ip() {
        ip if ip.is_unspecified() && ip.is_ipv4() => SocketAddr::from(([127, 0, 0, 1], bind.port())),
        ip if ip.is_unspecified() => SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, bind.port())),
        _ => bind,
    };
    let Ok(mut stream) = std::net::TcpStream::connect_timeout(&target, Duration::from_secs(3)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let request = format!("GET /api/v1/health HTTP/1.1\r\nHost: {target}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut response = Vec::new();
    let _ = stream.take(64 * 1024).read_to_end(&mut response);
    let response = String::from_utf8_lossy(&response);
    response.starts_with("HTTP/1.1 200") && response.contains("\"status\":\"ok\"")
}

fn init_logging() {
    use tracing_subscriber::{EnvFilter, Layer as _, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _};
    let filter = EnvFilter::try_from_env("DELUNE_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    // What problem reports quote is collected whatever `DELUNE_LOG` says.
    tracing_subscriber::registry()
        .with(fmt::layer().with_filter(filter))
        .with(delune_server::server_log::layer())
        .init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }

    #[test]
    fn healthcheck_fails_when_nothing_listens() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        assert!(!healthy(addr));
    }

    #[test]
    fn healthcheck_passes_against_a_healthy_answer() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut socket, _) = listener.accept().unwrap();
            let mut buffer = [0; 1024];
            let _ = socket.read(&mut buffer).unwrap();
            let body = r#"{"name":"delune","version":"0","status":"ok"}"#;
            write!(socket, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
        });
        assert!(healthy(addr));
        server.join().unwrap();
    }

    #[test]
    fn public_addresses_are_plain_addresses() {
        assert_eq!(check_public_url("https://delune.tail1.ts.net/").unwrap(), "https://delune.tail1.ts.net");
        assert!(check_public_url("http://192.168.1.5:7474").is_ok());
        assert!(check_public_url("delune.example").is_err());
        assert!(check_public_url("https://evil.example/@x").is_err());
        assert!(check_public_url("javascript:alert(1)").is_err());
    }

    #[test]
    fn doctor_takes_the_same_settings_as_serve() {
        assert!(Cli::try_parse_from(["delune", "doctor", "--data-dir", "/data", "--bundle", "-"]).is_ok());
        assert!(Cli::try_parse_from(["delune", "doctor", "--slsk-username", "moon"]).is_err());
        assert!(Cli::try_parse_from(["delune", "snapshot", "/data/.snapshot"]).is_ok());
    }

    #[test]
    fn reports_list_find_and_show() {
        for args in [
            &["delune", "reports"][..],
            &["delune", "reports", "--json"],
            &["delune", "reports", "list", "--build", "31"],
            &["delune", "reports", "--near", "2026-12-24T10:11:12Z", "--build", "31", "--json"],
            &["delune", "reports", "show", "report-1", "--json"],
        ] {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
        assert!(Cli::try_parse_from(["delune", "reports", "--near", "yesterday"]).is_err());
    }

    #[test]
    fn a_missing_music_folder_is_explained() {
        let error = check_library_dir(std::path::Path::new("/definitely/not/here")).unwrap_err().to_string();
        assert!(error.contains("DELUNE_LIBRARY_DIR"), "{error}");
    }

    #[test]
    fn soulseek_port_alone_is_fine_but_half_an_account_is_not() {
        assert!(Cli::try_parse_from(["delune", "serve", "--slsk-port", "2235"]).is_ok());
        assert!(Cli::try_parse_from(["delune", "serve", "--slsk-username", "moon"]).is_err());
        assert!(Cli::try_parse_from(["delune", "serve", "--slsk-password", "secret"]).is_err());
        assert!(
            Cli::try_parse_from(["delune", "serve", "--slsk-username", "moon", "--slsk-password", "secret"]).is_ok()
        );
    }
}
