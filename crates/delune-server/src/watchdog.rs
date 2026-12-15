//! Keeps the Soulseek session from staying stuck.
//!
//! The client reconnects by itself with backoff, which covers nearly everything. This
//! is the backstop for the rest: when Soulseek has been offline for half an hour even
//! though the password is known to work (delune signed in with it this run), the
//! session is restarted once; if that doesn't bring it back within ten minutes, admins
//! get one notification. Nothing more until Soulseek is back, so an outage on
//! Soulseek's side never turns into a stream of messages.

use std::time::{Duration, Instant};

use delune_core::api::NotificationKind;
use delune_soulseek::server::LoginRejection;
use delune_soulseek::{SessionState, StopReason};

use crate::AppState;

/// How long offline before the session is restarted.
const RESTART_AFTER: Duration = Duration::from_secs(30 * 60);
/// How long after a restart before admins hear about it.
const NOTIFY_AFTER: Duration = Duration::from_secs(10 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Nothing,
    Restart,
    TellAdmins,
    /// The password stopped working after it had worked: nothing to restart.
    TellAdminsPasswordRejected,
}

#[derive(Debug)]
struct Tracker {
    restart_after: Duration,
    notify_after: Duration,
    /// Signed in at least once this run, so the account and password are good.
    known_good: bool,
    offline_since: Option<Instant>,
    restarted_at: Option<Instant>,
    told: bool,
}

impl Tracker {
    const fn new(restart_after: Duration, notify_after: Duration) -> Self {
        Self { restart_after, notify_after, known_good: false, offline_since: None, restarted_at: None, told: false }
    }

    fn observe(&mut self, state: &SessionState, now: Instant) -> Action {
        match state {
            SessionState::Online { .. } => {
                if self.told {
                    tracing::info!("Soulseek is back online");
                }
                self.known_good = true;
                self.offline_since = None;
                self.restarted_at = None;
                self.told = false;
                Action::Nothing
            }
            SessionState::Stopped(StopReason::LoginRejected(LoginRejection::InvalidPassword)) if self.known_good => {
                if self.told {
                    return Action::Nothing;
                }
                self.told = true;
                Action::TellAdminsPasswordRejected
            }
            SessionState::Stopped(_) => Action::Nothing,
            SessionState::Connecting { .. } | SessionState::Reconnecting { .. } => {
                if !self.known_good {
                    return Action::Nothing;
                }
                let since = *self.offline_since.get_or_insert(now);
                match self.restarted_at {
                    None if now.duration_since(since) >= self.restart_after => {
                        self.restarted_at = Some(now);
                        Action::Restart
                    }
                    Some(at) if !self.told && now.duration_since(at) >= self.notify_after => {
                        self.told = true;
                        Action::TellAdmins
                    }
                    _ => Action::Nothing,
                }
            }
        }
    }
}

/// Watch the Soulseek session for as long as the server runs. Call once at startup.
pub fn start(app: &AppState) {
    let Some(client) = app.soulseek.clone() else { return };
    let app = app.clone();
    tokio::spawn(async move {
        let mut tracker = Tracker::new(RESTART_AFTER, NOTIFY_AFTER);
        let mut states = client.state();
        let mut every = tokio::time::interval(CHECK_EVERY);
        loop {
            tokio::select! {
                changed = states.changed() => if changed.is_err() { break },
                _ = every.tick() => {}
            }
            let state = states.borrow().clone();
            match tracker.observe(&state, Instant::now()) {
                Action::Nothing => {}
                Action::Restart => {
                    tracing::warn!(?state, "Soulseek has been offline for a while; restarting the session");
                    client.reconnect();
                }
                Action::TellAdmins => tell_admins(
                    &app,
                    "Soulseek has been offline for 40 minutes",
                    "delune restarted the session and it still can't sign in. It keeps trying; Settings → Health says what's wrong.",
                ),
                Action::TellAdminsPasswordRejected => tell_admins(
                    &app,
                    "Soulseek stopped accepting delune's password",
                    "The password worked earlier, so it was probably changed. Enter the new one in Settings → Connections.",
                ),
            }
        }
    });
}

fn tell_admins(app: &AppState, title: &str, detail: &str) {
    for admin in app.accounts.admins() {
        app.notifications.notify(
            &admin,
            NotificationKind::ServerProblem,
            title.to_owned(),
            Some(detail.to_owned()),
            "/settings/health",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn online() -> SessionState {
        SessionState::Online { public_ip: std::net::Ipv4Addr::LOCALHOST, listen_port: None, supporter: false }
    }

    fn reconnecting() -> SessionState {
        SessionState::Reconnecting { reason: "dropped".into(), retry_in: MIN }
    }

    #[test]
    fn restarts_once_then_tells_admins_once() {
        let start = Instant::now();
        let mut t = Tracker::new(30 * MIN, 10 * MIN);
        assert_eq!(t.observe(&online(), start), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 29 * MIN), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 30 * MIN), Action::Restart);
        assert_eq!(t.observe(&reconnecting(), start + 35 * MIN), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 40 * MIN), Action::TellAdmins);
        assert_eq!(t.observe(&reconnecting(), start + 400 * MIN), Action::Nothing, "one message per outage");

        // Back online, then a new outage starts the count again.
        assert_eq!(t.observe(&online(), start + 401 * MIN), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 402 * MIN), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 432 * MIN), Action::Restart);
    }

    #[test]
    fn a_restart_that_works_tells_nobody() {
        let start = Instant::now();
        let mut t = Tracker::new(30 * MIN, 10 * MIN);
        t.observe(&online(), start);
        t.observe(&reconnecting(), start);
        assert_eq!(t.observe(&reconnecting(), start + 30 * MIN), Action::Restart);
        assert_eq!(t.observe(&online(), start + 31 * MIN), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 45 * MIN), Action::Nothing);
    }

    #[test]
    fn never_signed_in_means_nothing_to_restart() {
        let start = Instant::now();
        let mut t = Tracker::new(30 * MIN, 10 * MIN);
        assert_eq!(t.observe(&reconnecting(), start), Action::Nothing);
        assert_eq!(t.observe(&reconnecting(), start + 300 * MIN), Action::Nothing);
    }

    #[test]
    fn a_password_that_stops_working_is_reported_once() {
        let start = Instant::now();
        let mut t = Tracker::new(30 * MIN, 10 * MIN);
        let rejected = SessionState::Stopped(StopReason::LoginRejected(LoginRejection::InvalidPassword));
        assert_eq!(t.observe(&rejected, start), Action::Nothing, "wrong from the start: Settings already says so");
        t.observe(&online(), start);
        assert_eq!(t.observe(&rejected, start + MIN), Action::TellAdminsPasswordRejected);
        assert_eq!(t.observe(&rejected, start + 2 * MIN), Action::Nothing);
    }
}
