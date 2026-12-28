//! # delune-tui
//!
//! The terminal client. It is a *client*: everything it shows comes from a delune
//! server over the same HTTP API the web UI uses, so you can run it on your laptop
//! against the server next to Navidrome.
//!
//! Architecture follows the usual ratatui shape — a single [`App`] state, a pure
//! `ui::draw` function, and an event loop that merges key presses with messages
//! from background tasks over a channel. Background tasks never touch the terminal.

mod api;
pub mod app;
pub mod auth;
pub mod cli;
pub mod connect;
pub mod matching;
pub mod reports;
pub mod setup;
mod sse;
mod tasks;
mod ui;

use std::time::{Duration, Instant};

use anyhow::Result;
use crossterm::event::{self, Event, KeyEventKind};
use tokio::sync::mpsc;

use app::{Action, is_link};
pub use app::{App, Connection, Screen};

/// Why the TUI stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exit {
    /// The person quit.
    Quit,
    /// The server stopped accepting the session; sign in again.
    SignedOut,
}

/// How pictures are drawn. Real images only in terminals known to show them (asking an
/// unknown terminal can pick a protocol it then ignores, leaving blank space); coloured
/// blocks everywhere else. `DELUNE_TUI_IMAGES` = `images`, `blocks` or `off` overrides.
fn picker() -> Option<ratatui_image::picker::Picker> {
    use ratatui_image::picker::Picker;
    let env = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
    match env("DELUNE_TUI_IMAGES").as_str() {
        "off" | "none" => return None,
        "blocks" => return Some(Picker::halfblocks()),
        "images" => return Picker::from_query_stdio().ok().or_else(|| Some(Picker::halfblocks())),
        _ => {}
    }
    let program = env("TERM_PROGRAM");
    let term = env("TERM");
    let capable = ["kitty", "wezterm", "ghostty", "iterm.app", "konsole", "foot", "rio", "warpterminal"]
        .iter()
        .any(|t| program.contains(t) || term.contains(t))
        || std::env::var_os("KITTY_WINDOW_ID").is_some()
        || std::env::var_os("WEZTERM_EXECUTABLE").is_some()
        || std::env::var_os("GHOSTTY_RESOURCES_DIR").is_some()
        || std::env::var_os("KONSOLE_VERSION").is_some();
    if capable {
        Picker::from_query_stdio().ok().or_else(|| Some(Picker::halfblocks()))
    } else {
        Some(Picker::halfblocks())
    }
}

/// How long keys must stop before covers load and show.
const SETTLE: Duration = Duration::from_millis(150);

fn perform(app: &mut App, cx: &tasks::Context, action: Action) {
    match action {
        Action::None => {}
        Action::StartSearch(query) => {
            app.begin_search(&query);
            if !is_link(&query) && query.chars().count() >= 2 {
                tasks::perform(Action::Catalog(query.clone()), cx);
            }
            app.search_task = Some(tokio::spawn(tasks::stream_search(cx.clone(), query)));
        }
        action => tasks::perform(action, cx),
    }
}

/// Run the TUI against `server_url` until the user quits or the session ends.
///
/// Blocks the calling thread on the terminal event loop, and must be called from
/// inside a multi-threaded Tokio runtime so background tasks keep running.
///
/// # Errors
///
/// When the terminal can't be drawn to or read from.
pub fn run(server_url: String, http: &reqwest::Client) -> Result<Exit> {
    let base = server_url.trim_end_matches('/').to_owned();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let cx = tasks::Context::new(http.clone(), base, tx);
    tasks::start(&cx);

    let mut terminal = ratatui::init();
    let mut app = App::new(server_url);
    app.canvas.get_mut().picker = picker();
    let mut last_key: Option<Instant> = None;
    let result = loop {
        if let Err(e) = terminal.draw(|frame| ui::draw(frame, &app)) {
            break Err(e.into());
        }
        while let Ok(msg) = rx.try_recv() {
            app.on_message(msg);
        }
        if app.signed_out {
            break Ok(Exit::SignedOut);
        }
        app.want_selected_cover();
        let mut actions = std::mem::take(&mut app.effects);
        actions.extend(app.lookups_wanted());
        if app.screen == app::Screen::Review {
            actions.push(app.report_to_load());
        }
        for action in actions {
            perform(&mut app, &cx, action);
        }
        // Wait briefly for input, then take everything already queued before drawing
        // again, so held keys don't pile up and keep the screen moving once let go.
        let mut timeout = Duration::from_millis(80);
        let mut failed = None;
        for _ in 0..256 {
            match event::poll(timeout) {
                Ok(true) => match event::read() {
                    Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                        last_key = Some(Instant::now());
                        let action = app.on_key(key.code, key.modifiers);
                        if !matches!(action, Action::None) {
                            app.notice = None;
                        }
                        perform(&mut app, &cx, action);
                        if app.should_quit {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        failed = Some(e);
                        break;
                    }
                },
                Ok(false) => break,
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
            timeout = Duration::ZERO;
        }
        if let Some(e) = failed {
            break Err(e.into());
        }
        app.moving = last_key.is_some_and(|at| at.elapsed() < SETTLE);
        if app.should_quit {
            break Ok(Exit::Quit);
        }
    };
    if let Some(task) = app.search_task.take() {
        task.abort();
    }
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::app::{Focus, Loadable, Message, Page, SearchState};
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};
    use delune_core::api::{
        AlbumInfo, AlbumTrack, Candidate, CandidateFile, DownloadJob, JobStatus, LibraryMatch, LibraryState,
        LibraryTrack, ReviewReport, ReviewState, SearchEvent,
    };
    use delune_core::{Codec, Quality};

    fn press(app: &mut App, code: KeyCode) -> Action {
        app.on_key(code, KeyModifiers::NONE)
    }

    fn candidate(id: &str, quality: Quality) -> Candidate {
        Candidate {
            id: id.into(),
            username: "peer".into(),
            folder: format!("music\\Boards of Canada\\{id}"),
            title: id.into(),
            parent: Some("Boards of Canada".into()),
            files: vec![CandidateFile {
                path: "01 Sixtyniner.flac".into(),
                name: "01 Sixtyniner.flac".into(),
                size: 1,
                audio: true,
                quality: Some(quality),
                quality_label: None,
                duration_secs: Some(300),
            }],
            audio_files: 1,
            total_bytes: 1,
            duration_secs: None,
            quality: Some(quality),
            quality_label: Some(quality.to_string()),
            quality_rank: quality.rank(),
            mixed_quality: false,
            has_cover: false,
            free_slot: true,
            avg_speed: 1,
            queue_length: 0,
            peer: None,
        }
    }

    fn job(id: &str, status: JobStatus) -> DownloadJob {
        DownloadJob {
            id: id.into(),
            username: "peer".into(),
            folder: format!("music\\{id}"),
            title: format!("Album {id}"),
            parent: Some("Boards of Canada".into()),
            created_at: 0,
            status,
            files: vec![delune_core::api::JobFile {
                path: r"music\Twoism\01 Sixtyniner.flac".into(),
                name: "01 Sixtyniner.flac".into(),
                size: 100,
                status: delune_core::api::FileStatus::Transferring,
                bytes: 40,
                place_in_queue: None,
                error: None,
            }],
            bytes: 40,
            total_bytes: 100,
            review: ReviewState::Waiting,
            requested_by: None,
            imported_to: None,
            imported_at: None,
            priority: 0,
            waiting_for_slot: None,
            error: None,
            hunt_id: None,
            faults_accepted: false,
            join_to: None,
            put_after: None,
            finding_another: false,
            last_line: None,
            target_album: None,
            import_queued: false,
            import_error: None,
        }
    }

    fn report() -> ReviewReport {
        ReviewReport {
            album_artist: "Boards of Canada".into(),
            album: "Twoism".into(),
            year: Some(1995),
            tracks: vec![],
            cover: None,
            warnings: vec![],
            conflicts: vec![],
            library_dir: None,
            blocked_reason: None,
            faults: Vec::new(),
            maybe_rest_of: None,
            put_after: None,
        }
    }

    #[test]
    fn typing_enter_and_escape() {
        let mut app = App::new("http://localhost:7474");
        for c in "ok computer".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(press(&mut app, KeyCode::Enter), Action::StartSearch("ok computer".into()));
        app.on_key(KeyCode::Char('w'), KeyModifiers::CONTROL);
        assert_eq!(app.query, "ok ", "ctrl-w deletes a word");
        press(&mut app, KeyCode::Esc);
        assert!(app.query.is_empty() && !app.should_quit, "first Esc clears the query");
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None, "empty query doesn't search");
        press(&mut app, KeyCode::Esc);
        assert!(!app.should_quit, "Esc never quits");
        // Screens switch even while typing.
        press(&mut app, KeyCode::F(2));
        assert_eq!(app.screen, app::Screen::Downloads);
        app.on_key(KeyCode::Char('3'), KeyModifiers::ALT);
        assert_eq!(app.screen, app::Screen::Review);
        press(&mut app, KeyCode::Char('1'));
        assert_eq!(app.screen, app::Screen::Search);
        // Searching hands the keys to the results, so 2 switches screens straight away.
        app.begin_search("ok computer");
        assert_eq!(app.focus, Focus::Results);
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.screen, app::Screen::Downloads);
        press(&mut app, KeyCode::Char('q'));
        assert!(app.should_quit, "q quits");
    }

    #[test]
    fn downloading_warns_about_what_you_already_have() {
        let mut app = App::new("x");
        app.on_search_event(SearchEvent::Candidates {
            items: vec![candidate("Twoism", Quality::lossless(Codec::Flac, 16, 44_100))],
        });
        press(&mut app, KeyCode::Char('1'));
        assert_eq!(app.query, "1", "digits type into the search box");
        press(&mut app, KeyCode::Down);
        assert_eq!(app.focus, Focus::Results);
        assert!(matches!(press(&mut app, KeyCode::Char('d')), Action::Download(c) if c.id == "Twoism"));

        // The library lookup runs for visible rows, once.
        let wanted = app.lookups_wanted();
        assert!(
            matches!(&wanted[..], [Action::Library { album, artist: Some(a), .. }] if album == "Twoism" && a == "Boards of Canada")
        );
        assert!(app.lookups_wanted().is_empty());
        let Action::Library { key, .. } = &wanted[0] else { unreachable!() };
        app.on_message(Message::Library(
            key.clone(),
            LibraryMatch {
                state: LibraryState::InLibrary,
                album: Some("Twoism".into()),
                artist: None,
                year: None,
                tracks: vec![LibraryTrack {
                    title: "Sixtyniner".into(),
                    track: Some(1),
                    disc: None,
                    duration_secs: None,
                }],
                quality_label: Some("FLAC 16/44.1".into()),
                quality: None,
                navidrome_link: None,
            },
        ));
        assert_eq!(app.mark_for(&app.results[0].clone()), Some(matching::Mark::InLibrary));
        assert_eq!(press(&mut app, KeyCode::Char('d')), Action::None, "asks first");
        assert!(app.confirm.as_ref().is_some_and(|c| c.prompt.contains("already in your library as FLAC")));
        assert!(matches!(press(&mut app, KeyCode::Char('y')), Action::Download(_)));

        // Already downloading this copy: just says so.
        let mut active = job("x", JobStatus::Downloading);
        active.folder.clone_from(&app.results[0].folder);
        app.on_message(Message::Jobs(vec![active]));
        assert!(matches!(app.mark_for(&app.results[0].clone()), Some(matching::Mark::Downloading(_))));
        assert_eq!(press(&mut app, KeyCode::Char('d')), Action::None);
        assert!(app.confirm.is_none() && app.notice.is_some());
    }

    #[test]
    fn opening_albums_and_artists() {
        let mut app = App::new("x");
        app.on_search_event(SearchEvent::Candidates {
            items: vec![candidate("Twoism", Quality::lossless(Codec::Flac, 16, 44_100))],
        });
        app.focus = Focus::Results;
        // Enter opens that person's folder: its tracks, ticked, ready to download.
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        assert!(matches!(app.pages.last(), Some(Page::Release { .. })));
        assert!(matches!(app.effects.as_slice(), [Action::Cover { album, .. }] if album == "Twoism"));
        assert!(matches!(press(&mut app, KeyCode::Char('d')), Action::Download(c) if c.id == "Twoism"));
        // i shows the album's catalogue page, which can still download that copy.
        let Action::Album { key, artist, title } = press(&mut app, KeyCode::Char('i')) else {
            panic!("opens the album")
        };
        assert_eq!((artist.as_deref(), title.as_str()), (Some("Boards of Canada"), "Twoism"));
        assert_eq!(app.focus, Focus::Page);
        assert!(matches!(press(&mut app, KeyCode::Char('d')), Action::Download(c) if c.id == "Twoism"));
        app.on_message(Message::Album(
            key,
            Ok(AlbumInfo {
                title: "Twoism".into(),
                artist: Some("Boards of Canada".into()),
                year: Some(1995),
                cover: None,
                tracks: vec![AlbumTrack {
                    position: 1,
                    title: "Sixtyniner".into(),
                    artist: None,
                    duration_secs: None,
                    deezer_id: None,
                }],
                in_library: LibraryMatch {
                    state: LibraryState::NotInLibrary,
                    album: None,
                    artist: None,
                    year: None,
                    tracks: vec![],
                    quality_label: None,
                    quality: None,
                    navidrome_link: None,
                },
            }),
        ));
        assert!(matches!(app.pages.last(), Some(Page::Album { info: Loadable::Ready(_), .. })));
        assert_eq!(press(&mut app, KeyCode::Char('a')), Action::Artist("Boards of Canada".into()));
        assert_eq!(app.pages.len(), 3, "folder, album, artist");
        press(&mut app, KeyCode::Esc);
        assert_eq!(
            press(&mut app, KeyCode::Char('s')),
            Action::StartSearch("Boards of Canada Twoism".into()),
            "s searches Soulseek for the album"
        );
        press(&mut app, KeyCode::Esc);
        assert!(matches!(app.pages.last(), Some(Page::Release { .. })), "back to the folder");
        press(&mut app, KeyCode::Esc);
        assert!(app.pages.is_empty());
        assert_eq!(app.focus, Focus::Results, "closing the last page returns to the results");
    }

    #[test]
    fn the_best_result_stays_selected_until_you_move() {
        let mut app = App::new("x");
        app.begin_search("twoism");
        let lossy = Quality::lossy(Codec::Mp3, 320);
        let lossless = Quality::lossless(Codec::Flac, 16, 44_100);
        app.on_search_event(SearchEvent::Candidates { items: vec![candidate("mp3", lossy)] });
        app.on_search_event(SearchEvent::Candidates { items: vec![candidate("flac", lossless)] });
        assert_eq!((app.selected, app.results[0].id.as_str()), (0, "flac"), "the list stays at the top");
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected_candidate().unwrap().id, "mp3");
        let hires = Quality::lossless(Codec::Flac, 24, 96_000);
        app.on_search_event(SearchEvent::Candidates { items: vec![candidate("hires", hires)] });
        assert_eq!(app.selected_candidate().unwrap().id, "mp3", "a chosen row stays chosen");
        app.begin_search("again");
        assert!(!app.browsed);
    }

    #[test]
    fn downloads_group_and_act() {
        let mut app = App::new("x");
        let mut waiting = job("w", JobStatus::Queued);
        waiting.waiting_for_slot = Some(2);
        app.on_message(Message::Jobs(vec![
            job("done", JobStatus::Imported),
            job("b", JobStatus::Cancelled),
            waiting,
            job("a", JobStatus::Downloading),
        ]));
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.query, "2", "the search box has the keys at first");
        app.query.clear();
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.focus, Focus::Input, "nothing to move to yet");
        app.focus = Focus::Results;
        press(&mut app, KeyCode::Char('2'));
        assert_eq!(app.screen, Screen::Downloads);
        let order: Vec<&str> = app.download_list().iter().map(|j| j.id.as_str()).collect();
        assert_eq!(order, ["a", "w", "b"], "active first, imported hidden");
        assert_eq!(press(&mut app, KeyCode::Char('s')), Action::Stop("a".into()));
        press(&mut app, KeyCode::Down);
        assert_eq!(press(&mut app, KeyCode::Char('p')), Action::Prioritise("w".into()));
        press(&mut app, KeyCode::Down);
        assert_eq!(press(&mut app, KeyCode::Char('s')), Action::Resume("b".into()));

        assert_eq!(press(&mut app, KeyCode::Char('x')), Action::None);
        assert!(app.confirm.is_some(), "removing asks first");
        assert_eq!(press(&mut app, KeyCode::Char('n')), Action::None);
        assert!(app.confirm.is_none());
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(press(&mut app, KeyCode::Char('y')), Action::Remove("b".into()));

        assert_eq!(
            press(&mut app, KeyCode::Char('f')),
            Action::StartSearch("Boards of Canada Album b".into()),
            "f looks for another copy"
        );
        assert_eq!(app.screen, Screen::Search);

        press(&mut app, KeyCode::Char('2'));
        press(&mut app, KeyCode::Char('i'));
        assert_eq!(app.download_list().len(), 4, "i shows imported albums too");

        // A newer list keeps the same job selected.
        app.job_selected = 0;
        app.on_message(Message::Jobs(vec![job("new", JobStatus::Downloading), job("a", JobStatus::Downloading)]));
        assert_eq!(app.download_list()[app.job_selected].id, "a");
    }

    #[test]
    fn review_waits_for_checks_before_importing() {
        let mut app = App::new("x");
        let mut ready = job("r", JobStatus::Ready);
        ready.review = ReviewState::Ready;
        app.on_message(Message::Jobs(vec![ready, job("old", JobStatus::Imported)]));
        assert_eq!(press(&mut app, KeyCode::Esc), Action::None);
        app.focus = Focus::Results;
        assert_eq!(press(&mut app, KeyCode::Char('3')), Action::LoadReport("r".into()));
        assert_eq!(app.review_list().len(), 2, "recent imports are listed after");
        press(&mut app, KeyCode::Char('i'));
        assert!(app.notice.as_ref().is_some_and(|n| n.bad), "can't import before the report arrives");

        app.on_message(Message::Report("r".into(), Ok(report())));
        press(&mut app, KeyCode::Char('i'));
        assert_eq!(press(&mut app, KeyCode::Char('y')), Action::Import("r".into()));

        // Someone who can't import their own downloads is told why.
        app.me = Some(delune_core::api::Me {
            username: "sam".into(),
            admin: false,
            permissions: delune_core::api::Permissions::MEMBER,
            role: delune_core::api::Role::Member,
            quota: delune_core::api::Quota::default(),
            albums_today: 0,
            active: 0,
            can_import: false,
            mode: delune_core::api::AuthMode::Navidrome,
            appearance: delune_core::api::Appearance::default(),
            preferences: delune_core::api::Preferences::default(),
            avatar: None,
            token: None,
            external: None,
            integrations: Vec::new(),
        });
        assert_eq!(press(&mut app, KeyCode::Char('i')), Action::None);
        assert!(app.confirm.is_none());
        assert!(app.notice.as_ref().is_some_and(|n| n.text.contains("admin")));
    }

    #[test]
    fn a_refused_session_ends_the_run() {
        let mut app = App::new("x");
        app.on_message(Message::SignedOut);
        assert!(app.signed_out);
    }

    #[test]
    fn covers_wait_until_scrolling_stops() {
        let mut app = App::new(String::new());
        app.screen = app::Screen::Search;
        app.begin_search("twoism");
        app.on_search_event(SearchEvent::Candidates {
            items: vec![candidate("Twoism", Quality::lossless(Codec::Flac, 16, 44_100))],
        });
        app.moving = true;
        app.want_selected_cover();
        assert!(app.effects.is_empty(), "nothing is fetched mid-scroll");
        app.moving = false;
        app.want_selected_cover();
        assert!(matches!(app.effects.as_slice(), [Action::Cover { .. }]));
    }

    #[test]
    fn renders_every_screen_at_several_sizes() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new("http://localhost:7474");
        let mut ready = job("r", JobStatus::Ready);
        ready.review = ReviewState::Ready;
        app.on_message(Message::Jobs(vec![job("a", JobStatus::Downloading), ready, job("i", JobStatus::Imported)]));
        app.on_message(Message::Report("r".into(), Ok(report())));
        app.on_search_event(SearchEvent::Started { query: "twoism".into(), timeout_secs: 20, corrected_from: None });
        app.on_search_event(SearchEvent::Candidates {
            items: vec![candidate("Twoism", Quality::lossless(Codec::Flac, 24, 96_000))],
        });
        app.catalog = vec![super::app::CatalogItem::Artist(delune_core::api::ArtistHit {
            name: "Boards of Canada".into(),
            picture: None,
            listeners: Some(1_200_000),
        })];
        for (width, height) in [(120, 36), (80, 24), (60, 16)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            for screen in [Screen::Search, Screen::Downloads, Screen::Review] {
                app.screen = screen;
                app.help = screen == Screen::Review && width == 120;
                terminal.draw(|frame| ui::draw(frame, &app)).unwrap();
                let text: String =
                    terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
                if std::env::var_os("DELUNE_PRINT_SCREENS").is_some() {
                    for row in text.chars().collect::<Vec<_>>().chunks(usize::from(width)) {
                        println!("{}", row.iter().collect::<String>());
                    }
                }
                assert!(text.contains("Search"), "the header lists the screens at {width}x{height}");
                if screen == Screen::Downloads && width >= 80 {
                    assert!(text.contains("Album a"), "{text}");
                }
            }
        }
        assert!(matches!(app.search, SearchState::Running { .. }));

        // A release page, with its cover drawn in blocks.
        app.canvas.get_mut().picker = Some(ratatui_image::picker::Picker::halfblocks());
        app.screen = Screen::Search;
        app.help = false;
        app.focus = Focus::Results;
        press(&mut app, KeyCode::Enter);
        let key = App::cover_key(&app.results[0]);
        let cover = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 90])));
        app.on_message(Message::Picture(key, Some(cover)));
        for (width, height) in [(120, 36), (60, 16)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| ui::draw(frame, &app)).unwrap();
            let text: String =
                terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
            if std::env::var_os("DELUNE_PRINT_SCREENS").is_some() {
                for row in text.chars().collect::<Vec<_>>().chunks(usize::from(width)) {
                    println!("{}", row.iter().collect::<String>());
                }
            }
            assert!(text.contains("[x]"), "tracks are ticked at {width}x{height}: {text}");
            assert!(text.contains('▀') || text.contains('▄'), "the cover is drawn at {width}x{height}");
        }
    }

    fn hunt(id: &str, status: delune_core::api::HuntStatus) -> delune_core::api::Hunt {
        delune_core::api::Hunt {
            id: id.into(),
            artist: "Boards of Canada".into(),
            album: format!("Album {id}"),
            year: None,
            cover: None,
            tracks: vec![],
            requested_by: "sam".into(),
            created_at: 0,
            status,
            min_quality: delune_core::api::MinQuality::Any,
            attempts: vec![],
            options: vec![
                delune_core::api::HuntOption {
                    candidate: candidate("near", Quality::lossless(Codec::Flac, 16, 44_100)),
                    matched: 11,
                    expected: 12,
                    problems: vec!["Missing 1 track: Olson".into()],
                },
                delune_core::api::HuntOption {
                    candidate: candidate("mixed", Quality::lossless(Codec::Flac, 24, 96_000)),
                    matched: 12,
                    expected: 12,
                    problems: vec!["The tracks aren't all the same quality".into()],
                },
            ],
            download_id: None,
            playlist: None,
            message: None,
            last_searched: None,
            no_flac: false,
            deezer_id: None,
            tracks_guessed: false,
            free_offer: None,
            free_declined: Vec::new(),
            looking_up: false,
            fallback_tried: false,
            integrations_tried: false,
            integrations_waiting: Vec::new(),
            kept_options: Vec::new(),
            target_album: None,
            only_missing: false,
        }
    }

    #[test]
    fn b_gets_the_best_copy_from_anywhere() {
        use delune_core::api::{AlbumHit, Me, Permissions};
        let mut app = App::new("x");
        app.on_search_event(SearchEvent::Candidates {
            items: vec![candidate("Twoism", Quality::lossless(Codec::Flac, 16, 44_100))],
        });
        app.focus = Focus::Results;
        let Action::Hunt(request) = press(&mut app, KeyCode::Char('b')) else { panic!("a result's album") };
        assert_eq!((request.artist.as_str(), request.album.as_str()), ("Boards of Canada", "Twoism"));

        app.catalog = vec![super::app::CatalogItem::Album(AlbumHit {
            title: "Geogaddi".into(),
            artist: "Boards of Canada".into(),
            year: Some(2002),
            cover: None,
            track_count: Some(23),
        })];
        app.focus = Focus::Catalog;
        let Action::Hunt(request) = press(&mut app, KeyCode::Char('b')) else { panic!("a catalogue album") };
        assert_eq!((request.album.as_str(), request.year), ("Geogaddi", Some(2002)));

        app.me = Some(Me {
            username: "sam".into(),
            admin: false,
            permissions: Permissions { download: false, ..Permissions::MEMBER },
            role: delune_core::api::Role::Member,
            quota: delune_core::api::Quota::default(),
            albums_today: 0,
            active: 0,
            can_import: false,
            mode: delune_core::api::AuthMode::Navidrome,
            appearance: delune_core::api::Appearance::default(),
            preferences: delune_core::api::Preferences::default(),
            avatar: None,
            token: None,
            external: None,
            integrations: Vec::new(),
        });
        assert_eq!(press(&mut app, KeyCode::Char('b')), Action::None, "not without the right to download");
        assert!(app.current_notice().is_some_and(|n| n.bad));
    }

    #[test]
    fn requests_are_decided_from_their_own_screen_and_show_in_history() {
        let mut app = App::new("x");
        let request = |id: &str, by: &str, status: delune_core::api::RequestStatus| delune_core::api::MusicRequest {
            id: id.into(),
            requested_by: by.into(),
            requested_at: 10,
            title: "Untrue".into(),
            artist: Some("Burial".into()),
            query: "burial untrue".into(),
            link: None,
            download: None,
            quality_label: None,
            note: None,
            status,
            decided_by: None,
            decided_at: None,
            reason: None,
            download_id: None,
            wishlist_id: None,
            cover: None,
        };
        app.on_message(Message::Requests(vec![request("r1", "maya", delune_core::api::RequestStatus::Pending)]));
        app.on_message(Message::Jobs(vec![job("j1", JobStatus::Imported)]));
        press(&mut app, KeyCode::F(5));
        assert_eq!(app.screen, app::Screen::Requests);

        // Only someone who manages delune approves.
        app.me = Some(delune_core::api::Me {
            username: "sam".into(),
            admin: false,
            permissions: delune_core::api::Permissions::MEMBER,
            role: delune_core::api::Role::Member,
            quota: delune_core::api::Quota::default(),
            albums_today: 0,
            active: 0,
            can_import: false,
            mode: delune_core::api::AuthMode::Navidrome,
            appearance: delune_core::api::Appearance::default(),
            preferences: delune_core::api::Preferences::default(),
            avatar: None,
            token: None,
            external: None,
            integrations: Vec::new(),
        });
        assert_eq!(press(&mut app, KeyCode::Char('a')), Action::None);
        assert_eq!(app.requests_to_decide(), 0);
        if let Some(me) = app.me.as_mut() {
            me.permissions.manage = true;
        }
        assert_eq!(app.requests_to_decide(), 1);
        assert_eq!(press(&mut app, KeyCode::Char('a')), Action::Decide { id: "r1".into(), approve: true });

        press(&mut app, KeyCode::Char('6'));
        assert_eq!(app.screen, app::Screen::History, "digits switch screens outside the search box");
        let history = app.history();
        assert_eq!(history.len(), 2, "the download and the request");
        assert_eq!(history[0].who.as_deref(), Some("maya"), "the request is someone else's");
    }

    #[test]
    fn integrations_list_their_state_and_check_with_c() {
        use delune_core::api::{CredentialKind, Integration, IntegrationAccount, IntegrationArgs, IntegrationState};
        use ratatui::{Terminal, backend::TestBackend};
        let integration = |provider: delune_core::Provider, name: &str, position: usize| Integration {
            provider,
            name: name.into(),
            enabled: false,
            state: IntegrationState::NotConnected,
            credential_set: false,
            account: None,
            checked_at: None,
            last_error: None,
            credential_kind: CredentialKind::Line,
            program: "/opt/delune-rip/delune-rip".into(),
            args: IntegrationArgs::default(),
            per_day: 20,
            used_today: 0,
            position,
            in_use: false,
        };
        let deezer = Integration {
            enabled: true,
            state: IntegrationState::Connected,
            credential_set: true,
            account: Some(IntegrationAccount {
                account: "fake-user".into(),
                plan: Some("Premium".into()),
                lossless: Some(false),
            }),
            in_use: true,
            ..integration(delune_core::Provider::Deezer, "Deezer", 1)
        };
        let mut app = App::new("x");
        app.on_message(Message::Integrations(vec![deezer, integration(delune_core::Provider::Qobuz, "Qobuz", 2)]));
        press(&mut app, KeyCode::F(7));
        assert_eq!(app.screen, app::Screen::Integrations, "F7, even from the search box");
        assert_eq!(press(&mut app, KeyCode::Char('c')), Action::None, "Soulseek is on top and can't be checked");
        assert_eq!(press(&mut app, KeyCode::Char(' ')), Action::None, "nor switched off");
        assert!(app.notice.as_ref().is_some_and(|n| n.text.contains("always searched first")));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(press(&mut app, KeyCode::Char('c')), Action::CheckIntegration(delune_core::Provider::Deezer));
        assert_eq!(
            press(&mut app, KeyCode::Char(' ')),
            Action::SwitchIntegration(delune_core::Provider::Deezer, false),
            "space switches it off"
        );
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(press(&mut app, KeyCode::Char('c')), Action::None, "nothing to check before it's connected");
        assert!(app.notice.as_ref().is_some_and(|n| n.text.contains("Connect Qobuz")));
        app.notice = None;
        assert_eq!(press(&mut app, KeyCode::Char(' ')), Action::None, "no switching on without a login");
        assert!(app.notice.as_ref().is_some_and(|n| n.text.contains("Connect Qobuz")));
        press(&mut app, KeyCode::Char('G'));
        assert_eq!(app.list_selected, 2, "Soulseek and the two integrations");

        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &app)).unwrap();
        let screen: String = terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
        assert!(screen.contains("Connected as fake-user · Premium · lossless not on this plan"), "{screen}");
        assert!(screen.contains("Not connected"));
        assert!(screen.contains("Soulseek") && screen.contains("Always searched first"), "{screen}");
        assert!(screen.find("Soulseek") < screen.find("Deezer"), "Soulseek comes first");
    }

    #[test]
    fn switching_an_integration_says_whether_hunts_will_use_it() {
        use delune_core::api::{CredentialKind, Integration, IntegrationArgs, IntegrationState};
        let mut deezer = Integration {
            provider: delune_core::Provider::Deezer,
            name: "Deezer".into(),
            enabled: true,
            state: IntegrationState::NotConnected,
            credential_set: false,
            account: None,
            checked_at: None,
            last_error: None,
            credential_kind: CredentialKind::Line,
            program: "/opt/delune-rip/delune-rip".into(),
            args: IntegrationArgs::default(),
            per_day: 20,
            used_today: 0,
            position: 1,
            in_use: false,
        };
        assert!(tasks::switched_notice(&deezer).contains("until it's connected"));
        deezer.in_use = true;
        assert!(tasks::switched_notice(&deezer).contains("after Soulseek"));
        deezer.enabled = false;
        assert!(tasks::switched_notice(&deezer).contains("is off"));
    }

    #[test]
    fn a_failed_check_shows_even_when_connected() {
        use delune_core::api::{CredentialKind, Integration, IntegrationAccount, IntegrationArgs, IntegrationState};
        use ratatui::{Terminal, backend::TestBackend};
        let connected = Integration {
            provider: delune_core::Provider::Deezer,
            name: "Deezer".into(),
            enabled: true,
            state: IntegrationState::Connected,
            credential_set: true,
            account: Some(IntegrationAccount { account: "fake-user".into(), plan: None, lossless: Some(true) }),
            checked_at: Some(1),
            last_error: None,
            credential_kind: CredentialKind::Line,
            program: "/opt/delune-rip/delune-rip".into(),
            args: IntegrationArgs::default(),
            per_day: 20,
            used_today: 0,
            position: 1,
            in_use: true,
        };
        assert_eq!(tasks::checked_notice(&connected), Ok("Deezer: Connected as fake-user · lossless".into()));
        let broke = Integration { last_error: Some("Deezer stopped (exit 1).".into()), ..connected.clone() };
        assert_eq!(tasks::checked_notice(&broke), Err("Deezer: Deezer stopped (exit 1).".into()));

        // A login that never checked out says so, not "Not checked yet".
        let unchecked = Integration {
            state: IntegrationState::NotConnected,
            account: None,
            last_error: None,
            checked_at: None,
            enabled: false,
            ..connected.clone()
        };
        assert_eq!(app::integration_line(&unchecked), "Not checked yet");
        let failed = Integration { last_error: Some("It broke.".into()), ..unchecked.clone() };
        assert_eq!(app::integration_line(&failed), "Check failed");
        let checked_once = Integration { checked_at: Some(1), ..unchecked };
        assert_eq!(app::integration_line(&checked_once), "Check failed", "a check ran");
        let bare = Integration { account: None, ..connected.clone() };
        assert_eq!(app::integration_line(&bare), "Connected");
        // Switched on but refused: hunts skip it.
        let refused = Integration { state: IntegrationState::NeedsReconnect, ..connected.clone() };
        assert_eq!(
            app::integration_line(&refused),
            "Needs reconnecting · On, but hunts skip it until it's reconnected"
        );
        assert_eq!(app::integration_line(&Integration { enabled: false, ..refused.clone() }), "Needs reconnecting");
        // Switched on, but its check failed: hunts skip it.
        let on_failed = Integration {
            state: IntegrationState::NotConnected,
            account: None,
            last_error: Some("It broke.".into()),
            ..connected.clone()
        };
        assert_eq!(app::integration_line(&on_failed), "Check failed · On, but hunts skip it until its check passes");

        // The last error shows under the row, even on a connected service.
        let mut app = App::new("x");
        let shown = Integration { last_error: Some("Deezer stopped (exit 1).".into()), ..connected };
        app.on_message(Message::Integrations(vec![shown, on_failed]));
        press(&mut app, KeyCode::F(7));
        let mut terminal = Terminal::new(TestBackend::new(100, 20)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &app)).unwrap();
        let screen: String = terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
        assert!(screen.contains("Deezer stopped (exit 1)."), "{screen}");
        assert!(screen.contains("It broke."), "{screen}");
    }

    #[test]
    fn hunts_lead_downloads_and_offer_their_closest_copies() {
        use delune_core::api::HuntStatus;
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new("x");
        app.on_message(Message::Jobs(vec![job("a", JobStatus::Downloading)]));
        app.on_message(Message::Hunts(vec![
            hunt("going", HuntStatus::Downloading),
            hunt("pick", HuntStatus::NeedsPick),
            hunt("over", HuntStatus::Done),
        ]));
        app.screen = Screen::Downloads;
        let ids: Vec<&str> = app
            .download_rows()
            .iter()
            .map(|r| match r {
                super::app::DownloadRow::Hunt(h) => h.id.as_str(),
                super::app::DownloadRow::Job(j) => j.id.as_str(),
            })
            .collect();
        assert_eq!(ids, ["pick", "going", "a"], "waiting on a choice first, finished hunts gone");
        assert_eq!(app.job_selected, 2, "the selected download stays selected as hunts arrive");
        app.job_selected = 0;

        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        assert!(app.picking.is_some(), "enter opens the closest copies");
        press(&mut app, KeyCode::Down);
        assert_eq!(
            press(&mut app, KeyCode::Enter),
            Action::PickCopy { hunt: "pick".into(), candidate: "mixed".into() }
        );
        assert!(app.picking.is_none());
        assert_eq!(press(&mut app, KeyCode::Char('r')), Action::RetryHunt("pick".into()));
        press(&mut app, KeyCode::Char('x'));
        assert_eq!(press(&mut app, KeyCode::Char('y')), Action::StopHunt("pick".into()));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Down);
        assert_eq!(press(&mut app, KeyCode::Char('s')), Action::Stop("a".into()), "downloads still work below");

        app.job_selected = 0;
        press(&mut app, KeyCode::Enter);
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &app)).unwrap();
        let text: String = terminal.backend().buffer().content().iter().map(ratatui::buffer::Cell::symbol).collect();
        if std::env::var_os("DELUNE_PRINT_SCREENS").is_some() {
            for row in text.chars().collect::<Vec<_>>().chunks(100) {
                println!("{}", row.iter().collect::<String>());
            }
        }
        assert!(text.contains("Best copies"), "{text}");
        assert!(text.contains("Pick a copy") && text.contains("11 of 12 tracks"), "{text}");
    }

    #[test]
    fn no_flac_hunts_get_a_lossy_copy_only_when_asked() {
        use delune_core::api::HuntStatus;
        let mut app = App::new("x");
        let mut lossy = hunt("lossy", HuntStatus::Watching);
        lossy.no_flac = true;
        lossy.options[0].candidate = candidate("mp3", Quality::lossy(Codec::Mp3, 320));
        let mut waiting = hunt("waiting", HuntStatus::Watching);
        waiting.options.clear();
        app.on_message(Message::Hunts(vec![lossy, waiting]));
        app.screen = Screen::Downloads;
        app.job_selected = app
            .download_rows()
            .iter()
            .position(|r| matches!(r, super::app::DownloadRow::Hunt(h) if h.id == "lossy"))
            .unwrap();
        assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
        assert!(app.picking.is_some(), "enter opens the lossy copies");
        assert_eq!(press(&mut app, KeyCode::Enter), Action::PickCopy { hunt: "lossy".into(), candidate: "mp3".into() });
        app.job_selected = app
            .download_rows()
            .iter()
            .position(|r| matches!(r, super::app::DownloadRow::Hunt(h) if h.id == "waiting"))
            .unwrap();
        press(&mut app, KeyCode::Enter);
        assert!(app.picking.is_none(), "nothing to get anyway");
    }

    #[test]
    fn a_pasted_playlist_becomes_albums_to_get() {
        use delune_core::api::{PlaylistAlbum, PlaylistAlbums, ResolvedLink};
        use delune_core::{EntityKind, Provider};
        let mut app = App::new("x");
        let url = "https://open.spotify.com/playlist/abc";
        app.begin_search(url);
        app.on_search_event(SearchEvent::Resolved {
            link: Box::new(ResolvedLink {
                provider: Provider::Spotify,
                kind: EntityKind::Playlist,
                title: "Road trip".into(),
                artist: None,
                album: None,
                year: None,
                tracks: vec![],
                query: String::new(),
                upc: None,
                isrc: None,
                musicbrainz: None,
            }),
        });
        assert!(matches!(app.effects.as_slice(), [Action::PlaylistAlbums(u)] if u == url));
        let album = |name: &str, owned: bool| PlaylistAlbum {
            artist: "Burial".into(),
            album: name.into(),
            year: None,
            cover: None,
            deezer_id: None,
            track_count: None,
            songs: vec!["Archangel".into()],
            in_library: owned,
            owned_tracks: if owned { 8 } else { 0 },
        };
        app.on_message(Message::Playlist(
            url.into(),
            Ok(PlaylistAlbums {
                provider: Provider::Spotify,
                title: "Road trip".into(),
                albums: vec![album("Untrue", false), album("Burial", true), album("Rival Dealer", false)],
                unmatched: vec![],
                songs: 3,
            }),
        ));
        press(&mut app, KeyCode::Char(' '));
        press(&mut app, KeyCode::Char('b'));
        let Some(confirm) = app.confirm.clone() else { panic!("asks first") };
        let Action::Hunts(requests) = confirm.action else { panic!("gets albums") };
        let names: Vec<&str> = requests.iter().map(|r| r.album.as_str()).collect();
        assert_eq!(names, ["Rival Dealer"], "skips what was unticked and what you have");
        assert_eq!(requests[0].playlist.as_deref(), Some("Road trip"));
    }

    #[test]
    fn getting_a_playlist_asks_to_make_it_a_navidrome_playlist() {
        use delune_core::api::{Me, Permissions, PlaylistAlbum, PlaylistAlbums, Preferences, ResolvedLink};
        use delune_core::{EntityKind, Provider};
        let url = "https://open.spotify.com/playlist/abc";
        let opened = |auto: bool| {
            let mut app = App::new("x");
            app.me = Some(Me {
                username: "sam".into(),
                admin: false,
                permissions: Permissions::MEMBER,
                role: delune_core::api::Role::Member,
                quota: delune_core::api::Quota::default(),
                albums_today: 0,
                active: 0,
                can_import: false,
                mode: delune_core::api::AuthMode::Navidrome,
                appearance: delune_core::api::Appearance::default(),
                preferences: Preferences { auto_playlists: auto, ..Preferences::default() },
                avatar: None,
                token: None,
                external: None,
                integrations: Vec::new(),
            });
            app.begin_search(url);
            app.on_search_event(SearchEvent::Resolved {
                link: Box::new(ResolvedLink {
                    provider: Provider::Spotify,
                    kind: EntityKind::Playlist,
                    title: "Road trip".into(),
                    artist: None,
                    album: None,
                    year: None,
                    tracks: vec![],
                    query: String::new(),
                    upc: None,
                    isrc: None,
                    musicbrainz: None,
                }),
            });
            app.effects.clear();
            let album = PlaylistAlbum {
                artist: "Burial".into(),
                album: "Untrue".into(),
                year: None,
                cover: None,
                deezer_id: None,
                track_count: None,
                songs: vec!["Archangel".into()],
                in_library: false,
                owned_tracks: 0,
            };
            app.on_message(Message::Playlist(
                url.into(),
                Ok(PlaylistAlbums {
                    provider: Provider::Spotify,
                    title: "Road trip".into(),
                    albums: vec![album],
                    unmatched: vec![],
                    songs: 1,
                }),
            ));
            press(&mut app, KeyCode::Char('b'));
            app
        };

        // Asked every time, after saying yes to getting the albums.
        let mut app = opened(false);
        assert!(matches!(press(&mut app, KeyCode::Char('y')), Action::Hunts(_)));
        assert_eq!(app.confirm.as_ref().map(|c| c.prompt.as_str()), Some("Make playlist?"));
        assert_eq!(press(&mut app, KeyCode::Char('y')), Action::NavidromePlaylist(url.into()));
        assert!(app.confirm.is_none());

        let mut app = opened(false);
        press(&mut app, KeyCode::Char('y'));
        assert_eq!(press(&mut app, KeyCode::Char('n')), Action::None, "no is no");
        assert!(app.confirm.is_none() && app.effects.is_empty());

        // Saying no to the albums asks nothing more.
        let mut app = opened(false);
        assert_eq!(press(&mut app, KeyCode::Esc), Action::None);
        assert!(app.confirm.is_none());

        // With auto-create on, it's just done.
        let mut app = opened(true);
        assert!(matches!(press(&mut app, KeyCode::Char('y')), Action::Hunts(_)));
        assert!(app.confirm.is_none());
        assert_eq!(app.effects, [Action::NavidromePlaylist(url.into())]);
    }

    #[test]
    fn a_made_playlist_says_only_what_is_missing() {
        use crate::tasks::playlist_notice;
        use delune_core::api::NavidromePlaylist;
        let said = |added, missing| {
            playlist_notice(&NavidromePlaylist { id: "p".into(), name: "Road trip".into(), added, missing })
        };
        assert_eq!(said(12, 0), "Playlist made.");
        assert_eq!(said(9, 3), "Playlist made, 3 missing.");
    }

    #[test]
    fn getting_a_playlist_says_what_the_library_had() {
        use crate::tasks::batch_notice;
        use delune_core::api::HuntBatch;
        let said = |started, already, in_library| batch_notice(&HuntBatch { started, already, in_library });
        assert_eq!(said(4, 0, 8), "Getting 4, 8 in library. Press 2 to watch.");
        assert_eq!(said(1, 2, 0), "Getting 3. Press 2 to watch.");
        assert_eq!(said(0, 0, 3), "All in library.");
    }

    #[test]
    fn best_copy_of_an_album_you_have_asks_first() {
        use delune_core::api::{AlbumHit, LibraryMatch, LibraryState};
        let mut app = App::new("x");
        app.catalog = vec![super::app::CatalogItem::Album(AlbumHit {
            title: "Geogaddi".into(),
            artist: "Boards of Canada".into(),
            year: Some(2002),
            cover: None,
            track_count: Some(23),
        })];
        app.library.insert(
            super::app::library_key(Some("Boards of Canada"), "Geogaddi"),
            Some(LibraryMatch {
                state: LibraryState::InLibrary,
                album: None,
                artist: None,
                year: None,
                tracks: vec![],
                quality_label: None,
                quality: None,
                navidrome_link: None,
            }),
        );
        app.focus = Focus::Catalog;
        assert!(matches!(press(&mut app, KeyCode::Char('b')), Action::None));
        let Some(confirm) = app.confirm.clone() else { panic!("asks first") };
        let Action::Hunt(request) = confirm.action else { panic!("gets it again") };
        assert!(request.again && request.album == "Geogaddi");
    }
}
