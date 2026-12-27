//! Everything the TUI knows, and what each key press does to it.
//!
//! Pure state: key presses and background messages change it, and anything that needs
//! the network comes back as an [`Action`] for the background tasks to carry out.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyModifiers};
use delune_core::EntityKind;
use delune_core::api::{
    AlbumHit, AlbumInfo, ArtistHit, ArtistInfo, Candidate, DownloadJob, Health, Hunt, HuntRequest, HuntStatus,
    JobStatus, LibraryMatch, LibraryState, Me, MinQuality, MusicRequest, MusicSearch, PlaylistAlbums, RequestStatus,
    ResolvedLink, ReviewReport, ReviewState, SearchEvent, SoulseekStatus, WishlistItem,
};
use tokio::task::JoinHandle;

use crate::matching::{self, Mark};

/// How long a notice stays in the footer.
pub const NOTICE_FOR: Duration = Duration::from_secs(6);
/// How many rows around the selection get their library status looked up.
const LOOKUP_WINDOW: usize = 30;
/// Imported albums listed under Review.
pub const RECENT_IMPORTS: usize = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    Connecting,
    Connected { health: Health, soulseek: Option<SoulseekStatus> },
    Unreachable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchState {
    Idle,
    Running { query: String, started: Instant, timeout: Duration, peers: u32 },
    Done { query: String, peers: u32 },
    Failed(String),
}

/// The places the TUI can be, like the web app's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Search,
    Downloads,
    Review,
    Wishlist,
    Requests,
    History,
    /// Deezer, Qobuz, Tidal and YouTube Music: their state, and Check.
    Integrations,
}

/// One line of History: something that happened to a download or a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Unix seconds.
    pub at: u64,
    pub title: String,
    pub what: String,
    pub who: Option<String>,
    pub good: Option<bool>,
    /// The download it's about, if any.
    pub job: Option<String>,
}

/// Something fetched, as far as it has got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loadable<T> {
    Loading,
    Ready(T),
    Failed(String),
}

/// An artist, album or Soulseek release opened from Search, stacked over the results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Artist {
        name: String,
        info: Loadable<Box<ArtistInfo>>,
        selected: usize,
    },
    Album {
        artist: Option<String>,
        title: String,
        info: Loadable<Box<AlbumInfo>>,
        selected: usize,
        /// The Soulseek copy this album was opened from, which `d` downloads.
        source: Option<Box<Candidate>>,
    },
    /// One person's folder: its files, which of them to download, and what you have.
    Release {
        candidate: Box<Candidate>,
        selected: usize,
        /// Audio files left out of the download, by path. `None` until changed: then
        /// everything is picked, except what the library has when it has only some.
        excluded: Option<HashSet<String>>,
    },
    /// A pasted playlist as the albums its songs are on.
    Playlist {
        url: String,
        title: String,
        info: Loadable<Box<PlaylistAlbums>>,
        selected: usize,
        /// Albums left out, by position.
        skipped: HashSet<usize>,
    },
}

impl Page {
    fn selected_mut(&mut self) -> &mut usize {
        match self {
            Self::Artist { selected, .. }
            | Self::Album { selected, .. }
            | Self::Release { selected, .. }
            | Self::Playlist { selected, .. } => selected,
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Artist { info: Loadable::Ready(info), .. } => info.albums.len(),
            Self::Album { info: Loadable::Ready(info), .. } => info.tracks.len(),
            Self::Release { candidate, .. } => candidate.files.iter().filter(|f| f.audio).count(),
            Self::Playlist { info: Loadable::Ready(info), .. } => info.albums.len(),
            _ => 0,
        }
    }
}

/// Album covers and artist pictures, fetched once.
#[derive(Debug, Clone)]
pub enum Picture {
    Loading,
    Missing,
    Ready(Arc<image::DynamicImage>),
}

/// Pictures ready to draw in this terminal. Drawing needs to change them (they
/// remember the size they were fitted to), while the rest of the UI only reads `App`.
#[derive(Default)]
pub struct Canvas {
    pub picker: Option<ratatui_image::picker::Picker>,
    pub fitted: HashMap<String, ratatui_image::protocol::StatefulProtocol>,
}

impl std::fmt::Debug for Canvas {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Canvas").field("images", &self.picker.is_some()).field("fitted", &self.fitted.len()).finish()
    }
}

/// An artist or album that matched the search in the music catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogItem {
    Artist(ArtistHit),
    Album(AlbumHit),
}

/// A question waiting for y or n.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub prompt: String,
    pub action: Action,
    /// What follows a yes.
    pub then: Option<Then>,
}

/// After a confirmed action: another question, or more work straight away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Then {
    Ask(Box<Confirm>),
    Do(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Input,
    Catalog,
    Results,
    Page,
}

/// Choosing one of a hunt's closest copies, when none was perfect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picking {
    pub hunt: String,
    pub selected: usize,
}

/// A row on the Downloads screen: an album being hunted for, or a download.
#[derive(Debug, Clone, Copy)]
pub enum DownloadRow<'a> {
    Hunt(&'a Hunt),
    Job(&'a DownloadJob),
}

/// A short message about the last action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub bad: bool,
    pub at: Instant,
}

/// Download speed, smoothed between updates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate {
    bytes: u64,
    at: Instant,
    pub per_sec: f64,
}

/// A group on the Downloads screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Active,
    Waiting,
    Attention,
    Review,
    Imported,
}

impl Group {
    #[must_use]
    pub const fn of(job: &DownloadJob) -> Self {
        match job.status {
            JobStatus::Downloading => Self::Active,
            JobStatus::Queued => Self::Waiting,
            JobStatus::Failed | JobStatus::Cancelled => Self::Attention,
            JobStatus::Ready => Self::Review,
            JobStatus::Imported => Self::Imported,
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Active => "Downloading",
            Self::Waiting => "Waiting",
            Self::Attention => "Needs attention",
            Self::Review => "Ready for review",
            Self::Imported => "Imported",
        }
    }
}

/// What came back from the background.
#[derive(Debug)]
pub enum Message {
    Status(Result<(Health, Option<SoulseekStatus>), String>),
    Me(Option<Me>),
    Search(SearchEvent),
    SearchError(String),
    Catalog(String, Result<MusicSearch, String>),
    Library(String, LibraryMatch),
    Artist(String, Result<ArtistInfo, String>),
    Album(String, Result<AlbumInfo, String>),
    Jobs(Vec<DownloadJob>),
    Hunts(Vec<Hunt>),
    Wishlist(Vec<WishlistItem>),
    Requests(Vec<MusicRequest>),
    Integrations(Vec<delune_core::api::Integration>),
    Playlist(String, Result<PlaylistAlbums, String>),
    Report(String, Result<ReviewReport, String>),
    Picture(String, Option<image::DynamicImage>),
    Notice(Result<String, String>),
    /// The server stopped accepting this session.
    SignedOut,
}

/// Something that needs the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    StartSearch(String),
    Catalog(String),
    Download(Box<Candidate>),
    Request(Box<Candidate>),
    Stop(String),
    Resume(String),
    Remove(String),
    Import(String),
    Prioritise(String),
    LoadReport(String),
    Library {
        key: String,
        artist: Option<String>,
        album: String,
        context: String,
    },
    Artist(String),
    Album {
        key: String,
        artist: Option<String>,
        title: String,
    },
    /// An album's cover, from its artist and title.
    Cover {
        key: String,
        artist: Option<String>,
        album: String,
    },
    /// A picture at a known address, like an artist's.
    Picture {
        key: String,
        url: String,
    },
    /// Get the best complete copy of an album.
    Hunt(Box<HuntRequest>),
    /// The best copies of many albums, such as a playlist's.
    Hunts(Vec<HuntRequest>),
    /// Download one of a hunt's closest copies.
    PickCopy {
        hunt: String,
        candidate: String,
    },
    RetryHunt(String),
    StopHunt(String),
    /// A playlist's albums.
    PlaylistAlbums(String),
    /// Make a pasted playlist into a Navidrome playlist, or bring it up to date.
    NavidromePlaylist(String),
    /// Take something off the wishlist.
    RemoveWish(String),
    /// Approve or decline someone's request.
    Decide {
        id: String,
        approve: bool,
    },
    /// Withdraw a request.
    RemoveRequest(String),
    /// Ask the downloader whether an integration's login works.
    CheckIntegration(delune_core::Provider),
    /// Switch an integration on or off for hunts.
    SwitchIntegration(delune_core::Provider, bool),
}

/// All state the UI renders from.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools, reason = "independent flags the screens read")]
pub struct App {
    pub server_url: String,
    pub connection: Connection,
    pub me: Option<Me>,
    pub screen: Screen,
    pub focus: Focus,
    pub query: String,
    pub search: SearchState,
    /// Sorted best-first.
    pub results: Vec<Candidate>,
    /// What a pasted link turned out to be.
    pub resolved: Option<ResolvedLink>,
    pub selected: usize,
    /// The person moved through the results; until then the best result stays selected.
    pub browsed: bool,
    /// Keys are arriving quickly: covers wait until they stop, so scrolling stays smooth.
    pub moving: bool,
    pub catalog: Vec<CatalogItem>,
    pub catalog_selected: usize,
    /// Library matches by [`library_key`]; `None` while being looked up.
    pub library: HashMap<String, Option<LibraryMatch>>,
    pub pages: Vec<Page>,
    /// Every download job the server shows us, newest first.
    pub jobs: Vec<DownloadJob>,
    /// Albums delune is getting the best copy of.
    pub hunts: Vec<Hunt>,
    /// The pick-a-copy list, when open.
    pub picking: Option<Picking>,
    pub rates: HashMap<String, Rate>,
    pub jobs_loaded: bool,
    pub job_selected: usize,
    pub show_imported: bool,
    pub review_selected: usize,
    pub report_scroll: u16,
    pub wishlist: Option<Vec<WishlistItem>>,
    pub requests: Option<Vec<MusicRequest>>,
    /// Only for people who manage settings; none until the server answers.
    pub integrations: Option<Vec<delune_core::api::Integration>>,
    /// The selected row on Wishlist, Requests or History.
    pub list_selected: usize,
    pub reports: HashMap<String, Loadable<Box<ReviewReport>>>,
    pub notice: Option<Notice>,
    pub confirm: Option<Confirm>,
    pub help: bool,
    pub should_quit: bool,
    pub signed_out: bool,
    /// Work to start that didn't come from a key press.
    pub effects: Vec<Action>,
    /// Covers and pictures by [`library_key`] (or `artist:<name>`).
    pub pictures: HashMap<String, Picture>,
    pub canvas: RefCell<Canvas>,
    pub(crate) search_task: Option<JoinHandle<()>>,
}

/// The key for a library lookup.
#[must_use]
pub fn library_key(artist: Option<&str>, album: &str) -> String {
    format!("{}\u{1f}{}", matching::title_key(artist.unwrap_or("")), matching::title_key(album))
}

/// A request for an album's best copy, with the tracklist left to the server.
#[must_use]
pub fn hunt_request(artist: String, album: String, year: Option<u16>) -> HuntRequest {
    HuntRequest {
        artist,
        album,
        year,
        cover: None,
        deezer_id: None,
        tracks: Vec::new(),
        min_quality: MinQuality::Lossless,
        playlist: None,
        again: false,
        via: delune_core::api::HuntVia::Soulseek,
        target_album: None,
    }
}

fn page_key(artist: Option<&str>, title: &str) -> String {
    format!("{}\u{1f}{}", artist.unwrap_or(""), title)
}

impl App {
    #[must_use]
    pub fn new(server_url: impl Into<String>) -> Self {
        Self {
            server_url: server_url.into(),
            connection: Connection::Connecting,
            me: None,
            screen: Screen::Search,
            focus: Focus::Input,
            query: String::new(),
            search: SearchState::Idle,
            results: Vec::new(),
            resolved: None,
            selected: 0,
            browsed: false,
            moving: false,
            catalog: Vec::new(),
            catalog_selected: 0,
            library: HashMap::new(),
            pages: Vec::new(),
            jobs: Vec::new(),
            hunts: Vec::new(),
            picking: None,
            rates: HashMap::new(),
            jobs_loaded: false,
            job_selected: 0,
            show_imported: false,
            review_selected: 0,
            report_scroll: 0,
            wishlist: None,
            requests: None,
            integrations: None,
            list_selected: 0,
            reports: HashMap::new(),
            notice: None,
            confirm: None,
            help: false,
            should_quit: false,
            signed_out: false,
            effects: Vec::new(),
            pictures: HashMap::new(),
            canvas: RefCell::new(Canvas::default()),
            search_task: None,
        }
    }

    // ----- Derived views -----

    #[must_use]
    pub fn selected_candidate(&self) -> Option<&Candidate> {
        self.results.get(self.selected)
    }

    /// The library's copy of a search result's album, once looked up.
    #[must_use]
    pub fn library_for(&self, candidate: &Candidate) -> Option<&LibraryMatch> {
        let artist = matching::artist_from_folder(candidate.parent.as_deref());
        self.library.get(&library_key(artist.as_deref(), &candidate.title))?.as_ref()
    }

    #[must_use]
    pub fn mark_for(&self, candidate: &Candidate) -> Option<Mark> {
        matching::mark(candidate, &self.jobs, self.library_for(candidate))
    }

    /// The audio files a release page leaves out: what was unticked, or by default what
    /// the library already has when it has only part of the album.
    #[must_use]
    pub fn excluded_files(&self, candidate: &Candidate, excluded: Option<&HashSet<String>>) -> HashSet<String> {
        if let Some(chosen) = excluded {
            return chosen.clone();
        }
        let Some(library) = self.library_for(candidate) else { return HashSet::new() };
        let partial = matching::ownership(candidate, library).is_some_and(|o| o.owned > 0 && !o.complete());
        if !partial {
            return HashSet::new();
        }
        let titles: Vec<String> = library.tracks.iter().map(|t| matching::title_key(&t.title)).collect();
        candidate.files.iter().filter(|f| f.audio && matching::owns(&titles, &f.name)).map(|f| f.path.clone()).collect()
    }

    /// The key a cover is kept under.
    #[must_use]
    pub fn cover_key(candidate: &Candidate) -> String {
        let artist = matching::artist_from_folder(candidate.parent.as_deref());
        library_key(artist.as_deref(), &candidate.title)
    }

    /// Ask for a cover unless it's known or on its way.
    pub fn want_cover(&mut self, artist: Option<String>, album: &str) {
        let key = library_key(artist.as_deref(), album);
        if self.pictures.contains_key(&key) {
            return;
        }
        self.pictures.insert(key.clone(), Picture::Loading);
        self.effects.push(Action::Cover { key, artist, album: album.to_owned() });
    }

    /// Ask for a picture at `url` unless it's known.
    pub fn want_picture(&mut self, key: &str, url: &str) {
        if self.pictures.contains_key(key) {
            return;
        }
        self.pictures.insert(key.to_owned(), Picture::Loading);
        self.effects.push(Action::Picture { key: key.to_owned(), url: url.to_owned() });
    }

    /// Whether this person may start downloads (unknown counts as yes; the server decides).
    #[must_use]
    pub fn can_download(&self) -> bool {
        self.me.as_ref().is_none_or(|me| me.permissions.download)
    }

    #[must_use]
    pub fn manages(&self) -> bool {
        self.me.as_ref().is_some_and(|me| me.permissions.manage)
    }

    /// Whether this person can import `job` themselves.
    #[must_use]
    pub fn can_import(&self, job: &DownloadJob) -> bool {
        let Some(me) = &self.me else { return true };
        me.permissions.manage || (me.can_import && job.requested_by.as_deref().is_none_or(|by| by == me.username))
    }

    /// The Downloads screen's jobs, grouped and in order.
    #[must_use]
    pub fn download_list(&self) -> Vec<&DownloadJob> {
        let mut jobs: Vec<&DownloadJob> =
            self.jobs.iter().filter(|j| self.show_imported || j.status != JobStatus::Imported).collect();
        jobs.sort_by_key(|j| Group::of(j));
        jobs
    }

    /// Hunts still going, those waiting on a choice first.
    #[must_use]
    pub fn active_hunts(&self) -> Vec<&Hunt> {
        let mut hunts: Vec<&Hunt> =
            self.hunts.iter().filter(|h| !matches!(h.status, HuntStatus::Done | HuntStatus::Cancelled)).collect();
        hunts.sort_by_key(|h| (h.status != HuntStatus::NeedsPick, std::cmp::Reverse(h.created_at)));
        hunts
    }

    /// The Downloads screen's rows: albums being hunted for, then downloads.
    #[must_use]
    pub fn download_rows(&self) -> Vec<DownloadRow<'_>> {
        self.active_hunts()
            .into_iter()
            .map(DownloadRow::Hunt)
            .chain(self.download_list().into_iter().map(DownloadRow::Job))
            .collect()
    }

    /// Whether a hunt has copies to pick from: the closest ones when there's no
    /// perfect copy, or lossy ones when there's no FLAC.
    #[must_use]
    pub fn pickable(hunt: &Hunt) -> bool {
        !hunt.options.is_empty()
            && (hunt.status == HuntStatus::NeedsPick || (hunt.status == HuntStatus::Watching && hunt.no_flac))
    }

    /// The hunt the pick-a-copy list is for.
    #[must_use]
    pub fn picking_hunt(&self) -> Option<&Hunt> {
        let picking = self.picking.as_ref()?;
        self.hunts.iter().find(|h| h.id == picking.hunt)
    }

    /// Get the best copy of an album, if this person may download.
    fn best_copy(&mut self, artist: Option<String>, album: String, year: Option<u16>) -> Action {
        let Some(artist) = artist.filter(|a| !a.trim().is_empty()) else {
            self.say("This doesn't say who the artist is.", true);
            return Action::None;
        };
        if !self.can_hunt() {
            self.say("Your account can't start downloads. Ask an admin.", true);
            return Action::None;
        }
        let owned = self
            .library
            .get(&library_key(Some(&artist), &album))
            .and_then(Option::as_ref)
            .is_some_and(|l| l.state == LibraryState::InLibrary);
        if owned {
            let again = HuntRequest { again: true, ..hunt_request(artist, album.clone(), year) };
            self.ask(format!("“{album}” is in your library. Get again?"), Action::Hunt(Box::new(again)));
            return Action::None;
        }
        Action::Hunt(Box::new(hunt_request(artist, album, year)))
    }

    /// Whether this person may get best copies (unknown counts as yes; the server decides).
    #[must_use]
    pub fn can_hunt(&self) -> bool {
        self.me.as_ref().is_none_or(|me| me.permissions.download && me.permissions.search)
    }

    /// The Review screen's list: waiting first, then recent imports.
    #[must_use]
    pub fn review_list(&self) -> Vec<&DownloadJob> {
        let mut waiting: Vec<&DownloadJob> = self.jobs.iter().filter(|j| j.status == JobStatus::Ready).collect();
        let mut imported: Vec<&DownloadJob> = self.jobs.iter().filter(|j| j.status == JobStatus::Imported).collect();
        imported.sort_by_key(|j| std::cmp::Reverse(j.imported_at.unwrap_or(j.created_at)));
        imported.truncate(RECENT_IMPORTS);
        waiting.extend(imported);
        waiting
    }

    /// Requests waiting for this person to decide.
    #[must_use]
    pub fn requests_to_decide(&self) -> usize {
        if !self.manages() {
            return 0;
        }
        self.requests.iter().flatten().filter(|r| r.status == RequestStatus::Pending).count()
    }

    /// Requests, newest first.
    #[must_use]
    pub fn request_list(&self) -> Vec<&MusicRequest> {
        let mut list: Vec<&MusicRequest> = self.requests.iter().flatten().collect();
        list.sort_by_key(|r| (r.status != RequestStatus::Pending, std::cmp::Reverse(r.requested_at)));
        list
    }

    /// The wishlist, waiting ones first.
    #[must_use]
    pub fn wishlist_list(&self) -> Vec<&WishlistItem> {
        let mut list: Vec<&WishlistItem> = self.wishlist.iter().flatten().collect();
        list.sort_by_key(|w| (w.download_id.is_some(), w.paused, std::cmp::Reverse(w.added_at)));
        list
    }

    /// What happened lately, newest first: downloads and requests.
    #[must_use]
    pub fn history(&self) -> Vec<HistoryEntry> {
        let mine = |who: Option<&str>| self.me.as_ref().is_some_and(|me| who == Some(me.username.as_str()));
        let mut entries: Vec<HistoryEntry> = self
            .jobs
            .iter()
            .map(|job| {
                let (what, good) = match job.status {
                    JobStatus::Imported => ("Added to the library", Some(true)),
                    JobStatus::Ready => ("Ready for review", None),
                    JobStatus::Failed => ("Failed", Some(false)),
                    JobStatus::Cancelled => ("Stopped", Some(false)),
                    JobStatus::Downloading | JobStatus::Queued => ("Downloading", None),
                };
                HistoryEntry {
                    at: job.imported_at.unwrap_or(job.created_at),
                    title: job.title.clone(),
                    what: what.to_owned(),
                    who: job.requested_by.clone().filter(|by| !mine(Some(by))),
                    good,
                    job: Some(job.id.clone()),
                }
            })
            .collect();
        for request in self.requests.iter().flatten() {
            let (what, good) = match request.status {
                RequestStatus::Pending => ("Asked for", None),
                RequestStatus::Declined => ("Declined", Some(false)),
                _ => ("Approved", Some(true)),
            };
            entries.push(HistoryEntry {
                at: request.decided_at.unwrap_or(request.requested_at),
                title: request.title.clone(),
                what: what.to_owned(),
                who: Some(request.requested_by.clone()).filter(|by| !mine(Some(by))),
                good,
                job: None,
            });
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.at));
        entries
    }

    /// How many downloads wait for review.
    #[must_use]
    pub fn waiting_for_review(&self) -> usize {
        self.jobs.iter().filter(|j| j.status == JobStatus::Ready).count()
    }

    #[must_use]
    pub fn active_downloads(&self) -> usize {
        self.jobs.iter().filter(|j| matching::in_flight(j)).count()
    }

    #[must_use]
    pub fn current_notice(&self) -> Option<&Notice> {
        self.notice.as_ref().filter(|n| n.at.elapsed() < NOTICE_FOR)
    }

    fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.notice = Some(Notice { text: text.into(), bad, at: Instant::now() });
    }

    fn ask(&mut self, prompt: impl Into<String>, action: Action) {
        self.confirm = Some(Confirm { prompt: prompt.into(), action, then: None });
    }

    // ----- Keys -----

    pub fn on_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        if code == KeyCode::Char('c') && modifiers.contains(KeyModifiers::CONTROL) {
            self.should_quit = true;
            return Action::None;
        }
        if let Some(confirm) = self.confirm.take() {
            return match code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                    match confirm.then {
                        Some(Then::Ask(next)) => self.confirm = Some(*next),
                        Some(Then::Do(action)) => self.effects.push(action),
                        None => {}
                    }
                    confirm.action
                }
                _ => Action::None,
            };
        }
        if self.help {
            self.help = false;
            return Action::None;
        }
        if self.picking.is_some() {
            return self.on_pick_key(code);
        }
        // F1–F6 and alt-1–6 switch screens even while typing.
        let alt = modifiers.contains(KeyModifiers::ALT);
        let jump = match code {
            KeyCode::F(n @ 1..=7) => Some(n),
            KeyCode::Char(c @ '1'..='7') if alt => c.to_digit(10).and_then(|d| u8::try_from(d).ok()),
            _ => None,
        };
        if let Some(n) = jump {
            return self.go_to(n);
        }
        let typing = self.screen == Screen::Search && self.focus == Focus::Input;
        if !typing {
            match code {
                KeyCode::Char(c @ '1'..='7') => {
                    return self.go_to(c.to_digit(10).and_then(|d| u8::try_from(d).ok()).unwrap_or(1));
                }
                KeyCode::Char('q') => {
                    self.should_quit = true;
                    return Action::None;
                }
                KeyCode::Char('?') => {
                    self.help = true;
                    return Action::None;
                }
                KeyCode::Char('/') => {
                    self.screen = Screen::Search;
                    self.focus = Focus::Input;
                    return Action::None;
                }
                _ => {}
            }
        }
        match self.screen {
            Screen::Search => self.on_search_key(code, modifiers),
            Screen::Downloads => self.on_downloads_key(code),
            Screen::Review => self.on_review_key(code),
            Screen::Wishlist => self.on_wishlist_key(code),
            Screen::Requests => self.on_requests_key(code),
            Screen::History => self.on_history_key(code),
            Screen::Integrations => self.on_integrations_key(code),
        }
    }

    /// Up, down, first and last on the Wishlist, Requests and History lists.
    fn move_in_list(&mut self, code: KeyCode, len: usize) -> bool {
        let last = len.saturating_sub(1);
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.list_selected = self.list_selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.list_selected = (self.list_selected + 1).min(last),
            KeyCode::Char('g') | KeyCode::Home => self.list_selected = 0,
            KeyCode::Char('G') | KeyCode::End => self.list_selected = last,
            KeyCode::Esc => self.screen = Screen::Search,
            _ => return false,
        }
        true
    }

    fn on_wishlist_key(&mut self, code: KeyCode) -> Action {
        let items: Vec<WishlistItem> = self.wishlist_list().into_iter().cloned().collect();
        if self.move_in_list(code, items.len()) {
            return Action::None;
        }
        let Some(item) = items.get(self.list_selected) else { return Action::None };
        match code {
            KeyCode::Enter | KeyCode::Char('s') => {
                self.screen = Screen::Search;
                self.query.clone_from(&item.query);
                return Action::StartSearch(item.query.clone());
            }
            KeyCode::Char('x' | 'D') | KeyCode::Delete => {
                self.ask(format!("Take “{}” off the wishlist?", item.query), Action::RemoveWish(item.id.clone()));
            }
            _ => {}
        }
        Action::None
    }

    fn on_requests_key(&mut self, code: KeyCode) -> Action {
        let items: Vec<MusicRequest> = self.request_list().into_iter().cloned().collect();
        if self.move_in_list(code, items.len()) {
            return Action::None;
        }
        let Some(request) = items.get(self.list_selected) else { return Action::None };
        let pending = request.status == RequestStatus::Pending;
        match code {
            KeyCode::Char('a') if pending && self.manages() => {
                return Action::Decide { id: request.id.clone(), approve: true };
            }
            KeyCode::Char('d') if pending && self.manages() => {
                self.ask(
                    format!("Decline “{}” for {}?", request.title, request.requested_by),
                    Action::Decide { id: request.id.clone(), approve: false },
                );
            }
            KeyCode::Char('x' | 'D') | KeyCode::Delete => {
                let own = self.me.as_ref().is_some_and(|me| me.username == request.requested_by);
                if own || self.manages() {
                    self.ask(
                        format!("Withdraw the request for “{}”?", request.title),
                        Action::RemoveRequest(request.id.clone()),
                    );
                }
            }
            _ => {}
        }
        Action::None
    }

    fn on_history_key(&mut self, code: KeyCode) -> Action {
        let entries = self.history();
        if self.move_in_list(code, entries.len()) {
            return Action::None;
        }
        if code == KeyCode::Enter
            && let Some(id) = entries.get(self.list_selected).and_then(|e| e.job.clone())
        {
            if let Some(at) = self.review_list().iter().position(|j| j.id == id) {
                self.review_selected = at;
                self.screen = Screen::Review;
                return self.report_to_load();
            }
            if let Some(at) = self.download_rows().iter().position(|row| row_id(*row) == id) {
                self.job_selected = at;
                self.screen = Screen::Downloads;
            }
        }
        Action::None
    }

    fn on_integrations_key(&mut self, code: KeyCode) -> Action {
        let items: Vec<delune_core::api::Integration> = self.integrations.clone().unwrap_or_default();
        // Soulseek sits on top of the list, before every integration.
        if self.move_in_list(code, items.len() + 1) {
            return Action::None;
        }
        let Some(item) = self.list_selected.checked_sub(1).and_then(|i| items.get(i)) else {
            if matches!(code, KeyCode::Enter | KeyCode::Char('c' | ' ')) {
                self.say("Soulseek is always searched first.", false);
            }
            return Action::None;
        };
        match code {
            KeyCode::Enter | KeyCode::Char('c') if item.credential_set => Action::CheckIntegration(item.provider),
            KeyCode::Enter | KeyCode::Char('c') => {
                self.say(format!("Connect {} in Settings → Integrations on the web or the iPhone.", item.name), true);
                Action::None
            }
            // The switch works with a login that doesn't need reconnecting, as on the web.
            KeyCode::Char(' ') if !item.credential_set => {
                self.say(format!("Connect {} first: it switches on once its login checks out.", item.name), true);
                Action::None
            }
            KeyCode::Char(' ') if item.state == delune_core::api::IntegrationState::NeedsReconnect => {
                self.say(format!("Reconnect {} in Settings → Integrations first.", item.name), true);
                Action::None
            }
            KeyCode::Char(' ') => Action::SwitchIntegration(item.provider, !item.enabled),
            _ => Action::None,
        }
    }

    fn go_to(&mut self, screen: u8) -> Action {
        let next = match screen {
            4 => Some(Screen::Wishlist),
            5 => Some(Screen::Requests),
            6 => Some(Screen::History),
            7 => Some(Screen::Integrations),
            _ => None,
        };
        if let Some(next) = next {
            if self.screen != next {
                self.list_selected = 0;
            }
            self.screen = next;
            return Action::None;
        }
        match screen {
            2 => self.screen = Screen::Downloads,
            3 => {
                self.screen = Screen::Review;
                return self.report_to_load();
            }
            _ => self.screen = Screen::Search,
        }
        Action::None
    }

    fn on_search_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        match self.focus {
            Focus::Input => self.on_input_key(code, modifiers),
            Focus::Results => self.on_results_key(code),
            Focus::Catalog => self.on_catalog_key(code),
            Focus::Page => self.on_page_key(code),
        }
    }

    fn on_input_key(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        match code {
            KeyCode::Enter if !self.query.trim().is_empty() => return Action::StartSearch(self.query.trim().into()),
            KeyCode::Esc | KeyCode::Down | KeyCode::Tab if !self.pages.is_empty() => self.focus = Focus::Page,
            // Esc never quits (q does, outside the box): it clears, then leaves the box.
            KeyCode::Esc if !self.query.is_empty() => self.query.clear(),
            KeyCode::Esc | KeyCode::Down | KeyCode::Tab if !self.results.is_empty() => self.focus = Focus::Results,
            KeyCode::Esc | KeyCode::Down | KeyCode::Tab if !self.catalog.is_empty() => self.focus = Focus::Catalog,
            KeyCode::Char('u') if ctrl => self.query.clear(),
            KeyCode::Char('w') if ctrl => {
                let kept = self.query.trim_end().rsplit_once(' ').map_or("", |(head, _)| head).len();
                self.query.truncate(if kept == 0 { 0 } else { kept + 1 });
            }
            KeyCode::Backspace => {
                self.query.pop();
            }
            KeyCode::Char(c) if !ctrl => self.query.push(c),
            _ => {}
        }
        Action::None
    }

    fn on_results_key(&mut self, code: KeyCode) -> Action {
        let last = self.results.len().saturating_sub(1);
        if matches!(
            code,
            KeyCode::Down
                | KeyCode::Up
                | KeyCode::PageDown
                | KeyCode::PageUp
                | KeyCode::End
                | KeyCode::Char('j' | 'k' | 'G')
        ) {
            self.browsed = true;
        }
        match code {
            KeyCode::Char('d') => return self.download_selected(),
            KeyCode::Char('b') => {
                if let Some(c) = self.selected_candidate().cloned() {
                    let artist = matching::artist_from_folder(c.parent.as_deref());
                    return self.best_copy(artist, c.title, None);
                }
            }
            KeyCode::Enter | KeyCode::Char('o') => {
                if let Some(c) = self.selected_candidate().cloned() {
                    self.open_release(c);
                }
            }
            KeyCode::Char('i') => {
                if let Some(c) = self.selected_candidate().cloned() {
                    return self.album_info(&c);
                }
            }
            KeyCode::Char('a') => {
                if let Some(artist) =
                    self.selected_candidate().and_then(|c| matching::artist_from_folder(c.parent.as_deref()))
                {
                    return self.open_artist(artist);
                }
                self.say("This folder doesn't say who the artist is.", true);
            }
            KeyCode::Tab | KeyCode::Left | KeyCode::Char('h') if !self.catalog.is_empty() => {
                self.focus = Focus::Catalog;
            }
            KeyCode::Esc | KeyCode::Tab => self.focus = Focus::Input,
            KeyCode::Up | KeyCode::Char('k') if self.selected == 0 => self.focus = Focus::Input,
            KeyCode::Up | KeyCode::Char('k') if self.results.is_empty() => self.focus = Focus::Input,
            KeyCode::Up | KeyCode::Char('k') => self.selected -= 1,
            KeyCode::Down | KeyCode::Char('j') => self.selected = (self.selected + 1).min(last),
            KeyCode::PageDown => self.selected = (self.selected + 10).min(last),
            KeyCode::PageUp => self.selected = self.selected.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => self.selected = 0,
            KeyCode::End | KeyCode::Char('G') => self.selected = last,
            _ => {}
        }
        Action::None
    }

    fn on_catalog_key(&mut self, code: KeyCode) -> Action {
        let last = self.catalog.len().saturating_sub(1);
        match code {
            KeyCode::Up | KeyCode::Char('k') if self.catalog_selected == 0 => self.focus = Focus::Input,
            KeyCode::Up | KeyCode::Char('k') => self.catalog_selected -= 1,
            KeyCode::Down | KeyCode::Char('j') => self.catalog_selected = (self.catalog_selected + 1).min(last),
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') if !self.results.is_empty() => {
                self.focus = Focus::Results;
            }
            KeyCode::Tab | KeyCode::Esc => self.focus = Focus::Input,
            KeyCode::Enter | KeyCode::Char('o') => match self.catalog.get(self.catalog_selected).cloned() {
                Some(CatalogItem::Artist(a)) => return self.open_artist(a.name),
                Some(CatalogItem::Album(a)) => return self.open_album(Some(a.artist), a.title),
                None => {}
            },
            KeyCode::Char('b') => match self.catalog.get(self.catalog_selected).cloned() {
                Some(CatalogItem::Album(a)) => return self.best_copy(Some(a.artist), a.title, a.year),
                Some(CatalogItem::Artist(_)) => self.say("Pick one of their albums first.", true),
                None => {}
            },
            _ => {}
        }
        Action::None
    }

    fn on_page_key(&mut self, code: KeyCode) -> Action {
        if let Some(Page::Release { .. }) = self.pages.last() {
            return self.on_release_key(code);
        }
        if let Some(Page::Playlist { .. }) = self.pages.last() {
            return self.on_playlist_key(code);
        }
        let Some(page) = self.pages.last_mut() else {
            self.focus = Focus::Input;
            return Action::None;
        };
        let last = page.len().saturating_sub(1);
        match code {
            KeyCode::Up | KeyCode::Char('k') => {
                let selected = page.selected_mut();
                *selected = selected.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let selected = page.selected_mut();
                *selected = (*selected + 1).min(last);
            }
            KeyCode::Home | KeyCode::Char('g') => *page.selected_mut() = 0,
            KeyCode::End | KeyCode::Char('G') => *page.selected_mut() = last,
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.close_page(),
            KeyCode::Tab => self.focus = Focus::Input,
            KeyCode::Enter | KeyCode::Char('o') => {
                if let Page::Artist { name, info: Loadable::Ready(info), selected } = page
                    && let Some(album) = info.albums.get(*selected)
                {
                    let (artist, title) = (name.clone(), album.title.clone());
                    return self.open_album(Some(artist), title);
                }
                if let Page::Album { .. } = page {
                    return self.search_page();
                }
            }
            KeyCode::Char('d') => {
                if let Page::Album { source: Some(source), .. } = page {
                    let source = (**source).clone();
                    return self.download(source, None);
                }
                return self.search_page();
            }
            KeyCode::Char('s') => return self.search_page(),
            KeyCode::Char('b') => {
                let wanted = match page {
                    Page::Album { artist, title, info, .. } => {
                        let year = if let Loadable::Ready(info) = info { info.year } else { None };
                        let artist = match info {
                            Loadable::Ready(info) => info.artist.clone().or_else(|| artist.clone()),
                            _ => artist.clone(),
                        };
                        Some((artist, title.clone(), year))
                    }
                    Page::Artist { name, info: Loadable::Ready(info), selected } => {
                        info.albums.get(*selected).map(|a| (Some(name.clone()), a.title.clone(), a.year))
                    }
                    _ => None,
                };
                if let Some((artist, album, year)) = wanted {
                    return self.best_copy(artist, album, year);
                }
            }
            KeyCode::Char('a') => {
                if let Page::Album { artist: Some(artist), .. } = page {
                    let artist = artist.clone();
                    return self.open_artist(artist);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn on_release_key(&mut self, code: KeyCode) -> Action {
        let Some(Page::Release { candidate, selected, excluded }) = self.pages.last() else { return Action::None };
        let candidate = (**candidate).clone();
        let audio: Vec<String> = candidate.files.iter().filter(|f| f.audio).map(|f| f.path.clone()).collect();
        let last = audio.len().saturating_sub(1);
        let current = *selected;
        let mut chosen = self.excluded_files(&candidate, excluded.as_ref());
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.set_release_selected(current.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => self.set_release_selected((current + 1).min(last)),
            KeyCode::Home | KeyCode::Char('g') => self.set_release_selected(0),
            KeyCode::End | KeyCode::Char('G') => self.set_release_selected(last),
            KeyCode::PageDown => self.set_release_selected((current + 10).min(last)),
            KeyCode::PageUp => self.set_release_selected(current.saturating_sub(10)),
            KeyCode::Char(' ') => {
                if let Some(path) = audio.get(current) {
                    if !chosen.remove(path) {
                        chosen.insert(path.clone());
                    }
                    self.set_release_excluded(chosen);
                    self.set_release_selected((current + 1).min(last));
                }
            }
            // Every track, or none.
            KeyCode::Char('t') => {
                let all_picked = chosen.is_empty();
                self.set_release_excluded(if all_picked { audio.iter().cloned().collect() } else { HashSet::new() });
            }
            KeyCode::Char('d') | KeyCode::Enter => {
                let picked: Vec<String> = audio.iter().filter(|p| !chosen.contains(*p)).cloned().collect();
                if picked.is_empty() {
                    self.say("Nothing is ticked. Space ticks a track, t ticks them all.", true);
                    return Action::None;
                }
                let narrowed = (picked.len() < audio.len()).then_some(picked.as_slice());
                return self.download(candidate, narrowed);
            }
            KeyCode::Char('i') => return self.album_info(&candidate),
            KeyCode::Char('b') => {
                let artist = matching::artist_from_folder(candidate.parent.as_deref());
                return self.best_copy(artist, candidate.title, None);
            }
            KeyCode::Char('a') => {
                if let Some(artist) = matching::artist_from_folder(candidate.parent.as_deref()) {
                    return self.open_artist(artist);
                }
                self.say("This folder doesn't say who the artist is.", true);
            }
            KeyCode::Char('s') => {
                let artist = matching::artist_from_folder(candidate.parent.as_deref());
                let query = artist.map_or_else(|| candidate.title.clone(), |a| format!("{a} {}", candidate.title));
                self.query.clone_from(&query);
                return Action::StartSearch(query);
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.close_page(),
            KeyCode::Tab => self.focus = Focus::Input,
            _ => {}
        }
        Action::None
    }

    fn on_playlist_key(&mut self, code: KeyCode) -> Action {
        let Some(Page::Playlist { url, title, info, selected, skipped }) = self.pages.last_mut() else {
            return Action::None;
        };
        let albums = match info {
            Loadable::Ready(info) => info.albums.clone(),
            _ => Vec::new(),
        };
        let last = albums.len().saturating_sub(1);
        match code {
            KeyCode::Up | KeyCode::Char('k') => *selected = selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *selected = (*selected + 1).min(last),
            KeyCode::Home | KeyCode::Char('g') => *selected = 0,
            KeyCode::End | KeyCode::Char('G') => *selected = last,
            KeyCode::PageDown => *selected = (*selected + 10).min(last),
            KeyCode::PageUp => *selected = selected.saturating_sub(10),
            KeyCode::Char(' ') => {
                let current = *selected;
                if albums.get(current).is_some_and(|a| !a.in_library) && !skipped.remove(&current) {
                    skipped.insert(current);
                }
                *selected = (current + 1).min(last);
            }
            KeyCode::Enter | KeyCode::Char('o') => {
                if let Some(album) = albums.get(*selected) {
                    let (artist, title) = (album.artist.clone(), album.album.clone());
                    return self.open_album(Some(artist), title);
                }
            }
            KeyCode::Char('b') => {
                let (playlist, url) = (title.clone(), url.clone());
                let wanted: Vec<HuntRequest> = albums
                    .iter()
                    .enumerate()
                    .filter(|(i, a)| !a.in_library && !skipped.contains(i))
                    .map(|(_, a)| HuntRequest {
                        cover: a.cover.clone(),
                        deezer_id: a.deezer_id,
                        playlist: Some(playlist.clone()),
                        ..hunt_request(a.artist.clone(), a.album.clone(), a.year)
                    })
                    .collect();
                if wanted.is_empty() {
                    self.say("Nothing to get: tick an album with space.", true);
                } else if !self.can_hunt() {
                    self.say("Your account can't start downloads. Ask an admin.", true);
                } else {
                    let count = wanted.len();
                    let albums = if count == 1 { "album".to_owned() } else { format!("{count} albums") };
                    self.ask(format!("Get the best copy of {albums} from “{playlist}”?"), Action::Hunts(wanted));
                    // Then make it a Navidrome playlist: asked every time, unless they've
                    // chosen to always have it done.
                    let mirror = Action::NavidromePlaylist(url);
                    let auto = self.me.as_ref().is_some_and(|me| me.preferences.auto_playlists);
                    if let Some(confirm) = self.confirm.as_mut() {
                        confirm.then = Some(if auto {
                            Then::Do(mirror)
                        } else {
                            Then::Ask(Box::new(Confirm { prompt: "Make playlist?".into(), action: mirror, then: None }))
                        });
                    }
                }
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.close_page(),
            KeyCode::Tab => self.focus = Focus::Input,
            _ => {}
        }
        Action::None
    }

    /// The pick-a-copy list: move, pick one, or close it.
    fn on_pick_key(&mut self, code: KeyCode) -> Action {
        let options = self.picking_hunt().map_or(0, |h| h.options.len());
        let Some(picking) = self.picking.as_mut() else { return Action::None };
        match code {
            KeyCode::Up | KeyCode::Char('k') => picking.selected = picking.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                picking.selected = (picking.selected + 1).min(options.saturating_sub(1));
            }
            KeyCode::Enter | KeyCode::Char('d') => {
                let chosen = self.picking_hunt().and_then(|h| {
                    let picking = self.picking.as_ref()?;
                    h.options.get(picking.selected).map(|o| (h.id.clone(), o.candidate.id.clone()))
                });
                self.picking = None;
                if let Some((hunt, candidate)) = chosen {
                    return Action::PickCopy { hunt, candidate };
                }
            }
            _ => self.picking = None,
        }
        Action::None
    }

    fn set_release_selected(&mut self, value: usize) {
        if let Some(Page::Release { selected, .. }) = self.pages.last_mut() {
            *selected = value;
        }
    }

    fn set_release_excluded(&mut self, value: HashSet<String>) {
        if let Some(Page::Release { excluded, .. }) = self.pages.last_mut() {
            *excluded = Some(value);
        }
    }

    fn close_page(&mut self) {
        self.pages.pop();
        if self.pages.is_empty() {
            self.focus = if self.results.is_empty() {
                if self.catalog.is_empty() { Focus::Input } else { Focus::Catalog }
            } else {
                Focus::Results
            };
        }
    }

    /// One person's folder, to look through and download from.
    fn open_release(&mut self, candidate: Candidate) {
        let artist = matching::artist_from_folder(candidate.parent.as_deref());
        self.want_cover(artist, &candidate.title);
        self.pages.push(Page::Release { candidate: Box::new(candidate), selected: 0, excluded: None });
        self.focus = Focus::Page;
    }

    /// The catalogue's page for a release's album, still able to download that copy.
    fn album_info(&mut self, candidate: &Candidate) -> Action {
        let artist = matching::artist_from_folder(candidate.parent.as_deref());
        let action = self.open_album(artist, candidate.title.clone());
        if let Some(Page::Album { source, .. }) = self.pages.last_mut() {
            *source = Some(Box::new(candidate.clone()));
        }
        action
    }

    /// Search Soulseek for what the open page shows.
    fn search_page(&mut self) -> Action {
        let query = match self.pages.last() {
            Some(Page::Artist { name, info: Loadable::Ready(info), selected }) => {
                info.albums.get(*selected).map(|a| format!("{name} {}", a.title))
            }
            Some(Page::Album { artist, title, .. }) => {
                Some(artist.as_deref().map_or_else(|| title.clone(), |a| format!("{a} {title}")))
            }
            _ => None,
        };
        query.map_or(Action::None, |q| {
            self.query.clone_from(&q);
            Action::StartSearch(q)
        })
    }

    fn open_artist(&mut self, name: String) -> Action {
        self.pages.push(Page::Artist { name: name.clone(), info: Loadable::Loading, selected: 0 });
        self.focus = Focus::Page;
        Action::Artist(name)
    }

    fn open_album(&mut self, artist: Option<String>, title: String) -> Action {
        self.want_cover(artist.clone(), &title);
        self.pages.push(Page::Album {
            artist: artist.clone(),
            title: title.clone(),
            info: Loadable::Loading,
            selected: 0,
            source: None,
        });
        self.focus = Focus::Page;
        Action::Album { key: page_key(artist.as_deref(), &title), artist, title }
    }

    fn download_selected(&mut self) -> Action {
        let Some(candidate) = self.selected_candidate().cloned() else { return Action::None };
        self.download(candidate, None)
    }

    /// Download a release, or only `picked` of its audio files (with its artwork and
    /// other extras), checking first what you already have.
    fn download(&mut self, mut candidate: Candidate, picked: Option<&[String]>) -> Action {
        let title = candidate.title.clone();
        if let Some(picked) = picked {
            candidate.files.retain(|f| !f.audio || picked.contains(&f.path));
            candidate.audio_files = u32::try_from(picked.len()).unwrap_or(u32::MAX);
        }
        if !self.can_download() {
            if self.me.as_ref().is_some_and(|me| me.permissions.request) {
                self.ask(format!("Ask an admin for “{title}”?"), Action::Request(Box::new(candidate)));
            } else {
                self.say("Your account can't start downloads. Ask an admin.", true);
            }
            return Action::None;
        }
        let download = Action::Download(Box::new(candidate.clone()));
        if picked.is_some() {
            // Chosen by hand: no second-guessing which tracks.
            return match self.mark_for(&candidate) {
                Some(Mark::Downloading(_) | Mark::Queued) => {
                    self.say("Already downloading this copy. Press 2 to watch it.", false);
                    Action::None
                }
                _ => download,
            };
        }
        match self.mark_for(&candidate) {
            Some(Mark::Downloading(_) | Mark::Queued) => {
                self.say("Already downloading this copy. Press 2 to watch it.", false);
            }
            Some(Mark::Review) => self.say("Already downloaded. It's waiting in Review (3).", false),
            Some(Mark::InLibrary | Mark::Imported) => {
                let quality = self
                    .library_for(&candidate)
                    .and_then(|l| l.quality_label.clone())
                    .map(|q| format!(" as {q}"))
                    .unwrap_or_default();
                self.ask(format!("“{title}” is already in your library{quality}. Download it again?"), download);
            }
            Some(Mark::Partial(owned)) => {
                // Only what the library is missing, with the artwork and other extras.
                let mut missing = candidate.clone();
                if let Some(library) = self.library_for(&candidate) {
                    let titles: Vec<String> = library.tracks.iter().map(|t| matching::title_key(&t.title)).collect();
                    missing.files.retain(|f| !f.audio || !matching::owns(&titles, &f.name));
                }
                let count = owned.total - owned.owned;
                missing.audio_files = u32::try_from(count).unwrap_or(u32::MAX);
                return {
                    self.say(
                        format!(
                            "You have {} of these {} songs; getting the {count} missing.",
                            owned.owned, owned.total
                        ),
                        false,
                    );
                    Action::Download(Box::new(missing))
                };
            }
            Some(Mark::OtherCopy) => {
                self.ask(format!("Another copy of “{title}” is already downloading. Get this one too?"), download);
            }
            Some(Mark::Failed) | None => return download,
        }
        Action::None
    }

    fn on_downloads_key(&mut self, code: KeyCode) -> Action {
        let (last, hunt, job) = {
            let rows = self.download_rows();
            let (hunt, job) = match rows.get(self.job_selected) {
                Some(DownloadRow::Hunt(h)) => (Some((*h).clone()), None),
                Some(DownloadRow::Job(j)) => (None, Some((*j).clone())),
                None => (None, None),
            };
            (rows.len().saturating_sub(1), hunt, job)
        };
        if let Some(hunt) = hunt
            && let Some(action) = self.on_hunt_key(code, &hunt)
        {
            return action;
        }
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.job_selected = self.job_selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.job_selected = (self.job_selected + 1).min(last),
            KeyCode::Home | KeyCode::Char('g') => self.job_selected = 0,
            KeyCode::End | KeyCode::Char('G') => self.job_selected = last,
            KeyCode::PageDown => self.job_selected = (self.job_selected + 10).min(last),
            KeyCode::PageUp => self.job_selected = self.job_selected.saturating_sub(10),
            KeyCode::Esc => {
                self.screen = Screen::Search;
            }
            KeyCode::Char('i') => {
                self.show_imported = !self.show_imported;
                self.job_selected = self.job_selected.min(self.download_rows().len().saturating_sub(1));
            }
            KeyCode::Char('s' | ' ') => {
                if let Some(job) = job {
                    let fetched = job.folder.is_empty();
                    return match job.status {
                        JobStatus::Queued | JobStatus::Downloading => Action::Stop(job.id),
                        JobStatus::Failed | JobStatus::Cancelled if fetched => {
                            self.say("Fetched downloads can't resume. Press f to find another copy.", true);
                            Action::None
                        }
                        JobStatus::Failed | JobStatus::Cancelled => Action::Resume(job.id),
                        _ => Action::None,
                    };
                }
            }
            KeyCode::Char('p') => {
                if let Some(job) = job {
                    if job.waiting_for_slot.is_some() {
                        return Action::Prioritise(job.id);
                    }
                    self.say("Only downloads waiting for a turn can go first.", true);
                }
            }
            KeyCode::Char('x' | 'D') | KeyCode::Delete => {
                if let Some(job) = job {
                    let what = if job.status == JobStatus::Imported {
                        format!("Forget “{}”? The imported album stays in your library.", job.title)
                    } else {
                        format!("Remove “{}” and its downloaded files?", job.title)
                    };
                    self.ask(what, Action::Remove(job.id));
                }
            }
            KeyCode::Char('f') => {
                if let Some(job) = job {
                    return self.find_another(&job);
                }
            }
            KeyCode::Enter | KeyCode::Char('r') => {
                if let Some(job) = job.filter(|j| matches!(j.status, JobStatus::Ready | JobStatus::Imported)) {
                    self.screen = Screen::Review;
                    self.review_selected = self.review_list().iter().position(|j| j.id == job.id).unwrap_or(0);
                    self.report_scroll = 0;
                    return self.report_to_load();
                }
            }
            _ => {}
        }
        Action::None
    }

    /// Keys for a hunt's row; `None` leaves the key to the list.
    fn on_hunt_key(&mut self, code: KeyCode, hunt: &Hunt) -> Option<Action> {
        match code {
            KeyCode::Enter | KeyCode::Char('o') if Self::pickable(hunt) => {
                self.picking = Some(Picking { hunt: hunt.id.clone(), selected: 0 });
            }
            KeyCode::Enter | KeyCode::Char('o') if hunt.status == HuntStatus::Review => {
                let id = hunt.download_id.clone()?;
                self.screen = Screen::Review;
                self.review_selected = self.review_list().iter().position(|j| j.id == id).unwrap_or(0);
                self.report_scroll = 0;
                return Some(self.report_to_load());
            }
            KeyCode::Char('r') if matches!(hunt.status, HuntStatus::NeedsPick | HuntStatus::Watching) => {
                return Some(Action::RetryHunt(hunt.id.clone()));
            }
            KeyCode::Char('x' | 'D') | KeyCode::Delete => {
                self.ask(format!("Stop getting “{}”?", hunt.album), Action::StopHunt(hunt.id.clone()));
            }
            KeyCode::Char('s' | ' ' | 'p' | 'f') | KeyCode::Enter => {}
            _ => return None,
        }
        Some(Action::None)
    }

    /// Search again for a download's album.
    fn find_another(&mut self, job: &DownloadJob) -> Action {
        let artist = matching::artist_from_folder(job.parent.as_deref());
        let query = artist.map_or_else(|| job.title.clone(), |a| format!("{a} {}", job.title));
        self.screen = Screen::Search;
        self.query.clone_from(&query);
        Action::StartSearch(query)
    }

    fn on_review_key(&mut self, code: KeyCode) -> Action {
        let shown: Vec<DownloadJob> = self.review_list().into_iter().cloned().collect();
        let last = shown.len().saturating_sub(1);
        let job = shown.get(self.review_selected).cloned();
        match code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.review_selected = self.review_selected.saturating_sub(1);
                self.report_scroll = 0;
                return self.report_to_load();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.review_selected = (self.review_selected + 1).min(last);
                self.report_scroll = 0;
                return self.report_to_load();
            }
            KeyCode::PageDown | KeyCode::Char('J') => self.report_scroll = self.report_scroll.saturating_add(10),
            KeyCode::PageUp | KeyCode::Char('K') => self.report_scroll = self.report_scroll.saturating_sub(10),
            KeyCode::Esc => self.screen = Screen::Search,
            KeyCode::Char('i' | 'a') => {
                let Some(job) = job.filter(|j| j.status == JobStatus::Ready) else { return Action::None };
                if !self.can_import(&job) {
                    self.say("An admin needs to approve this before it goes into the library.", true);
                    return Action::None;
                }
                let blocked = match self.reports.get(&job.id) {
                    Some(Loadable::Ready(report)) => report.blocked_reason.clone(),
                    Some(Loadable::Failed(message)) => Some(message.clone()),
                    _ => Some("The files are still being checked.".into()),
                };
                if let Some(reason) = blocked {
                    self.say(reason, true);
                } else {
                    let replaces = match self.reports.get(&job.id) {
                        Some(Loadable::Ready(report)) if !report.conflicts.is_empty() => {
                            format!(" It replaces {} file(s) already there.", report.conflicts.len())
                        }
                        _ => String::new(),
                    };
                    self.ask(format!("Import “{}” into the library?{replaces}", job.title), Action::Import(job.id));
                }
            }
            KeyCode::Char('x' | 'D') | KeyCode::Delete => {
                if let Some(job) = job {
                    let what = if job.status == JobStatus::Imported {
                        format!("Forget “{}”? The album stays in your library.", job.title)
                    } else {
                        format!("Discard “{}” and its downloaded files?", job.title)
                    };
                    self.ask(what, Action::Remove(job.id));
                }
            }
            KeyCode::Char('f') => {
                if let Some(job) = job {
                    return self.find_another(&job);
                }
            }
            KeyCode::Char('R') => {
                if let Some(job) = job {
                    self.reports.remove(&job.id);
                    return self.report_to_load();
                }
            }
            _ => {}
        }
        Action::None
    }

    /// Ask for the selected job's review report if we don't have it yet.
    pub fn report_to_load(&mut self) -> Action {
        let Some((id, review, status)) =
            self.review_list().get(self.review_selected).map(|j| (j.id.clone(), j.review, j.status))
        else {
            return Action::None;
        };
        if status == JobStatus::Ready && review == ReviewState::Ready && !self.reports.contains_key(&id) {
            self.reports.insert(id.clone(), Loadable::Loading);
            return Action::LoadReport(id);
        }
        Action::None
    }

    /// The selected result's cover, for the panel under the results.
    pub fn want_selected_cover(&mut self) {
        if self.moving || self.screen != Screen::Search || !self.pages.is_empty() {
            return;
        }
        if let Some(c) = self.selected_candidate() {
            let (artist, title) = (matching::artist_from_folder(c.parent.as_deref()), c.title.clone());
            self.want_cover(artist, &title);
        }
    }

    /// Library lookups for results near the selection that haven't been looked up.
    pub fn lookups_wanted(&mut self) -> Vec<Action> {
        if self.results.is_empty() {
            return Vec::new();
        }
        let context = match &self.search {
            SearchState::Running { query, .. } | SearchState::Done { query, .. } => query.clone(),
            _ => self.query.clone(),
        };
        let start = self.selected.saturating_sub(LOOKUP_WINDOW);
        let end = (self.selected + LOOKUP_WINDOW).min(self.results.len());
        let mut wanted = Vec::new();
        for candidate in &self.results[start..end] {
            let artist = matching::artist_from_folder(candidate.parent.as_deref());
            let key = library_key(artist.as_deref(), &candidate.title);
            if self.library.contains_key(&key) {
                continue;
            }
            self.library.insert(key.clone(), None);
            wanted.push(Action::Library { key, artist, album: candidate.title.clone(), context: context.clone() });
        }
        wanted
    }

    // ----- Messages -----

    pub fn on_message(&mut self, msg: Message) {
        match msg {
            Message::Status(Ok((health, soulseek))) => self.connection = Connection::Connected { health, soulseek },
            Message::Status(Err(e)) => self.connection = Connection::Unreachable(e),
            Message::Me(me) => self.me = me,
            Message::SearchError(e) => self.search = SearchState::Failed(e),
            Message::Search(event) => self.on_search_event(event),
            Message::Catalog(query, result) => {
                let current = match &self.search {
                    SearchState::Running { query, .. } | SearchState::Done { query, .. } => query.as_str(),
                    _ => self.query.as_str(),
                };
                if query != current {
                    return;
                }
                if let Ok(found) = result {
                    self.catalog = found
                        .artists
                        .into_iter()
                        .take(3)
                        .map(CatalogItem::Artist)
                        .chain(found.albums.into_iter().take(8).map(CatalogItem::Album))
                        .collect();
                    self.catalog_selected = 0;
                    if self.focus == Focus::Catalog && self.catalog.is_empty() {
                        self.focus = Focus::Input;
                    }
                }
            }
            Message::Library(key, found) => {
                self.library.insert(key, Some(found));
            }
            Message::Artist(name, result) => {
                if let Ok(Some(url)) = result.as_ref().map(|a| a.picture.clone()) {
                    // Through delune's image proxy, which only fetches from known hosts.
                    let src: String = url::form_urlencoded::byte_serialize(url.as_bytes()).collect();
                    self.want_picture(&format!("artist:{name}"), &format!("/api/v1/artwork/image?src={src}"));
                }
                for page in &mut self.pages {
                    if let Page::Artist { name: n, info, .. } = page
                        && *n == name
                    {
                        *info = match &result {
                            Ok(found) => Loadable::Ready(Box::new(found.clone())),
                            Err(e) => Loadable::Failed(e.clone()),
                        };
                    }
                }
            }
            Message::Album(key, result) => {
                for page in &mut self.pages {
                    if let Page::Album { artist, title, info, .. } = page
                        && page_key(artist.as_deref(), title) == key
                    {
                        *info = match &result {
                            Ok(found) => Loadable::Ready(Box::new(found.clone())),
                            Err(e) => Loadable::Failed(e.clone()),
                        };
                    }
                }
            }
            Message::Jobs(jobs) => self.on_jobs(jobs),
            Message::Hunts(hunts) => self.on_hunts(hunts),
            Message::Wishlist(items) => {
                self.wishlist = Some(items);
                self.clamp_list();
            }
            Message::Requests(items) => {
                self.requests = Some(items);
                self.clamp_list();
            }
            Message::Integrations(items) => {
                self.integrations = Some(items);
                self.clamp_list();
            }
            Message::Playlist(url, result) => {
                for page in &mut self.pages {
                    if let Page::Playlist { url: u, info, .. } = page
                        && *u == url
                    {
                        *info = match &result {
                            Ok(found) => Loadable::Ready(Box::new(found.clone())),
                            Err(e) => Loadable::Failed(e.clone()),
                        };
                    }
                }
            }
            Message::Report(id, result) => {
                let report = result.map_or_else(Loadable::Failed, |r| Loadable::Ready(Box::new(r)));
                self.reports.insert(id, report);
            }
            Message::Picture(key, image) => {
                self.canvas.borrow_mut().fitted.remove(&key);
                self.pictures.insert(key, image.map_or(Picture::Missing, |i| Picture::Ready(Arc::new(i))));
            }
            Message::Notice(Ok(text)) => self.say(text, false),
            Message::Notice(Err(text)) => self.say(text, true),
            Message::SignedOut => self.signed_out = true,
        }
    }

    fn clamp_list(&mut self) {
        let len = match self.screen {
            Screen::Wishlist => self.wishlist_list().len(),
            Screen::Requests => self.request_list().len(),
            Screen::History => self.history().len(),
            Screen::Integrations => self.integrations.as_ref().map_or(0, Vec::len) + 1,
            _ => return,
        };
        self.list_selected = self.list_selected.min(len.saturating_sub(1));
    }

    fn on_jobs(&mut self, jobs: Vec<DownloadJob>) {
        let now = Instant::now();
        let selected_id = self.download_rows().get(self.job_selected).map(|r| row_id(*r).to_owned());
        let reviewing_id = self.review_list().get(self.review_selected).map(|j| j.id.clone());
        for job in &jobs {
            // Reviews that were redone need fetching again.
            let stale = job.review != ReviewState::Ready
                || self.jobs.iter().any(|old| old.id == job.id && old.review != ReviewState::Ready);
            if stale && !matches!(self.reports.get(&job.id), Some(Loadable::Loading)) {
                self.reports.remove(&job.id);
            }
            if matching::in_flight(job) {
                let rate = self.rates.get(&job.id).copied();
                let per_sec = rate.map_or(0.0, |r| {
                    let secs = now.duration_since(r.at).as_secs_f64();
                    if secs < 0.5 {
                        return r.per_sec;
                    }
                    #[allow(clippy::cast_precision_loss)] // display only
                    let instant = job.bytes.saturating_sub(r.bytes) as f64 / secs;
                    if r.per_sec == 0.0 { instant } else { r.per_sec.mul_add(0.6, instant * 0.4) }
                });
                if rate.is_none_or(|r| now.duration_since(r.at).as_secs_f64() >= 0.5) {
                    self.rates.insert(job.id.clone(), Rate { bytes: job.bytes, at: now, per_sec });
                }
            } else {
                self.rates.remove(&job.id);
            }
        }
        self.jobs = jobs;
        self.jobs_loaded = true;
        self.keep_download_selected(selected_id);
        let review = self.review_list();
        let index = reviewing_id.and_then(|id| review.iter().position(|j| j.id == id));
        let len = review.len();
        self.review_selected = index.unwrap_or(self.review_selected).min(len.saturating_sub(1));
    }

    /// Keep the same row selected on Downloads as the list reorders.
    fn keep_download_selected(&mut self, id: Option<String>) {
        let rows = self.download_rows();
        let index = id.and_then(|id| rows.iter().position(|r| row_id(*r) == id));
        let len = rows.len();
        self.job_selected = index.unwrap_or(self.job_selected).min(len.saturating_sub(1));
    }

    fn on_hunts(&mut self, hunts: Vec<Hunt>) {
        let selected_id = self.download_rows().get(self.job_selected).map(|r| row_id(*r).to_owned());
        self.hunts = hunts;
        self.keep_download_selected(selected_id);
        if self.picking_hunt().is_none_or(|h| !Self::pickable(h)) {
            self.picking = None;
        }
    }

    pub fn on_search_event(&mut self, event: SearchEvent) {
        match event {
            SearchEvent::Resolved { link } => {
                if link.kind == EntityKind::Playlist {
                    let url = match &self.search {
                        SearchState::Running { query, .. } | SearchState::Done { query, .. } => query.clone(),
                        _ => self.query.clone(),
                    };
                    self.pages.push(Page::Playlist {
                        url: url.clone(),
                        title: link.title.clone(),
                        info: Loadable::Loading,
                        selected: 0,
                        skipped: HashSet::new(),
                    });
                    self.focus = Focus::Page;
                    self.effects.push(Action::PlaylistAlbums(url));
                }
                self.resolved = Some(*link);
            }
            SearchEvent::Started { query, timeout_secs, .. } => {
                let peers = match self.search {
                    SearchState::Running { peers, .. } => peers,
                    _ => 0,
                };
                self.search = SearchState::Running {
                    query,
                    started: Instant::now(),
                    timeout: Duration::from_secs(timeout_secs.into()),
                    peers,
                };
            }
            SearchEvent::Candidates { items } => {
                if let SearchState::Running { peers, .. } = &mut self.search {
                    *peers += 1;
                }
                // Until the person moves, the best result stays selected and the list stays at
                // the top; after that, their choice stays selected as results slot in.
                let selected_id = self.browsed.then(|| self.selected_candidate().map(|c| c.id.clone())).flatten();
                self.results.extend(items);
                Candidate::rank_for(&mut self.results, self.resolved.as_ref().and_then(ResolvedLink::release_tracks));
                self.selected = selected_id.and_then(|id| self.results.iter().position(|c| c.id == id)).unwrap_or(0);
            }
            SearchEvent::Finished { peers, .. } => {
                let query = match &self.search {
                    SearchState::Running { query, .. } => query.clone(),
                    _ => String::new(),
                };
                self.search = SearchState::Done { query, peers };
            }
            SearchEvent::Failed { error } => self.search = SearchState::Failed(error.message),
        }
    }

    /// Reset for a new search; the caller starts the stream.
    pub fn begin_search(&mut self, query: &str) {
        if let Some(task) = self.search_task.take() {
            task.abort();
        }
        query.clone_into(&mut self.query);
        self.results.clear();
        self.catalog.clear();
        self.catalog_selected = 0;
        self.pages.clear();
        self.resolved = None;
        self.selected = 0;
        self.browsed = false;
        self.screen = Screen::Search;
        // Results take the keys once searching, so 1 2 3 and the letters work straight away.
        self.focus = Focus::Results;
        self.search = SearchState::Running {
            query: query.to_owned(),
            started: Instant::now(),
            timeout: Duration::from_secs(20),
            peers: 0,
        };
    }
}

/// A Downloads row's id: the hunt's or the job's.
const fn row_id(row: DownloadRow<'_>) -> &str {
    match row {
        DownloadRow::Hunt(h) => h.id.as_str(),
        DownloadRow::Job(j) => j.id.as_str(),
    }
}

/// Whether a search looks like a pasted link rather than words.
#[must_use]
pub fn is_link(query: &str) -> bool {
    query.contains("://") || query.starts_with("www.")
}

/// An integration's state in a line, as the web and iPhone say it.
#[must_use]
pub fn integration_line(i: &delune_core::api::Integration) -> String {
    use delune_core::api::IntegrationState;
    match (&i.state, &i.account) {
        // The admin's switch is kept, but hunts skip it until it's reconnected.
        (IntegrationState::NeedsReconnect, _) if i.enabled => {
            "Needs reconnecting · On, but hunts skip it until it's reconnected".to_owned()
        }
        (IntegrationState::NeedsReconnect, _) => "Needs reconnecting".to_owned(),
        (IntegrationState::Connected, Some(account)) => {
            let mut parts = vec![format!("Connected as {}", account.account)];
            parts.extend(account.plan.clone());
            match account.lossless {
                Some(true) => parts.push("lossless".to_owned()),
                Some(false) => parts.push("lossless not on this plan".to_owned()),
                None => {}
            }
            parts.join(" · ")
        }
        (IntegrationState::Connected, None) => "Connected".to_owned(),
        // Saved but not connected: a check has run and gone wrong, or none has run yet.
        _ if i.credential_set => {
            let line =
                if i.checked_at.is_some() || i.last_error.is_some() { "Check failed" } else { "Not checked yet" };
            // Switched on, but hunts wait for its login to check out.
            if i.enabled { format!("{line} · On, but hunts skip it until its check passes") } else { line.to_owned() }
        }
        _ => "Not connected".to_owned(),
    }
}
