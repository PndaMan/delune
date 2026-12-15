//! Keeping a stuck server from staying stuck.
//!
//! A task on the async runtime ticks every few seconds. A plain OS thread watches
//! the ticks: if they stop for two minutes, the runtime is wedged (a deadlock, a
//! blocking call on every worker) and delune exits, so Docker or systemd starts a
//! fresh one. Under systemd the same ticks feed `WatchdogSec`, and `READY=1` tells
//! it when delune is up.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(5);
const CHECK: Duration = Duration::from_secs(10);
/// How long the runtime may go without a tick before delune gives up on it.
pub const STUCK_AFTER: Duration = Duration::from_secs(120);
/// Exit status for "restart me": `EX_SOFTWARE`.
const STUCK_EXIT: i32 = 70;

/// Start the heartbeat and its watcher. Call from inside the runtime.
pub fn start() {
    let origin = Instant::now();
    let last = Arc::new(AtomicU64::new(0));
    let beat = Arc::clone(&last);
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(TICK);
        loop {
            ticks.tick().await;
            beat.store(elapsed_ms(origin), Ordering::Relaxed);
            notify("WATCHDOG=1");
        }
    });
    let spawned = std::thread::Builder::new().name("delune-alive".into()).spawn(move || {
        loop {
            std::thread::sleep(CHECK);
            let quiet = Duration::from_millis(elapsed_ms(origin).saturating_sub(last.load(Ordering::Relaxed)));
            if stuck(quiet) {
                // Logging goes through the same stuck runtime's writers only if they're
                // free; stderr directly always works.
                eprintln!("delune stopped responding for {}s; exiting so it can be restarted", quiet.as_secs());
                std::process::exit(STUCK_EXIT);
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("couldn't start the hang watchdog: {e}");
    }
}

fn stuck(quiet: Duration) -> bool {
    quiet >= STUCK_AFTER
}

fn elapsed_ms(origin: Instant) -> u64 {
    u64::try_from(origin.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Tell systemd something (`READY=1`, `WATCHDOG=1`). Does nothing outside systemd.
pub fn notify(message: &str) {
    #[cfg(unix)]
    {
        let Some(path) = std::env::var_os("NOTIFY_SOCKET") else { return };
        let Ok(socket) = std::os::unix::net::UnixDatagram::unbound() else { return };
        let path = std::path::PathBuf::from(path);
        let _ = send(&socket, &path, message.as_bytes());
    }
    #[cfg(not(unix))]
    let _ = message;
}

#[cfg(target_os = "linux")]
fn send(socket: &std::os::unix::net::UnixDatagram, path: &std::path::Path, message: &[u8]) -> std::io::Result<usize> {
    use std::os::linux::net::SocketAddrExt as _;
    use std::os::unix::ffi::OsStrExt as _;
    // `@name` is an abstract socket: no file behind it.
    match path.as_os_str().as_bytes().strip_prefix(b"@") {
        Some(name) => socket.send_to_addr(message, &std::os::unix::net::SocketAddr::from_abstract_name(name)?),
        None => socket.send_to(message, path),
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn send(socket: &std::os::unix::net::UnixDatagram, path: &std::path::Path, message: &[u8]) -> std::io::Result<usize> {
    socket.send_to(message, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_long_silence_counts_as_stuck() {
        assert!(!stuck(Duration::from_secs(30)));
        assert!(!stuck(Duration::from_secs(119)));
        assert!(stuck(STUCK_AFTER));
    }

    #[cfg(unix)]
    #[test]
    fn systemd_hears_the_message() {
        let dir = std::env::temp_dir().join(format!("delune-notify-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notify.sock");
        let listener = std::os::unix::net::UnixDatagram::bind(&path).unwrap();
        let socket = std::os::unix::net::UnixDatagram::unbound().unwrap();
        send(&socket, &path, b"READY=1").unwrap();
        let mut buffer = [0; 64];
        let read = listener.recv(&mut buffer).unwrap();
        assert_eq!(&buffer[..read], b"READY=1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
