//! Integrations over HTTP, against a stand-in downloader program: the login reaches
//! the program and nothing else, refusals and misses move on to the next service in
//! the admin's order, and fetches go one at a time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use delune_core::Provider;
use delune_core::api::{Hunt, HuntStatus, JobStatus, NotificationKind};
use serde_json::{Value, json};

use crate::AppState;
use crate::settings_rules::{Logs, World, temp_dir, world};

/// Obvious fakes; none of these is anyone's login.
const DEEZER_LOGIN: &str = "fake-arl-0123456789abcdef";
const QOBUZ_LOGIN: &str = "12345:fake-qobuz-token";
const TIDAL_LOGIN: &str = "fake-tidal-token-abc";

/// A stand-in for the downloader program. It writes what it was asked (and the
/// login it saw in its environment) to `calls.txt`, and behaves per service as the
/// files next to it say: `<service>.fetch` holds an exit code or `files`,
/// `<service>.check` replaces the check's last line, `<service>.check-exit` makes the
/// check fail with that exit code, `<service>.refresh` makes it
/// print a refreshed login, `<service>.fetch-refresh` does so while fetching, and
/// `<service>.leak` makes a fetch print the login it was given, as a careless one might.
/// `<service>.slow` holds a login that's slow: a check with it waits, then is refused
/// (77), and a fetch with it waits before doing as the other files say.
/// `<service>.check-sleep` makes every check wait that many seconds first.
fn downloader(dir: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
dir="{dir}"
action="$1"; provider="$2"
slow=""
if [ -f "$dir/$provider.slow" ] && [ "$DELUNE_CREDENTIAL" = "$(cat "$dir/$provider.slow")" ]; then slow=1; fi
printf '%s %s %s %s\n' "$action" "$provider" "$DELUNE_PROVIDER" "$DELUNE_CREDENTIAL" >> "$dir/calls.txt"
case "$action" in
check)
  if [ -f "$dir/$provider.check-sleep" ]; then sleep "$(cat "$dir/$provider.check-sleep")"; fi
  if [ -n "$slow" ]; then sleep 0.8; echo "error: refused"; exit 77; fi
  if [ -f "$dir/$provider.refresh" ]; then echo "{{\"credential\":\"$(cat "$dir/$provider.refresh")\"}}"; fi
  if [ -f "$dir/$provider.check-exit" ]; then echo "error: check broke on $provider"; exit "$(cat "$dir/$provider.check-exit")"; fi
  if [ -f "$dir/$provider.check" ]; then cat "$dir/$provider.check"; exit 0; fi
  echo "{{\"account\":\"fake-$provider-user\",\"plan\":\"Premium\",\"lossless\":true}}";;
fetch)
  if [ -f "$dir/$provider.fetch-refresh" ]; then echo "{{\"credential\":\"$(cat "$dir/$provider.fetch-refresh")\"}}"; fi
  if [ -n "$slow" ]; then sleep 0.8; fi
  out=""
  while [ $# -gt 0 ]; do [ "$1" = "--out" ] && out="$2"; shift; done
  code=$(cat "$dir/$provider.fetch" 2>/dev/null || echo files)
  if [ "$code" = files ]; then
    echo "start $provider" >> "$dir/turns.txt"
    sleep 0.3
    echo flac > "$out/01 Track.flac"
    echo "end $provider" >> "$dir/turns.txt"
    exit 0
  fi
  echo "said something on $provider"
  if [ -f "$dir/$provider.leak" ]; then echo "careless: token=$DELUNE_CREDENTIAL"; fi
  exit "$code";;
login)
  echo '{{"open":"https://link.example.com/device","code":"ABCD-1234"}}'
  sleep 0.3
  echo '{{"credential":"{TIDAL_LOGIN}"}}';;
esac
"#,
        dir = dir.display()
    );
    let path = dir.join("delune-rip");
    std::fs::write(&path, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

async fn world_in(dir: &Path) -> World {
    // Deezer can't be reached: the barcode and ISRCs are just left out.
    world_at(dir, "http://127.0.0.1:9").await
}

async fn world_at(dir: &Path, deezer: &str) -> World {
    let mut w = world().await;
    let endpoints = crate::explore::sources::Endpoints { deezer: deezer.into(), ..Default::default() };
    let explore = Arc::new(crate::explore::Explore::with(&w.app.db, endpoints, None));
    let integrations = Arc::new(crate::integrations::Integrations::open(&w.app.db, dir));
    w.app = AppState { data_dir: dir.to_path_buf(), explore, integrations, ..w.app.clone() };
    w.router = crate::router(w.app.clone());
    // Hunts hear about their downloads through this.
    crate::notifications::start(&w.app);
    w
}

fn calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("calls.txt")).unwrap_or_default().lines().map(str::to_owned).collect()
}

async fn connect(w: &World, provider: &str, program: &Path, login: &str) -> Value {
    // Connecting alone switches it on.
    let body = json!({ "program": program.display().to_string(), "credential": login });
    let (status, answer) = w.json("PUT", &format!("/api/v1/integrations/{provider}"), &w.ada, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    answer
}

fn waiting(id: &str) -> Hunt {
    Hunt { deezer_id: Some(7), ..crate::quotas::tests::hunt(id, "sam", 0, HuntStatus::Watching) }
}

#[tokio::test]
async fn the_login_reaches_the_program_and_nothing_else() {
    let dir = temp_dir("integrations-secret");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;

    // Only people who manage settings.
    for who in [&w.sam, &w.max] {
        assert_eq!(w.call("GET", "/api/v1/integrations", Some(who), None).await.0, StatusCode::FORBIDDEN);
        let body = json!({ "credential": DEEZER_LOGIN });
        let (status, _) = w.call("PUT", "/api/v1/integrations/deezer", Some(who), Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    assert!(!w.app.integrations.view(Provider::Deezer).credential_set, "nothing was saved");
    // Only the four services.
    let (status, _) = w.call("PUT", "/api/v1/integrations/spotify", Some(&w.ada), Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let saved = connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    assert_eq!(saved["state"], "connected", "{saved}");
    assert_eq!(saved["account"]["account"], "fake-deezer-user");
    assert_eq!(saved["account"]["lossless"], true);
    assert_eq!(saved["credential_set"], true);
    // It reached the program, in its environment only.
    assert_eq!(calls(&dir), [format!("check deezer deezer {DEEZER_LOGIN}")]);

    let (_, listed) = w.call("GET", "/api/v1/integrations", Some(&w.ada), None).await;
    let (_, me) = w.call("GET", "/api/v1/session", Some(&w.ada), None).await;
    let (_, sources) = w.call("GET", "/api/v1/sources", Some(&w.ada), None).await;
    let (_, check) = w.call("POST", "/api/v1/integrations/deezer/check", Some(&w.ada), None).await;
    for text in [saved.to_string(), listed.clone(), me.clone(), sources, check] {
        assert!(!text.contains(DEEZER_LOGIN), "{text}");
    }
    let me: Value = serde_json::from_str(&me).unwrap();
    assert_eq!(me["integrations"], json!([{ "provider": "deezer", "name": "Deezer" }]));
    let (_, sam) = w.json("GET", "/api/v1/session", &w.sam, None).await;
    assert_eq!(sam["integrations"], json!([]), "only for people who may fetch with them");

    // A hunt's fetch gets it too, and its job holds none of it.
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.expect("handed to Deezer");
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    let job = serde_json::to_string(&w.app.downloads.get(&job_id).unwrap()).unwrap();
    assert!(!job.contains(DEEZER_LOGIN), "{job}");
    assert!(calls(&dir).last().unwrap().starts_with("fetch deezer deezer "), "{:?}", calls(&dir));

    // Disconnecting forgets it.
    let (status, gone) = w.json("DELETE", "/api/v1/integrations/deezer/credential", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!((gone["state"].as_str(), gone["credential_set"].as_bool()), (Some("not-connected"), Some(false)));
    assert!(w.app.integrations.credential(Provider::Deezer).is_none());

    let logged = logs.text();
    assert!(logged.contains("integration"), "something was logged: {logged}");
    assert!(!logged.contains(DEEZER_LOGIN), "{logged}");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_refused_login_and_a_miss_move_on_to_the_next_service() {
    let dir = temp_dir("integrations-chain");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;
    for (provider, login) in [("deezer", DEEZER_LOGIN), ("qobuz", QOBUZ_LOGIN), ("tidal", TIDAL_LOGIN)] {
        connect(&w, provider, &program, login).await;
    }
    std::fs::write(dir.join("deezer.fetch"), "77").unwrap();
    std::fs::write(dir.join("qobuz.fetch"), "3").unwrap();

    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    crate::hunts::fall_back(&w.app, "h1").await;
    let hunt = w.app.hunts.get("h1").unwrap();
    assert!(hunt.integrations_tried);
    assert_eq!(hunt.attempts.len(), 1, "once per hunt: {:?}", hunt.attempts);
    let job_id = hunt.download_id.clone().unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;

    let fetches: Vec<String> = calls(&dir).into_iter().filter(|c| c.starts_with("fetch")).collect();
    let services: Vec<&str> = fetches.iter().map(|c| c.split(' ').nth(1).unwrap()).collect();
    assert_eq!(services, ["deezer", "qobuz", "tidal"], "in the saved order, stopping at the first with files");
    let job = w.app.downloads.get(&job_id).unwrap();
    assert_eq!(job.files.len(), 1, "{job:?}");

    // 77: needs reconnecting, and the admins hear about it in plain words.
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert_eq!(deezer.state, delune_core::api::IntegrationState::NeedsReconnect);
    assert!(!deezer.in_use, "hunts stop using it");
    for admin in ["ada", "eve"] {
        let inbox = w.app.notifications.inbox(admin);
        let told = inbox.items.iter().find(|n| n.kind == NotificationKind::ServerProblem).expect(admin);
        assert_eq!(
            format!("{} {}", told.title, told.detail.as_deref().unwrap_or_default()),
            "Deezer login expired. Reconnect it in Settings → Integrations."
        );
    }
    assert!(w.app.notifications.inbox("sam").items.iter().all(|n| n.kind != NotificationKind::ServerProblem));
    // 3 said nothing anyone has to act on.
    assert_eq!(w.app.integrations.view(Provider::Qobuz).state, delune_core::api::IntegrationState::Connected);

    let logged = logs.text();
    for login in [DEEZER_LOGIN, QOBUZ_LOGIN, TIDAL_LOGIN] {
        assert!(!logged.contains(login), "{logged}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn when_every_service_misses_the_hunt_says_so_and_waits() {
    let dir = temp_dir("integrations-miss");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    std::fs::write(dir.join("deezer.fetch"), "3").unwrap();
    std::fs::write(dir.join("qobuz.fetch"), "3").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Failed)).await;
    w.until(|w| w.app.hunts.get("h1").is_some_and(|h| h.status == HuntStatus::Watching)).await;
    let hunt = w.app.hunts.get("h1").unwrap();
    assert_eq!(hunt.message.as_deref(), Some("Not on Deezer or Qobuz."));
    assert_eq!(w.app.downloads.get(&job_id).unwrap().status, JobStatus::Failed);

    // The outside downloader, as a fallback, goes after them, once.
    let tool = json!({
        "enabled": true, "mode": "command", "program": "sh", "name": "Getter",
        "arguments": ["-c", "echo nothing found", "delune", "{url}", "{output}"], "fallback": true,
    });
    assert_eq!(w.status("PUT", "/api/v1/external", &w.ada, tool).await, StatusCode::OK);
    w.app.hunts.insert(waiting("h2"));
    crate::hunts::fall_back(&w.app, "h2").await;
    w.until(|w| w.app.hunts.get("h2").is_some_and(|h| h.attempts.len() == 2)).await;
    let hunt = w.app.hunts.get("h2").unwrap();
    let by: Vec<&str> = hunt.attempts.iter().filter_map(|a| a.external.as_deref()).collect();
    assert_eq!(by, ["Deezer or Qobuz", "Getter"]);
    assert!(hunt.integrations_tried && hunt.fallback_tried);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_order_follows_the_saved_policy_with_soulseek_first() {
    let dir = temp_dir("integrations-order");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    // Never connected: it can't be switched on, and isn't used.
    let (status, _) = w.json("PUT", "/api/v1/integrations/tidal", &w.ada, Some(json!({ "enabled": true }))).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let order = json!({ "order": ["qobuz", "tidal", "deezer", "youtube-music"] });
    assert_eq!(w.status("PUT", "/api/v1/integrations/order", &w.sam, order.clone()).await, StatusCode::FORBIDDEN);
    let (status, listed) = w.json("PUT", "/api/v1/integrations/order", &w.ada, Some(order)).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let names: Vec<&str> = listed.as_array().unwrap().iter().map(|i| i["provider"].as_str().unwrap()).collect();
    assert_eq!(names, ["qobuz", "tidal", "deezer", "youtube-music"]);
    let bad = json!({ "order": ["soulseek", "qobuz"] });
    assert_eq!(w.status("PUT", "/api/v1/integrations/order", &w.ada, bad).await, StatusCode::BAD_REQUEST);

    let (_, sources) = w.json("GET", "/api/v1/sources", &w.ada, None).await;
    let order_of = |p: &str| sources.as_array().unwrap().iter().find(|s| s["provider"] == p).unwrap()["order"].clone();
    assert_eq!(order_of("soulseek"), 1);
    assert_eq!(order_of("qobuz"), 2);
    assert_eq!(order_of("deezer"), 3);
    assert_eq!(order_of("tidal"), Value::Null, "not connected");
    let saved: delune_core::SourcePolicy = w.app.db.load("source-policy").unwrap();
    assert_eq!(saved.search_order(), [Provider::Soulseek, Provider::Qobuz, Provider::Deezer]);

    // A hunt tries them in that order.
    std::fs::write(dir.join("qobuz.fetch"), "3").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    let services: Vec<String> = calls(&dir)
        .into_iter()
        .filter(|c| c.starts_with("fetch"))
        .map(|c| c.split(' ').nth(1).unwrap().to_owned())
        .collect();
    assert_eq!(services, ["qobuz", "deezer"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn one_fetch_runs_at_a_time() {
    let dir = temp_dir("integrations-turns");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    for id in ["h1", "h2", "h3"] {
        w.app.hunts.insert(waiting(id));
    }
    tokio::join!(
        crate::hunts::fall_back(&w.app, "h1"),
        crate::hunts::fall_back(&w.app, "h2"),
        crate::hunts::fall_back(&w.app, "h3"),
    );
    let jobs: Vec<String> =
        ["h1", "h2", "h3"].iter().map(|id| w.app.hunts.get(id).unwrap().download_id.unwrap()).collect();
    w.until(|w| jobs.iter().all(|j| w.app.downloads.get(j).is_some_and(|j| j.status == JobStatus::Ready))).await;
    let turns = std::fs::read_to_string(dir.join("turns.txt")).unwrap();
    let turns: Vec<&str> = turns.lines().collect();
    assert_eq!(turns.len(), 6);
    for pair in turns.chunks(2) {
        assert!(pair[0].starts_with("start") && pair[1].starts_with("end"), "they overlapped: {turns:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_daily_limit_is_per_service() {
    let dir = temp_dir("integrations-limit");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    let greedy = json!({ "per_day": 5000 });
    assert_eq!(w.status("PUT", "/api/v1/integrations/deezer", &w.ada, greedy).await, StatusCode::BAD_REQUEST);
    let (_, saved) = w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "per_day": 1 }))).await;
    assert_eq!(saved["per_day"], 1);
    w.app.hunts.insert(waiting("h1"));
    w.app.hunts.insert(waiting("h2"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 1);
    // Used up today: the second hunt isn't handed over, and keeps waiting.
    crate::hunts::fall_back(&w.app, "h2").await;
    let second = w.app.hunts.get("h2").unwrap();
    assert_eq!((second.status, second.download_id.as_deref()), (HuntStatus::Watching, None));
    assert_eq!(calls(&dir).iter().filter(|c| c.starts_with("fetch")).count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_check_without_its_json_is_a_clear_error() {
    let dir = temp_dir("integrations-badcheck");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    std::fs::write(dir.join("deezer.check"), "Logged in, probably\n").unwrap();
    let saved = connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    assert_eq!(saved["state"], "not-connected", "{saved}");
    assert_eq!(saved["last_error"], "The downloader didn't say which account it found.");
    // A plan without lossless is said, not refused.
    std::fs::write(dir.join("deezer.check"), r#"{"account":"fake-deezer-user","plan":"Free","lossless":false}"#)
        .unwrap();
    let (_, checked) = w.json("POST", "/api/v1/integrations/deezer/check", &w.ada, None).await;
    assert_eq!(checked["state"], "connected", "{checked}");
    assert_eq!(checked["account"]["lossless"], false);
    assert_eq!(checked["last_error"], Value::Null);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_refreshed_login_is_kept_and_never_logged() {
    let dir = temp_dir("integrations-refresh");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;
    let fresh = "fake-refreshed-tidal-token";
    std::fs::write(dir.join("tidal.refresh"), fresh).unwrap();
    let saved = connect(&w, "tidal", &program, TIDAL_LOGIN).await;
    assert_eq!(saved["state"], "connected", "{saved}");
    assert_eq!(w.app.integrations.credential(Provider::Tidal).as_deref(), Some(fresh));
    // The next run gets the new one.
    std::fs::remove_file(dir.join("tidal.refresh")).unwrap();
    let (_, checked) = w.json("POST", "/api/v1/integrations/tidal/check", &w.ada, None).await;
    assert_eq!(calls(&dir).last().unwrap(), &format!("check tidal tidal {fresh}"));
    for text in [saved.to_string(), checked.to_string(), logs.text()] {
        assert!(!text.contains(fresh) && !text.contains(TIDAL_LOGIN), "{text}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn sign_in_with_tidal_shows_the_link_and_code_then_keeps_the_login() {
    let dir = temp_dir("integrations-login");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;
    let body = json!({ "program": program.display().to_string() });
    assert_eq!(w.status("PUT", "/api/v1/integrations/tidal", &w.ada, body).await, StatusCode::OK);
    assert!(!w.app.integrations.view(Provider::Tidal).enabled);
    // Deezer has no sign-in flow.
    assert_eq!(w.call("POST", "/api/v1/integrations/deezer/login", Some(&w.ada), None).await.0, StatusCode::CONFLICT);
    assert_eq!(w.call("POST", "/api/v1/integrations/tidal/login", Some(&w.sam), None).await.0, StatusCode::FORBIDDEN);

    let (status, started) = w.json("POST", "/api/v1/integrations/tidal/login", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK, "{started}");
    assert_eq!(started["state"], "waiting");
    assert_eq!(started["open"], "https://link.example.com/device");
    assert_eq!(started["code"], "ABCD-1234");
    for _ in 0..300 {
        let (_, polled) = w.json("GET", "/api/v1/integrations/tidal/login", &w.ada, None).await;
        if polled["state"] != "waiting" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (_, done) = w.json("GET", "/api/v1/integrations/tidal/login", &w.ada, None).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(w.app.integrations.credential(Provider::Tidal).as_deref(), Some(TIDAL_LOGIN));
    let tidal = w.app.integrations.view(Provider::Tidal);
    assert_eq!(tidal.state, delune_core::api::IntegrationState::Connected);
    assert!(tidal.enabled && tidal.in_use, "signing in switched it on");
    assert!(!logs.text().contains(TIDAL_LOGIN));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn fetch_with_one_service_by_hand() {
    let dir = temp_dir("integrations-hand");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    w.app.hunts.insert(waiting("h1"));
    let uri = "/api/v1/hunts/h1/integrations/qobuz";
    assert_eq!(w.call("POST", uri, Some(&w.sam), None).await.0, StatusCode::FORBIDDEN);
    let (status, _) = w.call("POST", "/api/v1/hunts/h1/integrations/tidal", Some(&w.ada), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "not connected");
    // Admins can hand anyone's waiting hunt over, as with the outside downloader.
    let (status, hunt) = w.json("POST", uri, &w.ada, None).await;
    assert_eq!(status, StatusCode::OK, "{hunt}");
    assert_eq!(hunt["status"], "downloading");
    assert_eq!(hunt["attempts"][0]["external"], "Qobuz");
    let job_id = hunt["download_id"].as_str().unwrap().to_owned();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    assert_eq!(w.app.downloads.get(&job_id).unwrap().username, "Qobuz");
    let fetched = calls(&dir).into_iter().find(|c| c.starts_with("fetch")).unwrap();
    assert!(fetched.starts_with("fetch qobuz qobuz "), "{fetched}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Settings → Integrations as the iPhone decodes it (`ios/DeluneTests/Fixtures/integrations.json`):
/// a change in shape fails here until the fixture and the app's test on it are updated.
/// `DELUNE_WRITE_FIXTURES=1` writes it afresh.
#[tokio::test]
async fn the_integrations_answer_matches_the_iphone_fixture() {
    let dir = temp_dir("integrations-fixture");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    let (_, live) = w.json("GET", "/api/v1/integrations", &w.ada, None).await;
    // What changes from run to run, made steady.
    let mut live = live;
    for item in live.as_array_mut().unwrap() {
        item["program"] = json!("/opt/delune-rip/delune-rip");
        if !item["checked_at"].is_null() {
            item["checked_at"] = json!(1_798_329_600);
        }
    }
    let path = crate::library_health_tests::fixtures().join("integrations.json");
    if std::env::var_os("DELUNE_WRITE_FIXTURES").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&live).unwrap() + "\n").unwrap();
    }
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut differences = Vec::new();
    crate::library_health_tests::shape_differences(&live, &saved, "integrations", &mut differences);
    assert!(differences.is_empty(), "{differences:?}; DELUNE_WRITE_FIXTURES=1 writes it afresh");
    assert!(!saved.to_string().contains(DEEZER_LOGIN));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_login_line_while_fetching_is_kept_and_never_shown() {
    let dir = temp_dir("integrations-fetch-refresh");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;
    connect(&w, "tidal", &program, TIDAL_LOGIN).await;
    let fresh = "fake-renewed-while-fetching";
    std::fs::write(dir.join("tidal.fetch-refresh"), fresh).unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.expect("handed to Tidal");
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    assert_eq!(w.app.integrations.credential(Provider::Tidal).as_deref(), Some(fresh), "sealed in place of the old");
    assert!(w.app.integrations.view(Provider::Tidal).in_use, "still connected");
    let job = serde_json::to_string(&w.app.downloads.get(&job_id).unwrap()).unwrap();
    let hunt = serde_json::to_string(&w.app.hunts.get("h1").unwrap()).unwrap();
    let (_, listed) = w.call("GET", "/api/v1/integrations", Some(&w.ada), None).await;
    for text in [job, hunt, listed, logs.text()] {
        assert!(!text.contains(fresh) && !text.contains("\"credential\""), "{text}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_downloader_printing_the_login_never_gets_it_shown() {
    let dir = temp_dir("integrations-leak");
    let program = downloader(&dir);
    let (logs, _guard) = Logs::capture();
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    std::fs::write(dir.join("deezer.leak"), "").unwrap();
    std::fs::write(dir.join("deezer.fetch"), "1").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Failed)).await;
    w.until(|w| w.app.hunts.get("h1").is_some_and(|h| h.status == HuntStatus::Watching)).await;
    let job = w.app.downloads.get(&job_id).unwrap();
    assert!(job.error.as_deref().is_some_and(|e| e.contains("Deezer stopped (exit 1)")), "{job:?}");
    let hunt = serde_json::to_string(&w.app.hunts.get("h1").unwrap()).unwrap();
    for text in [serde_json::to_string(&job).unwrap(), hunt, logs.text()] {
        assert!(!text.contains(DEEZER_LOGIN), "{text}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_daily_count_survives_a_restart() {
    let dir = temp_dir("integrations-limit-restart");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job_id = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    let reopened = crate::integrations::Integrations::open(&w.app.db, &dir);
    assert_eq!(reopened.view(Provider::Deezer).used_today, 1);
    assert_eq!(reopened.credential(Provider::Deezer).as_deref(), Some(DEEZER_LOGIN), "the key is kept too");
    // The copy waits in review like any other download; nothing imports it unseen.
    assert_ne!(w.app.downloads.get(&job_id).unwrap().status, JobStatus::Imported);
    let _ = std::fs::remove_dir_all(dir);
}

/// A stand-in for Deezer's public catalogue that knows one album, "Fake Album" by
/// "Fake Artist", as 42.
async fn fake_deezer() -> String {
    use axum::routing::get;
    let album = json!({
        "id": 42, "title": "Fake Album", "artist": { "name": "Fake Artist" }, "nb_tracks": 1,
        "upc": "000000000042", "release_date": "2020-01-01",
        "tracks": { "data": [{ "id": 1, "title": "Fake Song", "duration": 200, "track_position": 1, "disk_number": 1 }] },
    });
    let listed = album.clone();
    let router = axum::Router::new()
        .route(
            "/search/album",
            get(move || {
                let listed = listed.clone();
                async move { axum::Json(json!({ "data": [listed] })) }
            }),
        )
        .route(
            "/album/42",
            get(move || {
                let album = album.clone();
                async move { axum::Json(album) }
            }),
        )
        .route("/album/42/tracks", get(|| async { axum::Json(json!({ "data": [] })) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

/// A hunt delune hasn't matched to Deezer yet, though it has a tracklist from
/// elsewhere: the automatic hand-over looks it up first, as fetching by hand does,
/// so Deezer still gets it.
#[tokio::test]
async fn a_hunt_without_a_deezer_id_is_looked_up_before_the_integrations() {
    let dir = temp_dir("integrations-lookup");
    let program = downloader(&dir);
    let w = world_at(&dir, &fake_deezer().await).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    let unmatched = Hunt {
        artist: "Fake Artist".into(),
        album: "Fake Album".into(),
        tracks: vec![delune_core::api::HuntTrack {
            disc: 1,
            position: 1,
            title: "Fake Song".into(),
            duration_secs: Some(200),
        }],
        ..crate::quotas::tests::hunt("h1", "sam", 0, HuntStatus::Watching)
    };
    assert_eq!(unmatched.deezer_id, None);
    w.app.hunts.insert(unmatched);
    crate::hunts::fall_back(&w.app, "h1").await;
    let hunt = w.app.hunts.get("h1").unwrap();
    assert_eq!(hunt.deezer_id, Some(42), "looked up on Deezer");
    let job_id = hunt.download_id.expect("handed to Deezer");
    w.until(|w| w.app.downloads.get(&job_id).is_some_and(|j| j.status == JobStatus::Ready)).await;
    assert!(calls(&dir).iter().any(|c| c.starts_with("fetch deezer deezer ")), "{:?}", calls(&dir));

    // One Deezer doesn't know still skips Deezer quietly.
    w.app
        .hunts
        .insert(Hunt { artist: "Nobody".into(), ..crate::quotas::tests::hunt("h2", "sam", 0, HuntStatus::Watching) });
    crate::hunts::fall_back(&w.app, "h2").await;
    w.until(|w| w.app.hunts.get("h2").is_some_and(|h| !h.attempts.is_empty() && h.status == HuntStatus::Watching))
        .await;
    assert_eq!(calls(&dir).iter().filter(|c| c.starts_with("fetch")).count(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// Connecting is the admin's opt-in: a login that checks out switches the service on,
/// one that doesn't leaves it off, turning it off keeps the login, and disconnecting
/// switches it off. Nothing is switched on without a login.
#[tokio::test]
async fn connecting_switches_a_service_on_and_disconnecting_off() {
    let dir = temp_dir("integrations-opt-in");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    let program_path = program.display().to_string();
    assert!(!w.app.integrations.view(Provider::Deezer).enabled, "off by default");
    let (status, refused) =
        w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "enabled": true }))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::CONFLICT, Some("not-connected")));

    // A login that doesn't check out stays off, even when asked to switch on.
    std::fs::write(dir.join("deezer.check"), "Logged in, probably\n").unwrap();
    let body = json!({ "enabled": true, "program": program_path, "credential": DEEZER_LOGIN });
    let (_, failed) = w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(body)).await;
    assert_eq!((failed["enabled"].as_bool(), failed["in_use"].as_bool()), (Some(false), Some(false)), "{failed}");

    std::fs::remove_file(dir.join("deezer.check")).unwrap();
    let connected = connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    assert_eq!(connected["state"], "connected");
    assert_eq!((connected["enabled"].as_bool(), connected["in_use"].as_bool()), (Some(true), Some(true)));
    assert_eq!(w.app.integrations.in_order(), [Provider::Deezer]);

    // Off by hand: still connected, hunts skip it.
    let (_, off) = w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "enabled": false }))).await;
    assert_eq!((off["state"].as_str(), off["enabled"].as_bool()), (Some("connected"), Some(false)));
    assert!(w.app.integrations.in_order().is_empty());
    // A check doesn't switch it back on; only the admin does.
    let (_, checked) = w.json("POST", "/api/v1/integrations/deezer/check", &w.ada, None).await;
    assert_eq!(checked["enabled"], false);
    let (_, on) = w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "enabled": true }))).await;
    assert_eq!(on["in_use"], true);

    let (_, gone) = w.json("DELETE", "/api/v1/integrations/deezer/credential", &w.ada, None).await;
    assert_eq!((gone["enabled"].as_bool(), gone["credential_set"].as_bool()), (Some(false), Some(false)));
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    let (_, emptied) = w.json("PUT", "/api/v1/integrations/qobuz", &w.ada, Some(json!({ "credential": "" }))).await;
    assert_eq!(emptied["enabled"], false, "an empty login disconnects too");
    let _ = std::fs::remove_dir_all(dir);
}

fn fetches(dir: &Path) -> usize {
    calls(dir).iter().filter(|c| c.starts_with("fetch")).count()
}

async fn finished(w: &World, job: &str) -> delune_core::api::DownloadJob {
    w.until(|w| {
        w.app.downloads.get(job).is_some_and(|j| !matches!(j.status, JobStatus::Downloading | JobStatus::Queued))
    })
    .await;
    w.app.downloads.get(job).unwrap()
}

#[tokio::test]
async fn the_daily_limit_never_strands_a_hunt() {
    let dir = temp_dir("integrations-strand");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "per_day": 2 }))).await;
    let ids = ["h1", "h2", "h3", "h4"];
    for id in ids {
        w.app.hunts.insert(waiting(id));
    }
    // All at once: exactly the limit's worth is handed over.
    tokio::join!(
        crate::hunts::fall_back(&w.app, "h1"),
        crate::hunts::fall_back(&w.app, "h2"),
        crate::hunts::fall_back(&w.app, "h3"),
        crate::hunts::fall_back(&w.app, "h4"),
    );
    let (handed, left): (Vec<&str>, Vec<&str>) =
        ids.iter().partition(|id| w.app.hunts.get(id).unwrap().download_id.is_some());
    assert_eq!(handed.len(), 2, "handed {handed:?}");
    for id in &handed {
        let job = w.app.hunts.get(id).unwrap().download_id.unwrap();
        assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    }
    // The rest never ran: still waiting, untried, with no failed job anywhere.
    for id in &left {
        let hunt = w.app.hunts.get(id).unwrap();
        assert_eq!((hunt.status, hunt.download_id.as_deref()), (HuntStatus::Watching, None), "{id}");
        assert!(!hunt.integrations_tried, "{id} was marked tried");
        assert!(hunt.attempts.is_empty(), "{id}: {:?}", hunt.attempts);
    }
    assert!(w.app.downloads.list().iter().all(|j| j.status != JobStatus::Failed));
    assert_eq!(fetches(&dir), 2);
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 2);
    // Still today: nothing more goes.
    crate::hunts::fall_back(&w.app, left[0]).await;
    assert!(w.app.hunts.get(left[0]).unwrap().download_id.is_none());

    // The next day they're handed over.
    w.app.integrations.pass_days(1);
    for id in &left {
        crate::hunts::fall_back(&w.app, id).await;
        let job = w.app.hunts.get(id).unwrap().download_id.expect("handed over the next day");
        assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    }
    assert_eq!(fetches(&dir), 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_service_over_its_limit_gets_the_hunt_on_a_later_day() {
    let dir = temp_dir("integrations-later");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "per_day": 1 }))).await;
    w.app.hunts.insert(waiting("h0"));
    crate::hunts::fall_back(&w.app, "h0").await;
    let job = w.app.hunts.get("h0").unwrap().download_id.unwrap();
    assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);

    // Deezer is used up today: Qobuz alone gets the next one, and misses.
    std::fs::write(dir.join("qobuz.fetch"), "3").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    let missed = finished(&w, &job).await;
    assert!(!missed.error.clone().unwrap_or_default().contains("limit"), "{:?}", missed.error);
    w.until(|w| w.app.hunts.get("h1").unwrap().download_id.is_none()).await;
    let hunt = w.app.hunts.get("h1").unwrap();
    assert_eq!(hunt.status, HuntStatus::Watching);
    assert_eq!(hunt.integrations_waiting, [Provider::Deezer]);
    let services: Vec<String> = calls(&dir).into_iter().filter(|c| c.starts_with("fetch")).collect();
    assert_eq!(services.len(), 2, "{services:?}");
    assert!(services[1].starts_with("fetch qobuz"));

    // Tomorrow Deezer gets it, and Qobuz isn't asked again.
    w.app.integrations.pass_days(1);
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.expect("handed to Deezer the next day");
    assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    let last = calls(&dir).into_iter().filter(|c| c.starts_with("fetch")).collect::<Vec<_>>();
    assert_eq!(last.len(), 3);
    assert!(last[2].starts_with("fetch deezer"));
    assert!(w.app.hunts.get("h1").unwrap().integrations_waiting.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_cancelled_hand_over_gives_its_slot_back() {
    let dir = temp_dir("integrations-giveback");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "per_day": 1 }))).await;
    let turn = w.app.integrations.hold_turn().await;
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    // Taken when it was handed over, before its turn came.
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 1);
    assert!(w.app.downloads.cancel(&job));
    assert_eq!(finished(&w, &job).await.status, JobStatus::Cancelled);
    w.until(|w| w.app.integrations.view(Provider::Deezer).used_today == 0).await;
    // Stopped by a person: it isn't handed to Deezer again by itself.
    w.until(|w| w.app.hunts.get("h1").unwrap().download_id.is_none()).await;
    assert!(w.app.hunts.get("h1").unwrap().integrations_waiting.is_empty());
    drop(turn);
    // The slot it never used goes to the next hunt today.
    w.app.hunts.insert(waiting("h2"));
    crate::hunts::fall_back(&w.app, "h2").await;
    let job = w.app.hunts.get("h2").unwrap().download_id.expect("the slot came back");
    assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    assert_eq!(fetches(&dir), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_failed_check_or_fetch_shows_on_a_connected_service() {
    let dir = temp_dir("integrations-shows");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    // A check that breaks: still connected, answered 200, saying why.
    std::fs::write(dir.join("deezer.check-exit"), "1").unwrap();
    let (status, checked) = w.json("POST", "/api/v1/integrations/deezer/check", &w.ada, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(checked["state"], "connected", "{checked}");
    assert!(checked["last_error"].as_str().unwrap().contains("check broke on deezer"), "{checked}");
    // A good check clears it.
    std::fs::remove_file(dir.join("deezer.check-exit")).unwrap();
    let (_, checked) = w.json("POST", "/api/v1/integrations/deezer/check", &w.ada, None).await;
    assert_eq!(checked["last_error"], Value::Null, "{checked}");

    // A fetch that fails says why on the integration too.
    std::fs::write(dir.join("deezer.fetch"), "1").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    assert_eq!(finished(&w, &job).await.status, JobStatus::Failed);
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert_eq!(deezer.state, delune_core::api::IntegrationState::Connected);
    assert!(deezer.last_error.as_deref().unwrap_or_default().contains("Deezer stopped (exit 1)"), "{deezer:?}");
    // A good fetch clears it.
    std::fs::remove_file(dir.join("deezer.fetch")).unwrap();
    w.app.hunts.insert(waiting("h2"));
    crate::hunts::fall_back(&w.app, "h2").await;
    let job = w.app.hunts.get("h2").unwrap().download_id.unwrap();
    assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    assert_eq!(w.app.integrations.view(Provider::Deezer).last_error, None);

    // A program that isn't installed says so, and uses up no slot.
    let used = w.app.integrations.view(Provider::Deezer).used_today;
    let gone = dir.join("not-here").join("delune-rip").display().to_string();
    w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(json!({ "program": gone }))).await;
    w.app.hunts.insert(waiting("h3"));
    crate::hunts::fall_back(&w.app, "h3").await;
    let job = w.app.hunts.get("h3").unwrap().download_id.unwrap();
    assert_eq!(finished(&w, &job).await.status, JobStatus::Failed);
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert_eq!(deezer.used_today, used);
    assert!(deezer.last_error.as_deref().unwrap_or_default().contains("isn't installed"), "{deezer:?}");
    // It isn't handed to Deezer again and again meanwhile.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, used);
    assert!(w.app.hunts.get("h3").unwrap().integrations_waiting.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

const NEW_DEEZER_LOGIN: &str = "fake-arl-new-fedcba9876543210";

#[tokio::test]
async fn a_fetch_queued_before_a_disconnect_never_runs() {
    let dir = temp_dir("integrations-queued-forget");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    let turn = w.app.integrations.hold_turn().await;
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    // Disconnected while it waits its turn (let it get there first).
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(w.call("DELETE", "/api/v1/integrations/deezer/credential", Some(&w.ada), None).await.0, StatusCode::OK);
    drop(turn);
    finished(&w, &job).await;
    assert_eq!(fetches(&dir), 0, "{:?}", calls(&dir));
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 0, "its slot came back");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_refused_login_stops_the_fetches_queued_behind_it() {
    let dir = temp_dir("integrations-queued-refused");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    std::fs::write(dir.join("deezer.fetch"), "77").unwrap();
    let turn = w.app.integrations.hold_turn().await;
    let ids = ["h1", "h2", "h3"];
    for id in ids {
        w.app.hunts.insert(waiting(id));
        crate::hunts::fall_back(&w.app, id).await;
    }
    let jobs: Vec<String> = ids.iter().map(|id| w.app.hunts.get(id).unwrap().download_id.unwrap()).collect();
    drop(turn);
    for job in &jobs {
        finished(&w, job).await;
    }
    // Deezer was asked once; the refusal kept the rest from trying the same login.
    assert_eq!(fetches(&dir), 1, "{:?}", calls(&dir));
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_stale_refusal_leaves_a_new_login_connected() {
    let dir = temp_dir("integrations-stale-refusal");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    // The old login's fetch is slow, then refused.
    std::fs::write(dir.join("deezer.slow"), DEEZER_LOGIN).unwrap();
    std::fs::write(dir.join("deezer.fetch"), "77").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    w.until(|_| fetches(&dir) == 1).await;
    // Reconnected while it runs.
    let saved = connect(&w, "deezer", &program, NEW_DEEZER_LOGIN).await;
    assert_eq!(saved["state"], "connected", "{saved}");
    finished(&w, &job).await;
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert_eq!(deezer.state, delune_core::api::IntegrationState::Connected, "{deezer:?}");
    assert_eq!(w.app.integrations.credential(Provider::Deezer).as_deref(), Some(NEW_DEEZER_LOGIN));
    let inbox = w.app.notifications.inbox("ada");
    assert!(inbox.items.iter().all(|n| n.kind != NotificationKind::ServerProblem), "nobody is told it expired");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_refreshed_login_from_an_older_one_is_dropped() {
    let dir = temp_dir("integrations-stale-refresh");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    let stale = "fake-refreshed-stale-token";
    for reconnect in [false, true] {
        connect(&w, "deezer", &program, DEEZER_LOGIN).await;
        std::fs::write(dir.join("deezer.slow"), DEEZER_LOGIN).unwrap();
        std::fs::write(dir.join("deezer.fetch-refresh"), stale).unwrap();
        let id = if reconnect { "h2" } else { "h1" };
        w.app.hunts.insert(waiting(id));
        let before = fetches(&dir);
        crate::hunts::fall_back(&w.app, id).await;
        let job = w.app.hunts.get(id).unwrap().download_id.unwrap();
        w.until(|_| fetches(&dir) == before + 1).await;
        std::fs::remove_file(dir.join("deezer.fetch-refresh")).unwrap();
        if reconnect {
            connect(&w, "deezer", &program, NEW_DEEZER_LOGIN).await;
        } else {
            let path = "/api/v1/integrations/deezer/credential";
            assert_eq!(w.call("DELETE", path, Some(&w.ada), None).await.0, StatusCode::OK);
        }
        finished(&w, &job).await;
        let kept = w.app.integrations.credential(Provider::Deezer);
        let wanted = reconnect.then_some(NEW_DEEZER_LOGIN);
        assert_eq!(kept.as_deref(), wanted, "reconnect: {reconnect}");
        std::fs::remove_file(dir.join("deezer.slow")).unwrap();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_stale_check_after_a_reconnect_is_dropped() {
    let dir = temp_dir("integrations-stale-check");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    // The old login's check is slow, then refused.
    std::fs::write(dir.join("deezer.slow"), DEEZER_LOGIN).unwrap();
    let old_check = w.json("POST", "/api/v1/integrations/deezer/check", &w.ada, None);
    let reconnect = async {
        w.until(|_| calls(&dir).len() == 2).await;
        connect(&w, "deezer", &program, NEW_DEEZER_LOGIN).await
    };
    let ((_, _), saved) = tokio::join!(old_check, reconnect);
    assert_eq!(saved["state"], "connected", "{saved}");
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert_eq!(deezer.state, delune_core::api::IntegrationState::Connected, "{deezer:?}");
    assert_eq!(deezer.last_error, None);
    assert_eq!(w.app.integrations.credential(Provider::Deezer).as_deref(), Some(NEW_DEEZER_LOGIN));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_hunt_that_moved_on_during_the_hand_over_is_not_marked_tried() {
    let dir = temp_dir("integrations-moved-on");
    let program = downloader(&dir);
    // A Deezer that takes its time answering, so the hunt can move on meanwhile.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                drop(socket);
            });
        }
    });
    let w = world_at(&dir, &slow).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    w.app.hunts.insert(waiting("h1"));
    let moved_on = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        w.app.hunts.update("h1", |h| h.download_id = Some("someone-else".into()));
    };
    tokio::join!(crate::hunts::fall_back(&w.app, "h1"), moved_on);
    let hunt = w.app.hunts.get("h1").unwrap();
    assert_eq!(hunt.download_id.as_deref(), Some("someone-else"));
    assert!(!hunt.integrations_tried, "the integrations never got it");
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 0);
    // Once it's waiting again, they do.
    w.app.hunts.update("h1", |h| h.download_id = None);
    crate::hunts::fall_back(&w.app, "h1").await;
    assert!(w.app.hunts.get("h1").unwrap().download_id.is_some_and(|j| j != "someone-else"));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn hunts_a_refused_login_held_up_reach_it_after_a_reconnect() {
    let dir = temp_dir("integrations-refused-back");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    std::fs::write(dir.join("deezer.fetch"), "77").unwrap();
    let turn = w.app.integrations.hold_turn().await;
    let ids = ["h1", "h2", "h3"];
    for id in ids {
        w.app.hunts.insert(waiting(id));
        crate::hunts::fall_back(&w.app, id).await;
    }
    let jobs: Vec<String> = ids.iter().map(|id| w.app.hunts.get(id).unwrap().download_id.unwrap()).collect();
    drop(turn);
    for job in &jobs {
        finished(&w, job).await;
    }
    for id in ids {
        w.until(|w| w.app.hunts.get(id).unwrap().download_id.is_none()).await;
        assert_eq!(w.app.hunts.get(id).unwrap().integrations_waiting, [Provider::Deezer], "{id}");
    }
    // Still refused: nobody asks Deezer again.
    for id in ids {
        crate::hunts::fall_back(&w.app, id).await;
        assert!(w.app.hunts.get(id).unwrap().download_id.is_none(), "{id}");
    }
    assert_eq!(fetches(&dir), 1);

    // Reconnected: every one of them reaches Deezer.
    std::fs::remove_file(dir.join("deezer.fetch")).unwrap();
    connect(&w, "deezer", &program, NEW_DEEZER_LOGIN).await;
    for id in ids {
        crate::hunts::fall_back(&w.app, id).await;
        let job = w.app.hunts.get(id).unwrap().download_id.expect("handed to Deezer after the reconnect");
        assert_eq!(finished(&w, &job).await.status, JobStatus::Ready, "{id}");
    }
    assert_eq!(fetches(&dir), 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn fetching_by_hand_that_finds_it_busy_leaves_the_hunt_unmarked() {
    let dir = temp_dir("integrations-hand-busy");
    let program = downloader(&dir);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(600)).await;
                drop(socket);
            });
        }
    });
    let w = world_at(&dir, &slow).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    w.app.hunts.insert(waiting("h1"));
    let moved_on = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        w.app.hunts.update("h1", |h| h.download_id = Some("someone-else".into()));
    };
    let (answer, ()) =
        tokio::join!(w.call("POST", "/api/v1/hunts/h1/integrations/deezer", Some(&w.ada), None), moved_on);
    assert_eq!(answer.0, StatusCode::CONFLICT, "{}", answer.1);
    let hunt = w.app.hunts.get("h1").unwrap();
    assert!(!hunt.integrations_tried, "it was never handed over");
    assert_eq!(w.app.integrations.view(Provider::Deezer).used_today, 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_login_that_no_longer_opens_needs_reconnecting() {
    let dir = temp_dir("integrations-lost-key");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    assert!(w.app.integrations.view(Provider::Deezer).in_use);
    // The key file is lost: the saved login can't be opened after a restart.
    std::fs::remove_file(dir.join("integrations.secret")).unwrap();
    let reopened = crate::integrations::Integrations::open(&w.app.db, &dir);
    let deezer = reopened.view(Provider::Deezer);
    assert_eq!(deezer.state, delune_core::api::IntegrationState::NeedsReconnect, "{deezer:?}");
    assert!(!deezer.in_use && deezer.account.is_none(), "{deezer:?}");
    assert!(deezer.last_error.is_some());
    assert!(reopened.in_order().is_empty(), "hunts skip it");
    assert!(!reopened.policy().search_order().contains(&Provider::Deezer));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_service_refused_then_passed_over_still_gets_the_hunt_after_a_reconnect() {
    let dir = temp_dir("integrations-refused-two");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    connect(&w, "qobuz", &program, QOBUZ_LOGIN).await;
    // Qobuz has no room today: Deezer alone gets the hunt, and refuses the login.
    w.json("PUT", "/api/v1/integrations/qobuz", &w.ada, Some(json!({ "per_day": 0 }))).await;
    std::fs::write(dir.join("deezer.fetch"), "77").unwrap();
    std::fs::write(dir.join("qobuz.fetch"), "3").unwrap();
    w.app.hunts.insert(waiting("h1"));
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.unwrap();
    finished(&w, &job).await;
    w.until(|w| w.app.hunts.get("h1").unwrap().download_id.is_none()).await;
    assert_eq!(w.app.hunts.get("h1").unwrap().integrations_waiting, [Provider::Deezer, Provider::Qobuz]);
    // Qobuz has room again: it alone gets the hunt (Deezer needs reconnecting), and misses.
    w.json("PUT", "/api/v1/integrations/qobuz", &w.ada, Some(json!({ "per_day": 5 }))).await;
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.expect("handed to Qobuz");
    finished(&w, &job).await;
    w.until(|w| w.app.hunts.get("h1").unwrap().download_id.is_none()).await;
    assert_eq!(w.app.hunts.get("h1").unwrap().integrations_waiting, [Provider::Deezer], "Deezer still waits");
    // Reconnected: Deezer gets it.
    std::fs::remove_file(dir.join("deezer.fetch")).unwrap();
    connect(&w, "deezer", &program, NEW_DEEZER_LOGIN).await;
    crate::hunts::fall_back(&w.app, "h1").await;
    let job = w.app.hunts.get("h1").unwrap().download_id.expect("handed to Deezer after the reconnect");
    assert_eq!(finished(&w, &job).await.status, JobStatus::Ready);
    let deezer_fetches = calls(&dir).iter().filter(|c| c.starts_with("fetch deezer")).count();
    assert_eq!(deezer_fetches, 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn an_integration_fetch_cut_off_or_removed_goes_back_to_its_services() {
    // Before the restart: two hunts handed to Deezer, waiting their turn.
    let before = temp_dir("integrations-cut-off-before");
    let program = downloader(&before);
    let w = world_in(&before).await;
    connect(&w, "deezer", &program, DEEZER_LOGIN).await;
    let turn = w.app.integrations.hold_turn().await;
    let mut saved = Vec::new();
    for id in ["h1", "h2"] {
        w.app.hunts.insert(waiting(id));
        crate::hunts::fall_back(&w.app, id).await;
        let hunt = w.app.hunts.get(id).unwrap();
        let job = w.app.downloads.get(hunt.download_id.as_deref().unwrap()).unwrap();
        assert_eq!(hunt.integrations_waiting, [Provider::Deezer]);
        saved.push((hunt, job));
    }
    drop(turn);

    // After it: h1's fetch was cut off by the restart, h2's was removed from Downloads.
    let dir = temp_dir("integrations-cut-off");
    let program = downloader(&dir);
    let after = world_in(&dir).await;
    connect(&after, "deezer", &program, DEEZER_LOGIN).await;
    let (h1, mut cut_off) = saved.remove(0);
    let (h2, _) = saved.remove(0);
    cut_off.status = JobStatus::Failed;
    cut_off.error = Some("delune restarted before this finished. Fetch it again.".into());
    after.app.downloads.insert_checked(cut_off.clone(), None);
    after.app.hunts.insert(h1);
    after.app.hunts.insert(h2.clone());
    crate::hunts::reconcile(&after.app);
    // Neither ran, so both go back to Deezer, once each.
    for (id, old) in [("h1", cut_off.id.clone()), ("h2", h2.download_id.clone().unwrap())] {
        after.until(|w| w.app.hunts.get(id).unwrap().download_id.as_ref().is_some_and(|j| *j != old)).await;
        let job = after.app.hunts.get(id).unwrap().download_id.unwrap();
        assert_eq!(finished(&after, &job).await.status, JobStatus::Ready, "{id}");
        assert!(after.app.hunts.get(id).unwrap().integrations_waiting.is_empty(), "{id}");
    }
    assert_eq!(fetches(&dir), 2);
    let _ = std::fs::remove_dir_all(before);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn a_disconnect_during_the_connect_check_leaves_it_off() {
    let dir = temp_dir("integrations-connect-race");
    let program = downloader(&dir);
    let w = world_in(&dir).await;
    std::fs::write(dir.join("deezer.check-sleep"), "0.5").unwrap();
    let body = json!({ "program": program.display().to_string(), "credential": DEEZER_LOGIN });
    let connecting = w.json("PUT", "/api/v1/integrations/deezer", &w.ada, Some(body));
    let disconnect = async {
        w.until(|_| !calls(&dir).is_empty()).await;
        w.call("DELETE", "/api/v1/integrations/deezer/credential", Some(&w.ada), None).await
    };
    let (_, (status, _)) = tokio::join!(connecting, disconnect);
    assert_eq!(status, StatusCode::OK);
    let deezer = w.app.integrations.view(Provider::Deezer);
    assert!(!deezer.enabled && !deezer.credential_set, "{deezer:?}");
    let _ = std::fs::remove_dir_all(dir);
}
