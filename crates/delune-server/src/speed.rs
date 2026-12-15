//! How fast each download is going, from how its byte count moves.
//!
//! Sampled every two seconds and smoothed, so a burst or a stall of one sample doesn't
//! make the number jump. `GET /api/v1/downloads/speeds` gives bytes per second for each
//! job that's moving; finished, stopped and stalled jobs aren't listed.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::{Json, extract::State};
use delune_core::api::{DownloadJob, JobStatus};

use crate::AppState;
use crate::accounts::CurrentUser;

const EVERY: Duration = Duration::from_secs(2);
/// Weight of the newest sample.
const SMOOTHING: f64 = 0.3;
/// Below this a job counts as stalled.
const STALLED: f64 = 512.0;

#[derive(Debug, Default)]
pub struct Speeds {
    jobs: Mutex<HashMap<String, Sample>>,
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    bytes: u64,
    at: Instant,
    rate: f64,
}

impl Speeds {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Sample>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take a sample of every job.
    fn sample(&self, jobs: &[DownloadJob], now: Instant) {
        let mut samples = self.lock();
        samples.retain(|id, _| jobs.iter().any(|j| &j.id == id && j.status == JobStatus::Downloading));
        for job in jobs.iter().filter(|j| j.status == JobStatus::Downloading) {
            let next = match samples.get(&job.id) {
                Some(last) => {
                    let secs = now.duration_since(last.at).as_secs_f64();
                    if secs <= 0.0 {
                        continue;
                    }
                    // A file restarting can make the count go down: that's no progress.
                    #[allow(clippy::cast_precision_loss)]
                    let instant = job.bytes.saturating_sub(last.bytes) as f64 / secs;
                    let rate =
                        if last.rate == 0.0 { instant } else { SMOOTHING * instant + (1.0 - SMOOTHING) * last.rate };
                    Sample { bytes: job.bytes, at: now, rate }
                }
                None => Sample { bytes: job.bytes, at: now, rate: 0.0 },
            };
            samples.insert(job.id.clone(), next);
        }
    }

    /// Bytes per second of each job that's moving.
    #[must_use]
    pub fn current(&self) -> BTreeMap<String, u64> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.lock()
            .iter()
            .filter(|(_, s)| s.rate >= STALLED)
            .map(|(id, s)| (id.clone(), s.rate.round() as u64))
            .collect()
    }
}

/// Start sampling. Call once at startup.
pub fn start(app: &AppState) {
    let app = app.clone();
    tokio::spawn(async move {
        let mut every = tokio::time::interval(EVERY);
        loop {
            every.tick().await;
            app.speeds.sample(&app.downloads.list(), Instant::now());
        }
    });
}

/// `GET /api/v1/downloads/speeds`: bytes per second, by job id, for jobs that are moving.
#[utoipa::path(
    get,
    operation_id = "downloads_speeds",
    path = "/api/v1/downloads/speeds",
    tag = "downloads",
    responses(
        (status = 200, description = "OK", body = BTreeMap<String, u64>),
        (status = 401, description = "Signed out", body = delune_core::api::ApiError),
    ),
)]
pub async fn speeds(State(app): State<AppState>, user: CurrentUser) -> Json<BTreeMap<String, u64>> {
    let mine: Vec<String> = app
        .downloads
        .list()
        .into_iter()
        .filter(|job| user.can_see(job.requested_by.as_deref()))
        .map(|job| job.id)
        .collect();
    Json(app.speeds.current().into_iter().filter(|(id, _)| mine.contains(id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: &str, bytes: u64, status: JobStatus) -> DownloadJob {
        let mut job: DownloadJob = serde_json::from_value(serde_json::json!({
            "id": id, "username": "u", "folder": "f", "title": "t", "parent": null, "created_at": 0,
            "status": "queued", "files": [], "bytes": 0, "total_bytes": 0, "review": "waiting",
        }))
        .unwrap_or_else(|e| panic!("job fixture: {e}"));
        job.bytes = bytes;
        job.status = status;
        job
    }

    #[test]
    fn speeds_are_smoothed_and_only_for_moving_jobs() {
        let speeds = Speeds::default();
        let t0 = Instant::now();
        speeds.sample(&[job("a", 0, JobStatus::Downloading), job("b", 0, JobStatus::Ready)], t0);
        assert!(speeds.current().is_empty(), "one sample says nothing yet");

        speeds.sample(&[job("a", 200_000, JobStatus::Downloading)], t0 + Duration::from_secs(2));
        assert_eq!(speeds.current().get("a"), Some(&100_000));

        speeds.sample(&[job("a", 200_000, JobStatus::Downloading)], t0 + Duration::from_secs(4));
        assert_eq!(speeds.current().get("a"), Some(&70_000), "a stalled sample pulls it down gently");

        speeds.sample(&[job("a", 200_000, JobStatus::Ready)], t0 + Duration::from_secs(6));
        assert!(speeds.current().is_empty(), "finished jobs drop out");
    }
}
