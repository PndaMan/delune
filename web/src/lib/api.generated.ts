// Generated from delune-core's API types. Don't edit by hand; regenerate with
// cargo run -q -p delune-core --example typescript --features ts > web/src/lib/api.generated.ts

export type Accent = "moon" | "aurora" | "dusk" | "ember" | "tide" | "fern"

export type AlbumFollow = {
  /**
   * The album's Deezer id.
   */
  id: number
  artist: string
  title: string
  cover: string | null
  added_by: string
  /**
   * Unix seconds.
   */
  since: number
  last_checked: number | null
  /**
   * Tracks on the album when last checked.
   */
  tracks: number
  /**
   * Tracks already put on the wishlist (as comparison keys), so each is asked for once.
   */
  queued: Array<string>
}

export type AlbumSize = {
  /**
   * Library-relative.
   */
  folder: string
  artist: string
  album: string
  bytes: number
}

export type AlbumSong = {
  disc: number
  position: number
  title: string
  artist: string | null
  duration_secs: number | null
  /**
   * The song on Deezer, so it can be fetched on its own.
   */
  deezer_id: number | null
  state: SongState
  /**
   * How much of it has come, while `getting`, when that's known.
   */
  percent: number | null
}

export type AlbumSongs = {
  /**
   * The library's copy. When it isn't `in-library`, there are no `songs`.
   */
  library: LibraryMatch
  tracklist: TracklistState
  /**
   * Every song in order. Only the library's own until `tracklist` is `known`.
   */
  songs: Array<AlbumSong>
  /**
   * Whether whoever asked may get the missing songs, and there's somewhere to get
   * them from (`POST /api/v1/library/album/missing`).
   */
  can_get: boolean
  /**
   * Missing songs on their way; none when nothing is.
   */
  getting: SongsOnTheWay | null
}

export type AlbumTag =
  | "album"
  | "album-artist"
  | "album-artist-sort"
  | "date"
  | "release-date"
  | "original-date"
  | "year"
  | "release-id"
  | "release-group-id"
  | "release-artist-id"
  | "release-type"
  | "version"
  | "label"
  | "catalog"
  | "disc-total"
  | "advisory"
  | "disc"
  | "track"
  | "track-total"

export type AlertDevice = {
  id: string
  label: string
  /**
   * Unix seconds.
   */
  added_at: number
}

export type AlertSettings = {
  /**
   * An ntfy topic address, like `https://ntfy.sh/my-delune`.
   */
  ntfy: string | null
  /**
   * A Discord webhook address.
   */
  discord: string | null
  /**
   * Kinds of notification that stay in delune only.
   */
  muted: Array<NotificationKind>
  /**
   * Browsers and phones that get push notifications.
   */
  devices: Array<AlertDevice>
  /**
   * The key browsers subscribe to push with.
   */
  push_key: string | null
  /**
   * ntfy messages open the delune app (`delune://open/...`) instead of the web UI.
   */
  app_links: boolean
}

export type AlertSettingsUpdate = {
  ntfy: string | null
  discord: string | null
  muted: Array<NotificationKind>
  /**
   * Open the delune app from ntfy messages; left out, the current choice stays.
   */
  app_links?: boolean | null
}

export type AlertTestResult = { channel: string; ok: boolean; message: string }

export type ApiError = {
  /**
   * Stable machine-readable code, e.g. `soulseek-not-configured`.
   */
  code: string
  /**
   * What happened and what to do about it, written for the end user.
   */
  message: string
}

export type Appearance = { theme: Theme; accent: Accent }

export type AttemptOutcome = "running" | "failed" | "stalled" | "faulty" | "ready"

export type AuthMode = "navidrome" | "open"

export type AutomationSettings = {
  /**
   * Look for better copies of lossy albums in the library.
   */
  quality_upgrades: boolean
  /**
   * What an upgrade must be.
   */
  upgrade_to: MinQuality
  /**
   * Download what automation finds (for review), or just list it.
   */
  auto_download: boolean
  /**
   * What album hunts aim for when several complete copies are on offer.
   */
  preferred_quality: PreferredQuality
}

export type BandcampAccount = {
  linked: boolean
  username: string | null
  name: string | null
  purchases: number
  /**
   * When purchases were last fetched (Unix seconds).
   */
  synced_at: number | null
  syncing: boolean
  /**
   * Why the last sync failed, such as an expired login.
   */
  problem: string | null
}

export type BandcampDownload = {
  /**
   * `flac` (the default), `mp3-320`, `mp3-v0`, `alac`, `aac-hi`, `vorbis`, `wav` or `aiff-lossless`.
   */
  format: string | null
}

export type BandcampOffer = {
  /**
   * The album's page on Bandcamp, where it's bought.
   */
  url: string
  title: string
  artist: string
  /**
   * The digital price; name-your-price albums give their minimum.
   */
  price: number | null
  currency: string | null
  name_your_price: boolean
  /**
   * The signed-in person's linked account has bought it.
   */
  owned: boolean
  /**
   * Their purchase, when owned, for downloading it again.
   */
  purchase: string | null
}

export type BandcampPurchase = {
  id: string
  title: string
  artist: string
  purchased_at: number | null
  art: string | null
  url: string | null
  /**
   * Bandcamp offers the files again.
   */
  downloadable: boolean
  /**
   * The download job fetching it, once one was started.
   */
  job: string | null
}

export type BulkResult = { count: number }

export type Candidate = {
  /**
   * Stable within a search: `username` + folder path.
   */
  id: string
  username: string
  /**
   * Full folder path as the peer shares it.
   */
  folder: string
  /**
   * Display title, usually the album folder name.
   */
  title: string
  /**
   * The folder above, usually the artist.
   */
  parent: string | null
  files: Array<CandidateFile>
  audio_files: number
  total_bytes: number
  /**
   * Sum of audio durations, when every audio file reports one.
   */
  duration_secs: number | null
  /**
   * The *lowest* quality among the audio files: what you're guaranteed to get.
   */
  quality: Quality | null
  quality_label: string | null
  /**
   * [`Quality::rank`] of `quality`; 0 when unknown.
   */
  quality_rank: number
  /**
   * Audio files differ in codec, depth or rate.
   */
  mixed_quality: boolean
  has_cover: boolean
  free_slot: boolean
  /**
   * Bytes per second.
   */
  avg_speed: number
  queue_length: number
  /**
   * How downloading from this user has gone before, if delune has.
   */
  peer: PeerHistory | null
}

export type CandidateFile = {
  /**
   * Full path as the peer shares it; what a download request names.
   */
  path: string
  name: string
  size: number
  audio: boolean
  quality: Quality | null
  quality_label: string | null
  duration_secs: number | null
}

export type ChatMessage = {
  id: number
  /**
   * Unix seconds.
   */
  at: number
  from: string
  text: string
  /**
   * Sent by this delune's Soulseek account.
   */
  outgoing: boolean
}

export type ChatOverview = {
  conversations: Array<ConversationSummary>
  /**
   * Rooms we're in first, then the busiest public rooms.
   */
  rooms: Array<RoomSummary>
}

export type ChatUpdate =
  | { type: "conversation"; username: string; message: ChatMessage }
  | { type: "room"; room: string; message: ChatMessage | null }
  | { type: "rooms" }

export type CheckProgress = { done: number; total: number }

export type CheckState = "problem" | "warning" | "ok" | "info"

export type ClearDownloads = { which: ClearWhich }

export type ClearWhich = "finished" | "failed"

export type Codec = "flac" | "alac" | "wav" | "aiff" | "mp3" | "aac" | "opus" | "vorbis"

export type Concert = {
  /**
   * Stable id, like `tm:G5vYZ9pQx`.
   */
  id: string
  artist: string
  /**
   * The local date, `2027-03-14`.
   */
  date: string
  /**
   * The local start time, `20:00`, when it's known.
   */
  time: string | null
  venue: string | null
  city: string | null
  /**
   * Where to buy tickets: always an `https` address on the ticket seller's site.
   */
  tickets: string | null
}

export type ConcertCity = { city: string | null }

export type Concerts = {
  /**
   * Whether this server can look concerts up (it was given a Ticketmaster key).
   */
  available: boolean
  /**
   * Your city; none means concert alerts are off.
   */
  city: string | null
  /**
   * Soonest first.
   */
  concerts: Array<Concert>
}

export type ConversationSummary = { username: string; last: ChatMessage | null; unread: number }

export type CoverProblem = "missing" | "small"

export type CredentialKind = "line" | "lines" | "sign-in"

export type DiagnosticCheck = {
  id: string
  /**
   * The part of delune it's about: `soulseek`, `sharing`, `library`, `downloads`, `services`.
   */
  area: string
  title: string
  state: CheckState
  summary: string
  /**
   * What to do about it, when something's wrong.
   */
  fix: string | null
  /**
   * Where in the app to do it.
   */
  link: string | null
}

export type Diagnostics = {
  /**
   * Unix seconds.
   */
  checked_at: number
  version: string
  /**
   * The git commit the server was deployed from, when it knows.
   */
  commit: string | null
  checks: Array<DiagnosticCheck>
}

export type Diary = {
  entries: Array<DiaryEntry>
  /**
   * Whether delune can read and set this person's Navidrome ratings. When not,
   * signing in again usually fixes it.
   */
  can_rate: boolean
  /**
   * Whether ratings in the library's files follow this person's (the library
   * owner's) Navidrome ratings.
   */
  file_sync: boolean
}

export type DiaryAdd = {
  /**
   * Navidrome's album id.
   */
  album_id: string
  note: string | null
}

export type DiaryAlbum = {
  /**
   * Navidrome's album id.
   */
  id: string
  album: string
  artist: string | null
  year: number | null
  cover: string | null
  rating: number | null
  /**
   * With no rating: the average of the song ratings, rounded. Offered, never applied.
   */
  suggested: number | null
  songs: Array<DiarySong>
  /**
   * The newest diary entry for it, if it's logged.
   */
  entry: DiaryEntry | null
}

export type DiaryEntry = {
  id: string
  /**
   * Navidrome's album id.
   */
  album_id: string
  album: string
  artist: string | null
  year: number | null
  /**
   * The album's cover, served by delune.
   */
  cover: string | null
  /**
   * Unix seconds.
   */
  logged_at: number
  source: DiarySource
  /**
   * The person's own album rating in Navidrome, 1 to 5, as last seen.
   */
  rating: number | null
  /**
   * With no rating: the average of their song ratings, rounded, to offer. Never
   * applied by itself.
   */
  suggested: number | null
  note: string | null
}

export type DiaryNote = { note: string | null }

export type DiarySong = {
  /**
   * Navidrome's song id.
   */
  id: string
  title: string
  track: number | null
  disc: number | null
  duration_secs: number | null
  rating: number | null
}

export type DiarySource = "imported" | "played" | "added"

export type DownloadJob = {
  id: string
  username: string
  folder: string
  title: string
  parent: string | null
  /**
   * Unix time in seconds.
   */
  created_at: number
  status: JobStatus
  files: Array<JobFile>
  bytes: number
  total_bytes: number
  review: ReviewState
  /**
   * Who started it. Jobs saved before accounts existed have none.
   */
  requested_by: string | null
  /**
   * Once imported: the folder it went to (relative to the library) and when.
   */
  imported_to: string | null
  imported_at: number | null
  /**
   * Jobs with a higher priority start first when only a few may download at once.
   */
  priority: number
  /**
   * While held back by the limit on downloads at once: its place in line, from 1.
   */
  waiting_for_slot: number | null
  /**
   * Why the job failed, when the files can't say (a fetch command that got nothing).
   */
  error: string | null
  /**
   * The album hunt that started it, if one did.
   */
  hunt_id: string | null
  /**
   * Someone looked at its album faults and wants it anyway.
   */
  faults_accepted: boolean
  /**
   * Someone said these songs are the rest of the album in this library folder.
   */
  join_to: string | null
  /**
   * Someone said these songs go after the album in this library folder, numbered on
   * from its last track.
   */
  put_after: string | null
  /**
   * Someone asked for another copy and delune is searching for one in the
   * background. If none turns up, this clears and `error` says why.
   */
  finding_another: boolean
  /**
   * The line the outside downloader said why in, when its fetch got nothing: the
   * latest that reads like an error, never a timing or progress line, with anything
   * secret hidden. `error` says what that means in plain words.
   */
  last_line: string | null
  /**
   * The library album its tracks join, when it was started to fill one in.
   */
  target_album: TargetAlbum | null
  /**
   * Someone asked to import it while a library fix held the library: it goes in as
   * soon as the fix is done. Still `ready` until then.
   */
  import_queued: boolean
  /**
   * Why the last import that waited for a library fix didn't go in, until someone
   * taps Import again.
   */
  import_error: string | null
}

export type DownloadJobRequest = {
  username: string
  folder: string
  title: string
  parent: string | null
  files: Array<RequestedFile>
  /**
   * The library album these files fill in (see [`TargetAlbum`]).
   */
  target_album: TargetAlbum | null
}

export type EntityKind = "track" | "album" | "artist" | "playlist"

export type Explore = {
  status: ExploreStatus
  /**
   * Unix seconds; 0 before the first build.
   */
  generated_at: number
  hero: Pick | null
  rows: Array<ExploreRow>
  seeds: Array<Seed>
  /**
   * Built from the library (starred, best rated, then newest albums) because
   * this person's plays can't be seen or are too few.
   */
  from_library: boolean
  /**
   * Why it's built from the library.
   */
  reason: ExploreReason | null
  /**
   * The step that failed and what Navidrome said, like `ping-failed: (44) ...`.
   * Never holds a key, password or address. For admins diagnosing.
   */
  reason_detail: string | null
  /**
   * Unix seconds of the last try at making this person a key.
   */
  reason_at: number | null
  /**
   * New albums and EPs out lately from artists this person follows or plays, newest
   * first. Their ids (`release:302127`) work with the pick routes like any other.
   */
  new_releases: Array<Pick>
  /**
   * Upcoming concerts near `concert_city` by artists this person plays, soonest first.
   */
  concerts: Array<Concert>
  /**
   * The city this person set for concerts, when they did.
   */
  concert_city: string | null
  /**
   * More shelves, strongest first: similar artists, sound-alikes, genres, decades,
   * rediscoveries, friends and the server. Each opens a page that keeps going
   * (`GET /api/v1/explore/shelf/{id}`).
   */
  shelves: Array<Shelf>
}

export type ExploreReason =
  | "no-navidrome"
  | "navidrome-too-old"
  | "key-create-failed"
  | "key-check-failed"
  | "key-rejected-on-read"
  | "no-key"
  | "plays-unreadable"
  | "no-plays-yet"
  | "own-account-no-plays"

export type ExploreRow = {
  kind: ExploreRowKind
  /**
   * The album a `because` row is about.
   */
  seed: Seed | null
  picks: Array<Pick>
}

export type ExploreRowKind = "because" | "more-from"

export type ExploreStatus = "ready" | "building" | "needs-plays" | "needs-sign-in" | "not-enough"

export type ExternalDownloader = {
  /**
   * What to call it, as in "Fetch with {name}".
   */
  name: string
  /**
   * Switched on, set up, and sign-in is on: a fetch can start now.
   */
  ready: boolean
}

export type ExternalMode = "command" | "webhook"

export type ExternalSource = {
  enabled: boolean
  mode: ExternalMode
  /**
   * The program to run, such as `yt-dlp`.
   */
  program: string
  /**
   * Its arguments. `{url}` and `{output}` are replaced; nothing else is.
   */
  arguments: Array<string>
  /**
   * Arguments for the Test button's dry run, such as `--version`. Empty: Test only
   * looks for the program.
   */
  check_arguments: Array<string>
  /**
   * Where webhook mode POSTs: https, or http to this machine or the local network.
   */
  webhook_url: string
  /**
   * Whether a webhook secret is saved.
   */
  secret_set: boolean
  /**
   * What to call it in the apps: `custom_name`, or else the program's file name
   * or the webhook's host. Never a path.
   */
  name: string
  /**
   * The name someone gave it, empty when none.
   */
  custom_name: string
  /**
   * Fetch an album with it, once, when a hunt finds no usable copy. Off by default.
   */
  fallback: boolean
  /**
   * Fallback fetches allowed a day, across everyone.
   */
  fallback_per_day: number
}

export type ExternalSourceUpdate = {
  enabled: boolean
  mode: ExternalMode
  program: string
  arguments: Array<string>
  check_arguments: Array<string>
  webhook_url: string
  secret: string | null
  /**
   * What to call it in the apps; empty or left out uses the program's or host's name.
   */
  name: string | null
  fallback: boolean
  /**
   * Left out keeps the saved limit.
   */
  fallback_per_day: number | null
}

export type ExternalTest = {
  ok: boolean
  /**
   * Such as `200 in 84 ms`, or `yt-dlp 2026.11.02`.
   */
  line: string
}

export type FavouriteUser = {
  username: string
  /**
   * When they were starred (Unix seconds).
   */
  since: number
  /**
   * When their share list was last saved, if it has been.
   */
  saved_at: number | null
  /**
   * Folders and files in that saved list.
   */
  folders: number
  files: number
}

export type FileStatus =
  "waiting" | "connecting" | "queued" | "starting" | "transferring" | "done" | "failed" | "cancelled"

export type FinishUpload = {
  title: string | null
  artist: string | null
  /**
   * Keep the album complete from now on.
   */
  follow: boolean
  /**
   * The library album these tracks fill in (see [`TargetAlbum`]).
   */
  target_album: TargetAlbum | null
  /**
   * Each file's size, by index, as the sender has it. When given, an upload missing any of
   * it isn't finished: the answer is a 409 with what has arrived ([`UploadIncomplete`]).
   */
  sizes?: Array<number> | null
}

export type FixAllRequest = {
  ids: Array<string>
  /**
   * Must be `true`: one confirmation covers the whole job.
   */
  confirm: boolean
}

export type Follow = {
  artist: string
  deezer_id: number
  picture: string | null
  added_by: string
  /**
   * Unix seconds. Releases from before this aren't fetched.
   */
  since: number
  last_checked: number | null
  /**
   * Releases already put on the wishlist.
   */
  seen: Array<number>
}

export type FollowAlbumRequest = { artist: string; album: string }

export type FreeOffer = {
  source: FreeSource
  /**
   * Its page there.
   */
  url: string
  /**
   * Unix seconds.
   */
  found_at: number
}

export type FreeSource = "internet-archive" | "bandcamp"

export type Health = {
  name: string
  version: string
  /**
   * The git commit the server was deployed from, when it knows.
   */
  commit: string | null
  status: HealthStatus
}

export type HealthCopy = {
  /**
   * Library-relative.
   */
  folder: string
  /**
   * Its worst track's quality.
   */
  quality: Quality | null
  quality_label: string | null
  tracks: number
  bytes: number
}

export type HealthFinding = {
  /**
   * Changes whenever the files involved do; a fix needs the current one.
   */
  id: string
  /**
   * Stays the same for the same folders; ignoring a finding uses this.
   */
  key: string
  kind: HealthKind
  /**
   * Library-relative folders; for a split album, the one kept comes first.
   */
  folders: Array<string>
  /**
   * For duplicate tracks: the copies of each track, library-relative.
   */
  duplicates: Array<Array<string>>
  /**
   * How many audio files a fix moves, retags or puts in the trash.
   */
  files: number
  /**
   * For a mixed album: the album every track will say it's on.
   */
  album: string | null
  album_artist: string | null
  /**
   * For a mixed album: how many tracks get their album tags corrected.
   */
  retag: number
  /**
   * For a mixed album: tracks of other albums, which move to those albums' folders.
   */
  strays: Array<string>
  /**
   * For a duplicate album: each copy, the one kept first. For mixed quality: each
   * quality its tracks are at, the most tracks first.
   */
  copies: Array<HealthCopy>
}

export type HealthFixRequest = { id: string }

export type HealthFixed = {
  moved: number
  trashed: number
  retagged: number
  /**
   * Restore this batch to undo the fix.
   */
  batch: string
}

export type HealthIgnoreRequest = { key: string }

export type HealthKind = "split-album" | "duplicate-tracks" | "mixed-album" | "duplicate-album" | "mixed-quality"

export type HealthStatus = "ok" | "degraded"

export type Hunt = {
  id: string
  artist: string
  album: string
  year: number | null
  cover: string | null
  /**
   * The release's tracklist every copy is checked against.
   */
  tracks: Array<HuntTrack>
  requested_by: string
  /**
   * Unix seconds.
   */
  created_at: number
  status: HuntStatus
  /**
   * The least a copy may be.
   */
  min_quality: MinQuality
  /**
   * Every source tried, oldest first.
   */
  attempts: Array<HuntAttempt>
  /**
   * The closest copies, when there's no complete one.
   */
  options: Array<HuntOption>
  /**
   * The download in progress or in Review.
   */
  download_id: string | null
  /**
   * The playlist it came from, if any.
   */
  playlist: string | null
  /**
   * Something worth knowing about how it's going.
   */
  message: string | null
  /**
   * Unix seconds.
   */
  last_searched: number | null
  /**
   * Copies turned up, but none lossless. `options` then holds the best lossy
   * ones, which are only ever got when someone picks one.
   */
  no_flac: boolean
  /**
   * The album on Deezer, once found, so its tracklist can be asked for again when
   * it couldn't be read.
   */
  deezer_id: number | null
  /**
   * `tracks` is only a guess from the copies on offer; Deezer's tracklist replaces
   * it once found.
   */
  tracks_guessed: boolean
  /**
   * A free, legal lossless copy found outside Soulseek. Nothing is fetched until
   * someone asks (`POST /api/v1/hunts/{id}/free`).
   */
  free_offer: FreeOffer | null
  /**
   * Sources someone said "not now" to; they aren't offered for this album again.
   */
  free_declined: Array<FreeSource>
  /**
   * Just asked for: its tracklist and whether the library has it are being looked
   * up in the background, before the search starts. `status` is `searching`
   * meanwhile. An album the library already has ends `done`, with a `message`.
   */
  looking_up: boolean
  /**
   * The outside downloader was tried (or refused) for this hunt: it's only ever
   * tried once.
   */
  fallback_tried: boolean
  /**
   * The integrations were handed this hunt by themselves (or by hand): each service
   * only once.
   */
  integrations_tried: boolean
  /**
   * Services that haven't really had this hunt yet: over today's limit when it was
   * handed over, skipped or refused by their turn, or cut off by a restart. The hunt
   * keeps waiting and goes to them once they're usable again.
   */
  integrations_waiting: Array<Provider>
  /**
   * The copies that were on offer when the outside downloader took over. They go
   * back to `options` (and the hunt back to `needs-pick`) if its fetch fails.
   */
  kept_options: Array<HuntOption>
  /**
   * The library album the copy joins, when the hunt was started from one.
   */
  target_album: TargetAlbum | null
  /**
   * `tracks` is only what `target_album` lacks, and nothing else is downloaded.
   */
  only_missing: boolean
}

export type HuntAttempt = {
  username: string
  folder: string
  quality_label: string | null
  job_id: string
  outcome: AttemptOutcome
  /**
   * What went wrong, in plain words.
   */
  reason: string | null
  /**
   * Someone chose this copy themselves.
   */
  picked: boolean
  /**
   * Unix seconds.
   */
  started_at: number
  /**
   * Fetched from a free source instead of Soulseek.
   */
  free: FreeSource | null
  /**
   * Fetched with the outside downloader, as a fallback: its name.
   */
  external: string | null
}

export type HuntBatch = { started: number; already: number; in_library: number }

export type HuntOption = {
  candidate: Candidate
  /**
   * Tracks of the album it has.
   */
  matched: number
  expected: number
  problems: Array<string>
}

export type HuntPick = {
  /**
   * The option's [`Candidate::id`].
   */
  candidate_id: string
}

export type HuntRequest = {
  artist: string
  album: string
  year: number | null
  cover: string | null
  /**
   * The album on Deezer, when the client knows it; its tracklist is used.
   */
  deezer_id: number | null
  /**
   * The tracklist, when the client already has it. Otherwise it's looked up.
   */
  tracks: Array<HuntTrack>
  /**
   * Never below lossless for a hunt.
   */
  min_quality: MinQuality
  playlist: string | null
  /**
   * Get it even though the library already has every track.
   */
  again: boolean
  /**
   * Where to get it: Soulseek, or straight from the outside downloader (which
   * needs the settings permission and a downloader that's ready).
   */
  via: HuntVia
  /**
   * The library album to fill in, when started from one (see [`TargetAlbum`]).
   */
  target_album: TargetAlbum | null
}

export type HuntStatus =
  "searching" | "downloading" | "checking" | "review" | "needs-pick" | "watching" | "done" | "cancelled"

export type HuntTrack = { disc: number; position: number; title: string; duration_secs: number | null }

export type HuntVia = "soulseek" | "external"

export type ImportResult = {
  imported: number
  folder: string
  scan_started: boolean
  /**
   * Answered `202`: nothing is in yet. A library fix holds the library, and the
   * download goes in once it's done (the job's `import_queued`).
   */
  queued: boolean
}

export type Integration = {
  provider: Provider
  /**
   * Such as "Deezer".
   */
  name: string
  /**
   * Switched on when an admin connects it, or turns it back on. Off by default, and
   * off again once disconnected.
   */
  enabled: boolean
  state: IntegrationState
  /**
   * A login is saved (and still opens).
   */
  credential_set: boolean
  /**
   * Who the last check found.
   */
  account: IntegrationAccount | null
  /**
   * Unix seconds of the last check.
   */
  checked_at: number | null
  /**
   * What went wrong last, in a line: a failed check, a refused login.
   */
  last_error: string | null
  credential_kind: CredentialKind
  /**
   * The downloader program.
   */
  program: string
  args: IntegrationArgs
  /**
   * Fetches allowed a day for this service, across everyone.
   */
  per_day: number
  /**
   * Fetches started today.
   */
  used_today: number
  /**
   * Its place among the integrations, from 1. Soulseek always comes before them all.
   */
  position: number
  /**
   * Enabled and connected: hunts use it, in `position` order.
   */
  in_use: boolean
}

export type IntegrationAccount = {
  /**
   * What the service calls the account.
   */
  account: string
  /**
   * Such as "Premium"; none when the downloader didn't say.
   */
  plan: string | null
  /**
   * Whether the plan streams lossless; none when the downloader didn't say.
   */
  lossless: boolean | null
}

export type IntegrationArgs = {
  check: Array<string>
  fetch: Array<string>
  /**
   * Empty for services without a "Sign in with" flow.
   */
  login: Array<string>
}

export type IntegrationDownloader = {
  provider: Provider
  /**
   * As in "Fetch with {name}".
   */
  name: string
}

export type IntegrationLogin = {
  state: LoginState
  /**
   * The page to open, from the service.
   */
  open: string | null
  /**
   * The code to enter there.
   */
  code: string | null
  error: string | null
}

export type IntegrationOrder = { order: Array<Provider> }

export type IntegrationState = "not-connected" | "connected" | "needs-reconnect"

export type IntegrationUpdate = {
  enabled: boolean | null
  program: string | null
  args: IntegrationArgs | null
  per_day: number | null
  credential: string | null
}

export type Invite = {
  username: string
  /**
   * The name Navidrome shows.
   */
  name: string | null
  /**
   * At least 8 characters.
   */
  password: string
  email: string | null
}

export type JobFile = {
  path: string
  name: string
  size: number
  status: FileStatus
  bytes: number
  place_in_queue: number | null
  error: string | null
}

export type JobStatus = "queued" | "downloading" | "ready" | "failed" | "cancelled" | "imported"

export type LibraryCheck = {
  /**
   * How many its page lists. Until the first check is done, how many it has found so far.
   */
  found: number
  checking: boolean
  /**
   * How far the running check has got.
   */
  progress: CheckProgress | null
  /**
   * When a check last finished, in seconds since 1970. None before that, so `found` 0 isn't "nothing to fix".
   */
  checked_at: number | null
  /**
   * Why the last check failed, when it did; `found` is from the one before.
   */
  error: string | null
}

export type LibraryChecks = {
  albums: number | null
  duplicates: LibraryCheck | null
  split_albums: LibraryCheck | null
  mixed_quality: LibraryCheck | null
  tags: LibraryCheck | null
  /**
   * What `POST /library/fix-all` would fix now, by finding: one per album, and nothing that's only flagged, can't be
   * fixed, isn't this person's to fix or is being fixed already.
   */
  fixable: Array<string>
  /**
   * Albums nobody has played.
   */
  unplayed: number | null
  /**
   * Albums a better copy could replace.
   */
  upgrades: number | null
  library_bytes: number | null
  /**
   * The last few fixes, newest first.
   */
  changes: Array<RecentChange>
  /**
   * Findings left out because someone chose to ignore them.
   */
  ignored: number
}

export type LibraryHealth = {
  albums: number
  tracks: number
  findings: Array<HealthFinding>
  trash: Array<TrashBatch>
  /**
   * Batches in the trash are emptied after this many days.
   */
  trash_days: number
  /**
   * Findings left out because someone chose to ignore them.
   */
  ignored: number
  /**
   * A newer check is running; clients hear `library` changed when it's done.
   */
  checking: boolean
  /**
   * When these findings were checked, in seconds since 1970; none before the first.
   */
  checked_at: number | null
  /**
   * Why the last check failed, when it did; what's shown is from the one before.
   */
  error: string | null
  /**
   * How far the running check has got.
   */
  progress: CheckProgress | null
  /**
   * While the first check runs: what it has found so far, albums held twice first.
   */
  partial: Array<HealthFinding>
}

export type LibraryJob = {
  id: string
  kind: LibraryJobKind
  state: LibraryJobState
  /**
   * What it does, in a few words: "Kept the best copy of Kid A by Radiohead".
   */
  label: string
  /**
   * The findings, album or batch it acts on, so their rows can show it's fixing.
   */
  items: Array<string>
  /**
   * How many of `items` it has done, while it runs.
   */
  progress: CheckProgress | null
  /**
   * Items fixed.
   */
  fixed: number
  /**
   * Items left alone because they changed since the check (they come up again).
   */
  skipped: number
  /**
   * Restore this trash batch to undo the whole job.
   */
  batch: string | null
  /**
   * After a restore: files that couldn't go back because their place is taken.
   */
  left: Array<string>
  /**
   * Why it failed.
   */
  error: string | null
  /**
   * The error's code: `changed`, `blocked`, `fix-failed`, `no-cover`, `not-found`.
   */
  code: string | null
  /**
   * Seconds since 1970.
   */
  started_at: number
  finished_at: number | null
}

export type LibraryJobKind =
  | "health-fix"
  | "health-fix-all"
  | "split-fix"
  | "split-fix-all"
  | "tidy"
  | "fix-all"
  | "tag-fix"
  | "unplayed-remove"
  | "unplayed-undo"
  | "trash-restore"

export type LibraryJobState = "running" | "done" | "failed"

export type LibraryJobs = { jobs: Array<LibraryJob> }

export type LibraryMatch = {
  state: LibraryState
  album: string | null
  artist: string | null
  year: number | null
  /**
   * Tracks the library has, in disc and track order.
   */
  tracks: Array<LibraryTrack>
  /**
   * Quality of the library copy (the lowest across its tracks).
   */
  quality_label: string | null
  /**
   * The same, to compare with a copy about to be downloaded.
   */
  quality: Quality | null
  /**
   * The album's page in Navidrome's web app, to play it there, when its address is known.
   */
  navidrome_link: string | null
}

export type LibraryOptions = {
  /**
   * Split albums delune's imports made join, and blank tags fill in, without asking.
   * Off (the default, also when nothing was ever saved): they're only flagged.
   */
  auto_fix: boolean
}

export type LibrarySplits = {
  /**
   * Albums as Navidrome counts them.
   */
  albums: number
  tracks: number
  findings: Array<SplitFinding>
  /**
   * A newer check is running; clients hear `library` changed when it's done.
   */
  checking: boolean
  /**
   * When these findings were checked, in seconds since 1970; none before the first.
   */
  checked_at: number | null
  /**
   * Why the last check failed, when it did; what's shown is from the one before.
   */
  error: string | null
  /**
   * How far the running check has got.
   */
  progress: CheckProgress | null
}

export type LibraryState = "unknown" | "not-in-library" | "in-library"

export type LibraryStats = {
  /**
   * Unix seconds.
   */
  computed_at: number
  albums: number
  songs: number
  artists: number
  bytes: number
  seconds: number
  /**
   * Songs by quality, best first.
   */
  qualities: Array<StatShare>
  /**
   * Artists with the most albums.
   */
  top_artists: Array<StatShare>
  /**
   * Albums by decade of release, oldest first; `label` is like "1990s".
   */
  decades: Array<StatShare>
  genres: Array<StatShare>
  /**
   * Albums delune imported, by month ("2026-09"), oldest first.
   */
  imports: Array<StatShare>
  /**
   * Who imported the most, through delune.
   */
  importers: Array<StatShare>
  /**
   * The Soulseek users delune has downloaded most from; `count` is files.
   */
  top_peers: Array<StatShare>
  /**
   * Albums with at least one hi-res song.
   */
  hires_albums: number
  /**
   * What Navidrome says its version is, when it says.
   */
  navidrome_version: string | null
}

export type LibraryStorage = {
  /**
   * The whole library, for people who manage others.
   */
  library_bytes: number | null
  /**
   * The disk the library is on.
   */
  disk_bytes: number | null
  disk_free_bytes: number | null
  /**
   * Biggest first.
   */
  people: Array<PersonStorage>
  /**
   * The biggest albums, for people who manage others.
   */
  biggest: Array<AlbumSize>
  /**
   * Unix seconds when it was measured.
   */
  measured_at: number
}

export type LibraryTags = {
  albums: number
  findings: Array<TagFinding>
  /**
   * Albums with something missing that MusicBrainz and Deezer had nothing for.
   */
  unmatched: number
  /**
   * A newer check is running; clients hear `library` changed when it's done.
   */
  checking: boolean
  /**
   * When these findings were checked, in seconds since 1970; none before the first.
   */
  checked_at: number | null
  /**
   * Why the last check failed, when it did; what's shown is from the one before.
   */
  error: string | null
  /**
   * How far the running check has got.
   */
  progress: CheckProgress | null
}

export type LibraryTrack = { title: string; track: number | null; disc: number | null; duration_secs: number | null }

export type LinkBandcamp = {
  /**
   * The `identity` cookie, a whole `Cookie:` header, or a cookies.txt file.
   */
  cookie: string
}

export type LinkListenBrainz = { token: string }

export type ListenBrainzAccount = { username: string | null }

export type ListenPort = { port: number }

export type LoginRequest = {
  username: string
  password: string
  /**
   * Return a bearer token in the response instead of relying on the cookie.
   */
  token: boolean
}

export type LoginState = "idle" | "waiting" | "done" | "failed"

export type MatchedBy = "barcode" | "isrc" | "name"

export type Me = {
  username: string
  admin: boolean
  /**
   * Effective permissions (all of them for admins).
   */
  permissions: Permissions
  role: Role
  /**
   * Limits on what they download; none for admins.
   */
  quota: Quota
  /**
   * New albums started in the last 24 hours.
   */
  albums_today: number
  /**
   * Albums downloading or being looked for now.
   */
  active: number
  /**
   * Whether this person can import their own downloads right now.
   */
  can_import: boolean
  mode: AuthMode
  appearance: Appearance
  preferences: Preferences
  /**
   * Changes whenever their profile picture does; none without one.
   */
  avatar: number | null
  /**
   * Only returned to clients that asked for one, such as the TUI.
   */
  token?: string | null
  /**
   * The outside downloader, for people who may fetch with it
   * (`POST /api/v1/hunts/{id}/external`); none for everyone else or when none is set up.
   */
  external: ExternalDownloader | null
  /**
   * Integrations switched on and connected, in the order hunts try them, for people
   * who may fetch with them (`POST /api/v1/hunts/{id}/integrations/{provider}`).
   */
  integrations: Array<IntegrationDownloader>
}

export type MemberDefaults = {
  /**
   * Worked out from `permissions` on the way out; ignored on the way in.
   */
  role: Role
  permissions: Permissions
  quota: Quota
}

export type MemberDefaultsUpdate = { role: Role | null; permissions: Permissions | null; quota: Quota }

export type MinQuality = "any" | "lossless" | "hi-res"

export type MissingState =
  | "not-started"
  | "free-flac"
  | "bandcamp"
  | "looking"
  | "downloading"
  | "review"
  | "no-flac"
  | "no-full-copy"
  | "not-found"

export type MusicBrainzMatch = {
  /**
   * The exact release, when matched by barcode or ISRC.
   */
  release_id: string | null
  release_group_id: string
  title: string
  artist: string | null
  /**
   * When the release first came out, whichever edition the link is.
   */
  original_year: number | null
  matched_by: MatchedBy
}

export type MusicRequest = {
  id: string
  requested_by: string
  /**
   * Unix seconds.
   */
  requested_at: number
  title: string
  artist: string | null
  /**
   * What to search Soulseek for.
   */
  query: string
  /**
   * The link it was found from, if any.
   */
  link: string | null
  /**
   * A particular copy the requester chose; otherwise the wishlist finds one.
   */
  download: DownloadJobRequest | null
  /**
   * That copy's quality, for display.
   */
  quality_label: string | null
  note: string | null
  status: RequestStatus
  decided_by: string | null
  decided_at: number | null
  /**
   * Why it was declined.
   */
  reason: string | null
  download_id: string | null
  wishlist_id: string | null
  /**
   * Same-origin address of the album's cover. Always set in responses: the
   * requester's Deezer cover when they had one, else one the server looks up.
   */
  cover: string | null
}

export type NavidromeAdminUpdate = { admin: boolean }

export type NavidromePlaylist = {
  /**
   * Navidrome's id for it.
   */
  id: string
  name: string
  /**
   * Songs on it, in the original's order.
   */
  added: number
  /**
   * The original's songs the library doesn't have (yet).
   */
  missing: number
}

export type NavidromePlaylistRequest = {
  /**
   * A Spotify, Deezer or Apple Music playlist link.
   */
  url: string
}

export type NewPassword = { username: string; password: string }

export type NewReport = {
  /**
   * When it happened, in Unix seconds.
   */
  at: number
  trigger: ReportTrigger
  app: ReportApp
  /**
   * The screen that was open, like `downloads/history`.
   */
  screen: string | null
  /**
   * What the person wrote, as they wrote it.
   */
  note: string | null
  /**
   * The last things that happened in the app, oldest first.
   */
  events: Array<ReportEvent>
  /**
   * The last crash or hang the phone told the app about since the report before.
   */
  crash: ReportCrash | null
}

export type NewRequest = {
  title: string
  artist: string | null
  query: string
  link: string | null
  download: DownloadJobRequest | null
  quality_label: string | null
  note: string | null
  /**
   * The album's cover, when the client already has it (a Deezer result).
   */
  cover: string | null
}

export type Notification = {
  id: string
  kind: NotificationKind
  /**
   * Unix seconds.
   */
  at: number
  title: string
  detail: string | null
  /**
   * Where in the web UI to go, such as `/review`.
   */
  link: string | null
  read: boolean
  /**
   * The album it's about, so a client can show its cover.
   */
  artist: string | null
  album: string | null
  /**
   * The album's cover address, when it was known.
   */
  cover: string | null
  /**
   * Who did it (asked for, approved, added), so a client can show their picture.
   */
  actor: string | null
  /**
   * The version of `actor`'s picture (as in `Me.avatar`); none when they have none.
   * Filled in when the inbox is read, never stored.
   */
  actor_avatar: number | null
  /**
   * The album hunt it's about, so a client can act on it from the inbox.
   */
  hunt: string | null
  /**
   * The Explore pick it's about (`release:302127`), so clients can offer Get best copy
   * through `POST /api/v1/explore/picks/{id}/get`.
   */
  pick: string | null
}

export type NotificationKind =
  | "request-new"
  | "request-approved"
  | "request-declined"
  | "review-ready"
  | "download-failed"
  | "imported"
  | "new-release"
  | "pick-a-copy"
  | "server-problem"
  | "playlist-done"
  | "free-flac"
  | "concert"
  | "diary-added"
  | "upgrade-found"

export type Notifications = { unread: number; items: Array<Notification> }

export type PasswordReset = {
  /**
   * At least 8 characters.
   */
  password: string | null
}

export type PeerHistory = {
  files_done: number
  files_failed: number
  bytes: number
  /**
   * Bytes per second, over everything downloaded from them.
   */
  average_speed: number
  /**
   * Unix seconds.
   */
  last_seen: number
}

export type People = {
  /**
   * Imports wait for an admin unless the person may skip approval.
   */
  require_approval: boolean
  people: Array<Person>
  /**
   * What someone new gets.
   */
  defaults: MemberDefaults
}

export type Permissions = {
  /**
   * Search Soulseek and open releases.
   */
  search: boolean
  /**
   * Start downloads. Everything downloaded still waits for review.
   */
  download: boolean
  /**
   * Import their own downloads even when imports need an admin's approval.
   */
  skip_approval: boolean
  /**
   * Ask for albums; someone who may approve them decides. Matters for people who
   * can't download themselves.
   */
  request: boolean
  /**
   * Approve or decline requests, import or reject other people's downloads, and see
   * everyone's downloads, hunts and requests.
   */
  approve: boolean
  /**
   * Delete or trash albums and tracks in the library, and cancel other people's
   * downloads, hunts and wishlist items.
   */
  delete: boolean
  /**
   * Change other members' permissions and quotas and sign them out.
   */
  people: boolean
  /**
   * Change server settings: sharing, transfers, automation, naming, import options,
   * connections, the external downloader and diagnostics.
   */
  settings: boolean
  /**
   * Use delune's Soulseek account directly: chat and the uploads view.
   */
  soulseek: boolean
  /**
   * Old clients' view: `settings || people`. Ignored when sent with the new fields.
   */
  manage: boolean
}

export type Person = {
  username: string
  /**
   * Their name in Navidrome, when it has one.
   */
  name: string | null
  admin: boolean
  permissions: Permissions
  role: Role
  quota: Quota
  /**
   * New albums started in the last 24 hours.
   */
  albums_today: number
  /**
   * Albums downloading or being looked for now.
   */
  active: number
  /**
   * Unix seconds; 0 for someone in Navidrome who hasn't signed in to delune yet.
   */
  last_login: number
  avatar: number | null
  /**
   * Devices they're signed in on.
   */
  sessions: number
}

export type PersonStorage = { username: string; bytes: number; albums: number }

export type Pick = {
  /**
   * Stable id, like `deezer:302127`.
   */
  id: string
  artist: string
  album: string
  year: number | null
  /**
   * The album's cover, served by delune.
   */
  cover: string | null
  deezer_album: number | null
  /**
   * Titles of the person's albums that led here, most telling first.
   */
  because: Array<string>
  tracks: number | null
  duration_secs: number | null
  state: PickState | null
}

export type PickDetail = { pick: Pick; songs: Array<PickSong> }

export type PickGot = { hunt: Hunt | null; request: MusicRequest | null }

export type PickSong = { title: string; duration_secs: number | null }

export type PickState = "getting" | "requested"

export type PlaylistAlbum = {
  artist: string
  album: string
  year: number | null
  cover: string | null
  deezer_id: number | null
  track_count: number | null
  /**
   * The playlist's songs on it.
   */
  songs: Array<string>
  /**
   * The library has every track already.
   */
  in_library: boolean
  /**
   * How many of its tracks the library has, when it has some.
   */
  owned_tracks: number
}

export type PlaylistAlbums = {
  provider: Provider
  title: string
  /**
   * Each album once, in the order its first song appears.
   */
  albums: Array<PlaylistAlbum>
  /**
   * Songs whose album couldn't be found.
   */
  unmatched: Array<ResolvedTrack>
  /**
   * Songs in the playlist.
   */
  songs: number
}

export type PortMapping = {
  state: PortMappingState
  /**
   * The router's public address, once mapped.
   */
  external_ip: string | null
  /**
   * Why it failed.
   */
  message: string | null
}

export type PortMappingState = "off" | "mapped" | "failed"

export type Preferences = {
  /**
   * Make a pasted playlist into a Navidrome playlist without asking.
   */
  auto_playlists: boolean
  /**
   * The quality they'd rather have.
   */
  quality: MinQuality
  /**
   * Where to look, in order. Each source the server knows appears once.
   */
  sources: Array<SourceChoice>
  /**
   * Let others on this server see what they play: on Explore's Friends shelf, and
   * counted in what's most played here. Off until they turn it on.
   */
  share_listening: boolean
}

export type PreferencesUpdate = {
  auto_playlists: boolean | null
  quality: MinQuality | null
  sources: Array<SourceChoice> | null
  share_listening: boolean | null
}

export type PreferredQuality = "highest" | "cd"

export type Presence = "online" | "away" | "offline"

export type ProblemReport = {
  id: string
  /**
   * Who sent it.
   */
  from: string
  /**
   * When the server got it, in Unix seconds. Later than `at` when the phone was offline.
   */
  received_at: number
  server_version: string
  /**
   * The git commit the server was deployed from, when it knows.
   */
  server_commit: string | null
  report: NewReport
  /**
   * What the server logged in the minutes around `report.at`, oldest first.
   */
  server_log: Array<ServerLogLine>
}

export type Provider =
  | "soulseek"
  | "qobuz"
  | "tidal"
  | "deezer"
  | "youtube-music"
  | "sound-cloud"
  | "bandcamp"
  | "spotify"
  | "apple-music"
  | "music-brainz"

export type PushDevice = {
  endpoint: string
  p256dh: string
  auth: string
  /**
   * What to call this device, like "Firefox on Linux".
   */
  label: string
}

export type PutAfter = { folder: string; first: number; last: number }

export type Quality = {
  codec: Codec
  /**
   * Bits per sample (lossless only), e.g. 16 or 24.
   */
  bit_depth: number | null
  /**
   * Sample rate in Hz, e.g. 44100 or 96000.
   */
  sample_rate: number | null
  /**
   * Average bitrate in kbps.
   */
  bitrate_kbps: number | null
  /**
   * Variable bitrate (lossy only).
   */
  vbr: boolean
}

export type QualityTier = "unknown" | "lossy" | "lossless" | "hi-res"

export type Quota = {
  /**
   * New albums started in any 24 hours.
   */
  albums_per_day: number | null
  /**
   * Albums downloading or being looked for at once.
   */
  at_once: number | null
}

export type QuotaUpdate = { quota: Quota }

export type RadarRelease = {
  /**
   * Deezer's album id.
   */
  id: number
  artist: string
  title: string
  /**
   * `album`, `ep` or `single`.
   */
  kind: string
  /**
   * `YYYY-MM-DD`.
   */
  release_date: string
  /**
   * Not out yet.
   */
  upcoming: boolean
  cover: string | null
  in_library: boolean
  /**
   * On the wishlist.
   */
  wished: boolean
  /**
   * A copy is downloading or waiting for review.
   */
  downloading: boolean
}

export type RatingUpdate = { rating: number }

export type RecentAlbum = {
  id: string
  title: string
  artist: string | null
  year: number | null
  /**
   * Same-origin address of its cover, when it has one.
   */
  cover: string | null
  /**
   * Unix seconds.
   */
  added_at: number | null
}

export type RecentChange = {
  /**
   * `POST /library/trash/{id}/restore` undoes it.
   */
  id: string
  /**
   * Seconds since 1970.
   */
  created_at: number
  label: string | null
  /**
   * Whether the person asking may undo it: what it needs is what its fix needed.
   */
  may_undo: boolean
}

export type ReportApp = {
  version: string
  /**
   * The build number, the same one `TestFlight` feedback names.
   */
  build: string
  /**
   * Like `iOS 26.1`.
   */
  system: string
  /**
   * Like `iPhone17,1`.
   */
  device: string
}

export type ReportCrash = {
  kind: ReportCrashKind
  /**
   * When the phone reported it, in Unix seconds.
   */
  at: number
  /**
   * The build it happened in.
   */
  build: string
  /**
   * Exception and signal numbers, or how long it hung.
   */
  reason: string
  /**
   * The app binary's UUID, for turning `frames` into function names.
   */
  image: string | null
  /**
   * The thread it happened on, as the phone lists it: `binary+offset`.
   */
  frames: Array<string>
}

export type ReportCrashKind = "crash" | "hang"

export type ReportEvent = {
  /**
   * Unix milliseconds.
   */
  at_ms: number
  kind: ReportEventKind
  /**
   * The screen, the path pattern (`/downloads/{id}/review`), the place in the code, or the phase.
   */
  name: string
  method: string | null
  status: number | null
  /**
   * How long a request took, or has been waiting.
   */
  ms: number | null
  /**
   * An error's code, like `offline`.
   */
  code: string | null
  /**
   * How many times in a row, when more than once.
   */
  count: number | null
}

export type ReportEventKind = "screen" | "request" | "error" | "phase"

export type ReportReceived = { id: string }

export type ReportSummary = {
  id: string
  from: string
  /**
   * When it happened, in Unix seconds.
   */
  at: number
  trigger: ReportTrigger
  version: string
  build: string
  screen: string | null
  note: string | null
  /**
   * Errors shown and requests that failed.
   */
  errors: number
  crash: ReportCrashKind | null
}

export type ReportTrigger = "screenshot" | "button"

export type RequestDecision = { approve: boolean; reason: string | null }

export type RequestStatus = "pending" | "declined" | "searching" | "downloading" | "review" | "available" | "failed"

export type RequestedFile = { path: string; size: number }

export type ResolvedLink = {
  provider: Provider
  kind: EntityKind
  /**
   * The album, track, artist or playlist name.
   */
  title: string
  artist: string | null
  /**
   * For a track: the album it's from, when the service says.
   */
  album: string | null
  year: number | null
  /**
   * The tracklist, for albums and playlists whose service lists one.
   */
  tracks: Array<ResolvedTrack>
  /**
   * What delune searches Soulseek for.
   */
  query: string
  /**
   * The album's barcode, when the service gives it.
   */
  upc: string | null
  /**
   * The track's ISRC, when the service gives it.
   */
  isrc: string | null
  /**
   * The same release on MusicBrainz, when it could be matched.
   */
  musicbrainz: MusicBrainzMatch | null
}

export type ResolvedTrack = {
  title: string
  artist: string | null
  /**
   * The album it's on, for playlists whose service says.
   */
  album: string | null
  duration_secs: number | null
}

export type ReviewReport = {
  album_artist: string
  album: string
  year: number | null
  tracks: Array<ReviewTrack>
  /**
   * Destination of the cover image, if one will be imported.
   */
  cover: string | null
  warnings: Array<string>
  /**
   * Destinations that already exist in the library.
   */
  conflicts: Array<string>
  /**
   * The library folder delune imports into, when configured.
   */
  library_dir: string | null
  /**
   * Why importing isn't possible right now, if it isn't.
   */
  blocked_reason: string | null
  /**
   * What's wrong with it as an album, against the release's tracklist: missing
   * tracks, tracks of the wrong length, mixed quality, files that won't play.
   * Importing waits until someone accepts them.
   */
  faults: Array<string>
  /**
   * The library folder holding part of an album by this name these may be the rest
   * of: joining them to it is someone's call (`POST /api/v1/downloads/{id}/join`).
   */
  maybe_rest_of: string | null
  /**
   * Joining the album in `folder` would put two songs at one track, and nothing shows
   * which come first: putting these after it numbers them `first` to `last`
   * (`POST /api/v1/downloads/{id}/put-after`).
   */
  put_after: PutAfter | null
}

export type ReviewState = "waiting" | "checking" | "ready" | "failed"

export type ReviewTrack = {
  file: string
  /**
   * Where it will go, relative to the library.
   */
  destination: string
  title: string
  artist: string
  track: number
  disc: number
  quality: Quality | null
  quality_label: string | null
  duration_secs: number | null
  /**
   * Highest frequency with real content, for lossless files.
   */
  cutoff_hz: number | null
  suspect_transcode: boolean
  /**
   * What's wrong with this file, if anything, in plain language.
   */
  problem: string | null
  /**
   * The quality of the library's copy this track replaces (which goes to the
   * library's trash).
   */
  replaces: string | null
  /**
   * The library already has this track at least as good; it won't be imported.
   */
  skipped: boolean
}

export type Role = "admin" | "manager" | "member" | "listener" | "custom"

export type RoleUpdate = { role: Role }

export type RoomPerson = {
  username: string
  presence: Presence
  files: number
  avg_speed: number
  country: string | null
}

export type RoomSummary = { name: string; members: number; joined: boolean; unread: number }

export type RoomView = { name: string; joined: boolean; members: Array<RoomPerson>; messages: Array<ChatMessage> }

export type SavePlaylistRequest = {
  /**
   * A Spotify, Deezer or Apple Music playlist link.
   */
  url: string
  albums: Array<PlaylistAlbum>
}

export type SavedAlbum = {
  artist: string
  album: string
  year: number | null
  cover: string | null
  deezer_id: number | null
  /**
   * The playlist's songs on it the library doesn't have.
   */
  missing: number
  /**
   * What's happening about them; none when nothing is missing.
   */
  state: MissingState | null
  /**
   * The album hunt getting it, if any.
   */
  hunt_id: string | null
  /**
   * Downloaded so far, 0 to 100, while downloading.
   */
  progress: number | null
  /**
   * The free copy's page, for Bandcamp and the Internet Archive.
   */
  free_url: string | null
}

export type SavedPlaylist = {
  id: string
  owner: string
  title: string
  provider: Provider | null
  /**
   * The link as last pasted.
   */
  url: string
  /**
   * Unix seconds.
   */
  created_at: number
  songs: Array<SavedSong>
  albums: Array<SavedAlbum>
  /**
   * Songs the library doesn't have.
   */
  missing: number
  /**
   * The Navidrome playlist made from it, if any.
   */
  navidrome_id: string | null
  /**
   * That playlist in Navidrome's web app, when its address is set.
   */
  navidrome_link: string | null
}

export type SavedPlaylistGet = {
  /**
   * Indexes into [`SavedPlaylist::albums`].
   */
  albums: Array<number>
}

export type SavedPlaylistSummary = {
  id: string
  title: string
  provider: Provider | null
  songs: number
  missing: number
  /**
   * Up to four album covers, for a mosaic.
   */
  covers: Array<string>
  /**
   * Unix seconds.
   */
  created_at: number
}

export type SavedSong = {
  title: string
  artist: string | null
  duration_secs: number | null
  /**
   * Its album in [`SavedPlaylist::albums`], when one was found.
   */
  album: number | null
  in_library: boolean
}

export type SearchEvent =
  | { type: "resolved"; link: ResolvedLink }
  | {
      type: "started"
      query: string
      timeout_secs: number
      /**
       * What was typed, when this search is for it with its typos fixed (`query`)
       * because as typed it found nothing or little. Search again with
       * `exact=true` for it as typed.
       */
      corrected_from: string | null
    }
  | { type: "candidates"; items: Array<Candidate> }
  | { type: "finished"; peers: number; candidates: number }
  | { type: "failed"; error: ApiError }

export type Seed = {
  /**
   * Stable id: the album's id in Navidrome.
   */
  key: string
  artist: string
  album: string
  plays: number
  /**
   * The album's cover, served by delune.
   */
  cover: string | null
  /**
   * The person asked for this album not to shape their picks.
   */
  left_out: boolean
}

export type SeedUpdate = { left_out: boolean }

export type ServerLogLine = {
  /**
   * Unix milliseconds.
   */
  at_ms: number
  level: string
  /**
   * Where in the server's code it was written, like `delune-server/src/hunts.rs:657`; empty for a request.
   */
  place: string
  text: string
}

export type ServerSettings = {
  /**
   * delune's address from anywhere, like `https://delune.example.ts.net`.
   */
  public_url: string | null
  /**
   * Set by `DELUNE_PUBLIC_URL`, which wins over the saved setting.
   */
  public_url_locked: boolean
  /**
   * What people type into a Navidrome app.
   */
  navidrome_url: string | null
  /**
   * Where to get the iPhone app.
   */
  ios_app_url: string | null
  /**
   * Days files wait in the library's trash.
   */
  trash_days: number
}

export type ServerSettingsUpdate = {
  public_url: string | null
  navidrome_url: string | null
  ios_app_url: string | null
  trash_days: number | null
}

export type ServiceState = "connected" | "not-set-up" | "failing"

export type ServiceStatus = {
  /**
   * `navidrome`, `soulseek`, `musicbrainz`, `deezer`, `lastfm`, `listenbrainz`,
   * `bandcamp`, `soundcloud`, `ntfy`, `discord`, `apns`, `ticketmaster` or `external`.
   */
  id: string
  name: string
  state: ServiceState
  /**
   * One short line: why it's failing, or what a test found. Never an address or a key.
   */
  reason: string | null
  /**
   * Unix seconds; `None` until it's been checked.
   */
  checked_at: number | null
}

export type SessionInfo = {
  /**
   * Opaque; not the token.
   */
  id: string
  /**
   * What signed in, such as "Firefox on Linux".
   */
  device: string
  /**
   * Unix seconds.
   */
  created_at: number
  last_seen: number
  /**
   * The session making this request.
   */
  current: boolean
}

export type ShareFolder = {
  /**
   * Virtual path, `\`-separated.
   */
  path: string
  files: number
  audio_files: number
  bytes: number
  /**
   * Quality of the folder's weakest audio file.
   */
  quality_label: string | null
  quality_rank: number
}

export type ShareTree = {
  username: string
  folders: Array<ShareFolder>
  /**
   * Folders only their buddies can download from.
   */
  private_folders: number
  /**
   * Set when this is delune's saved copy of a favourite's shares (Unix seconds it
   * was fetched); a fresh list is on its way.
   */
  saved_at: number | null
}

export type SharingSettings = {
  enabled: boolean
  /**
   * The top folder other people see, instead of where the library really is.
   */
  share_name: string
  /**
   * Uploads at once.
   */
  slots: number
  /**
   * Files one person may have waiting.
   */
  queue_per_user: number
  /**
   * Upload speed cap in KiB/s; none means no cap.
   */
  speed_limit_kib: number | null
  /**
   * Download speed cap in KiB/s, shared by every download; none means no cap.
   */
  download_limit_kib: number | null
  /**
   * Refuse uploads to people who share nothing themselves.
   */
  refuse_leechers: boolean
  /**
   * Albums downloading at once; the rest wait their turn. None means no limit.
   */
  downloads_at_once: number | null
  /**
   * Ask the router to forward the Soulseek port (UPnP).
   */
  upnp: boolean
  /**
   * Other clients delune may pass searches on to in the distributed network;
   * 0 keeps it a leaf.
   */
  distributed_children: number
  /**
   * People who can't download from us.
   */
  banned: Array<string>
  /**
   * Different speed limits for part of each day.
   */
  schedule: SpeedSchedule | null
  /**
   * What other Soulseek users read on our profile.
   */
  description: string | null
  /**
   * Show as away to other people instead of online.
   */
  away: boolean
  /**
   * Sign back in on our own when the connection drops.
   */
  auto_reconnect: boolean
}

export type SharingStatus = {
  settings: SharingSettings
  /**
   * The folder being shared, when a library is configured.
   */
  library_dir: string | null
  scanning: boolean
  files: number
  folders: number
  /**
   * Unix seconds.
   */
  last_scan: number | null
  error: string | null
  /**
   * Whether the speed schedule's limits are in force right now.
   */
  scheduled: boolean
  /**
   * The port other people reach us on now; none when not listening.
   */
  listen_port: number | null
  /**
   * Set by a flag or environment variable, so it can't be changed here.
   */
  port_locked: boolean
}

export type Shelf = {
  /**
   * Like `similar:1234` or `decade:1990`.
   */
  id: string
  kind: ShelfKind
  /**
   * Like "Similar to Burial" or "1990s".
   */
  title: string
  items: Array<ShelfItem>
}

export type ShelfItem = {
  /**
   * `deezer:302127` when the library doesn't have it (the pick routes take it), else
   * `library:{navidrome album id}`.
   */
  id: string
  artist: string
  album: string
  year: number | null
  /**
   * Served by delune.
   */
  cover: string | null
  deezer_album: number | null
  /**
   * Navidrome's id for it, when the library has it.
   */
  library_album: string | null
  /**
   * Where it plays in Navidrome, when the library has it and Navidrome's address is set.
   */
  navidrome_link: string | null
  /**
   * On Friends: the first name of who is playing it.
   */
  by: string | null
  state: PickState | null
}

export type ShelfKind =
  | "because"
  | "similar"
  | "sounds-like"
  | "genre"
  | "decade"
  | "rediscover"
  | "friends"
  | "popular"
  | "just-added"
  | "chart"

export type ShelfPage = { id: string; kind: ShelfKind; title: string; items: Array<ShelfItem>; next: string | null }

export type SongState = "have" | "missing" | "waiting" | "getting" | "here" | "added" | "in-review" | "not-found"

export type SongsOnTheWay = { done: number; of: number }

export type SoulseekProfile = {
  description: string
  has_picture: boolean
  queue_size: number
  slots_free: boolean
  total_uploads: number
}

export type SoulseekState = "not-configured" | "connecting" | "online" | "reconnecting" | "stopped"

export type SoulseekStats = {
  shared_files: number
  shared_folders: number
  uploads_running: number
  uploads_waiting: number
  downloads_running: number
  /**
   * Bytes, ever (since delune started keeping count).
   */
  downloaded_bytes: number
  uploaded_bytes: number
  uploads_completed: number
  /**
   * Clients delune passes distributed searches on to right now.
   */
  distributed_children: number
}

export type SoulseekStatus = {
  state: SoulseekState
  /**
   * The account delune logs in with, when configured.
   */
  username: string | null
  /**
   * Human-readable detail for anything other than `online`.
   */
  message: string | null
  /**
   * The address the Soulseek server sees delune at.
   */
  public_ip: string | null
  /**
   * The port other users connect to, when delune is listening.
   */
  listen_port: number | null
  /**
   * Someone on the internet has connected to that port, so it's open.
   */
  reachable: boolean
  port_mapping: PortMapping
}

export type SoulseekUser = {
  username: string
  /**
   * False when no account has that name.
   */
  exists: boolean
  presence: Presence
  /**
   * Upload speed in bytes per second, as the server measured it.
   */
  avg_speed: number
  files: number
  folders: number
  country: string | null
  /**
   * From the user themselves; absent when they couldn't be reached.
   */
  profile: SoulseekProfile | null
}

export type SoundcloudArtist = {
  id: number
  name: string
  permalink: string
  url: string
  avatar: string | null
  followers: number
  tracks: number
  verified: boolean
  /**
   * New tracks from them go onto the wishlist.
   */
  following: boolean
  recent: Array<SoundcloudTrack>
}

export type SoundcloudFollow = {
  id: number
  name: string
  permalink: string
  avatar: string | null
  added_by: string
  since: number
  last_checked: number | null
  /**
   * Tracks already seen, so only newer ones are wished for.
   */
  seen: Array<number>
}

export type SoundcloudTrack = {
  id: number
  title: string
  url: string
  published_at: number | null
  duration_secs: number | null
  artwork: string | null
}

export type SoundcloudTrackDetail = {
  title: string
  artist: string
  url: string
  artwork: string | null
  duration_secs: number | null
  album: string | null
  /**
   * Where the artist offers it for free: their own link, or the track page when
   * SoundCloud's download button is on. None when it isn't given away.
   */
  free_download: string | null
}

export type SourceChoice = { source: Provider; enabled: boolean }

export type SpeedSchedule = {
  /**
   * Minutes after midnight the window opens, in `time_zone`.
   */
  start_minute: number
  /**
   * Minutes after midnight it closes; before `start_minute` means it runs past midnight.
   */
  end_minute: number
  /**
   * Upload cap in KiB/s during the window; none means no cap.
   */
  upload_limit_kib: number | null
  /**
   * Download cap in KiB/s during the window; none means no cap.
   */
  download_limit_kib: number | null
  /**
   * IANA time zone the times are in, such as `Europe/London`.
   */
  time_zone: string
}

export type SplitBlocked = "other-album" | "copies" | "too-big" | "no-album-artist" | "crowded"

export type SplitFileChange = {
  /**
   * Library-relative.
   */
  file: string
  changes: Array<SplitTagChange>
}

export type SplitFinding = {
  /**
   * Changes whenever one of its tracks does; a fix needs the current one.
   */
  id: string
  artist: string
  album: string
  /**
   * Library-relative, the fullest first: its cover is `folders[0]`'s.
   */
  folders: Array<string>
  tracks: number
  /**
   * How many albums Navidrome shows it as.
   */
  pieces: number
  /**
   * The tags the tracks disagree on.
   */
  differs: Array<AlbumTag>
  blocked: SplitBlocked | null
  /**
   * The fix as a dry run: only the tracks and tags it changes.
   */
  changes: Array<SplitFileChange>
  /**
   * Why it shows as several albums: tags that disagree, or folders.
   */
  kind: SplitKind
  /**
   * In several folders: the one the fix moves every track into.
   */
  into: string | null
  /**
   * Songs held in two folders: the worse copies, which the fix puts in the trash.
   */
  extra: Array<string>
  /**
   * Maybe one album, maybe two of one name: fixed only when someone picks it.
   */
  asks: boolean
  /**
   * Spelt two ways with nothing to tell which is right: the fix keeps the name
   * picked from these. `changes` and `into` stay empty; `plans` holds each name's fix.
   */
  spellings: Array<string>
  /**
   * With `spellings`, what the fix does for each, in their order.
   */
  plans: Array<SplitPlan>
  /**
   * Blocked as `crowded`: the fix that puts each piece after the other, renumbered.
   */
  orders: Array<SplitOrder>
}

export type SplitFixRequest = {
  id: string
  /**
   * Must be `true`: the fix rewrites tags in the library's files.
   */
  confirm: boolean
  /**
   * One of the finding's `spellings`, when it has them: the name it keeps.
   */
  keep: string | null
  /**
   * One of the finding's `orders`, by its `after`: the piece put after the other.
   */
  after: string | null
}

export type SplitFixed = {
  retagged: number
  /**
   * Restore this batch to put the old tags back.
   */
  batch: string
  /**
   * Where the old tags were saved, library-relative.
   */
  backup: string
}

export type SplitKind = "tags" | "folders" | "mixed"

export type SplitOrder = {
  after: string
  first: string
  /**
   * The name it keeps, where the pieces' names differ: pressing it picks that name too.
   */
  keep: string | null
  /**
   * The folder every track ends up in.
   */
  into: string | null
  changes: Array<SplitFileChange>
}

export type SplitPlan = {
  spelling: string
  /**
   * The folder every track ends up in.
   */
  into: string | null
  changes: Array<SplitFileChange>
}

export type SplitTagChange = { tag: AlbumTag; from: Array<string>; to: Array<string> }

export type StatShare = {
  label: string
  count: number
  /**
   * Bytes, where that means something.
   */
  bytes: number
  /**
   * For qualities: `hires`, `lossless` or `lossy`.
   */
  tier: string | null
}

export type TagChange = {
  field: TagField
  /**
   * For a title: the track's file, library-relative. Album tags change on every track.
   */
  file: string | null
  from: string | null
  to: string
}

export type TagField = "year" | "album-artist" | "title"

export type TagFinding = {
  /**
   * Changes whenever the album's files do; a fix needs the current one.
   */
  id: string
  /**
   * Library-relative.
   */
  folder: string
  artist: string
  album: string
  cover_problem: CoverProblem | null
  /**
   * The cover a fix saves, as a same-origin image address.
   */
  cover: string | null
  changes: Array<TagChange>
}

export type TagFixRequest = { id: string }

export type TagFixed = {
  retagged: number
  cover: boolean
  /**
   * Restore this batch to undo the fix.
   */
  batch: string
}

export type TargetAlbum = { artist: string; album: string }

export type Theme = "system" | "night" | "blue-hour" | "midnight" | "forest"

export type TracklistState = "looking" | "known" | "unknown"

export type TransferHistory = {
  /**
   * Start of the period, Unix seconds; none for all time.
   */
  since: number | null
  /**
   * Over the period.
   */
  uploaded_bytes: number
  downloaded_bytes: number
  /**
   * Since delune started keeping count.
   */
  all_time_uploaded_bytes: number
  all_time_downloaded_bytes: number
  /**
   * Files sent in full over the period, and how many people got them.
   */
  files_sent: number
  people: number
  /**
   * Bytes per hour, oldest first, for charts (at most the last 90 days).
   */
  hours: Array<TransferHour>
  /**
   * Who took the most, most first.
   */
  top_people: Array<UploadPerson>
  /**
   * The folders taken most, most first.
   */
  top_albums: Array<UploadAlbum>
  /**
   * Finished uploads, newest first.
   */
  recent: Array<UploadRecord>
}

export type TransferHour = {
  /**
   * Unix seconds at the start of the hour.
   */
  hour: number
  uploaded_bytes: number
  downloaded_bytes: number
}

export type TrashBatch = {
  id: string
  /**
   * Unix seconds.
   */
  created_at: number
  /**
   * What it was, e.g. "Merged 2 folders into Fred again../USB".
   */
  label: string | null
  changes: Array<TrashChange>
  /**
   * Whether the person asking may undo it: what it needs is what its fix needed.
   */
  may_undo: boolean
}

export type TrashChange = {
  /**
   * `removed` (now in the trash), `moved` or `retagged`.
   */
  kind: string
  /**
   * Library-relative.
   */
  path: string
  /**
   * Where a moved file went.
   */
  to: string | null
}

export type TrashRestored = {
  /**
   * Files that couldn't go back because their place is taken; they stay in the trash.
   */
  left: Array<string>
}

export type UnplayedAlbum = {
  /**
   * Navidrome's album id.
   */
  id: string
  /**
   * Library-relative.
   */
  folder: string
  artist: string
  album: string
  bytes: number
  /**
   * Unix seconds when Navidrome first saw it.
   */
  added_at: number | null
  /**
   * `/api/v1/library/cover/...`.
   */
  cover: string | null
  /**
   * Whose request brought it in, when delune imported it.
   */
  owner: string | null
}

export type UnplayedAlbums = {
  albums: Array<UnplayedAlbum>
  /**
   * Unix seconds when it was worked out.
   */
  measured_at: number
}

export type UnplayedRemoved = {
  /**
   * `POST /api/v1/library/unplayed/undo/{batch}` puts it back.
   */
  batch: string
}

export type UpgradeAlbum = {
  /**
   * The album's id in Navidrome.
   */
  id: string
  artist: string
  title: string
  year: number | null
  /**
   * Served by delune.
   */
  cover: string | null
  /**
   * What the library has, like `MP3 320` or `FLAC 16/44.1`.
   */
  quality: string
  /**
   * Some of its tracks are lossy (otherwise it's CD quality and hi-res is wanted).
   */
  lossy: boolean
  /**
   * What an upgrade hunts for.
   */
  target: MinQuality
  /**
   * A better copy found on Soulseek ahead of time, like `FLAC 24/96`; none until one
   * turns up. Upgrade then gets it.
   */
  better: string | null
}

export type Upgrades = {
  albums: Array<UpgradeAlbum>
  /**
   * Unix seconds the last whole walk finished; none before the first.
   */
  checked_at: number | null
  /**
   * How far the first walk has got, while the list only covers part of the library.
   */
  progress: CheckProgress | null
}

export type Upload = {
  id: number
  username: string
  /**
   * The shared path they asked for.
   */
  filename: string
  size: number
  bytes: number
  status: UploadStatus
  reason: string | null
  /**
   * Unix seconds.
   */
  queued_at: number
  /**
   * Bytes per second.
   */
  speed: number
}

export type UploadAlbum = {
  /**
   * The shared folder, as peers see it.
   */
  folder: string
  /**
   * The folder's name, and the one above it (usually the artist).
   */
  title: string
  parent: string | null
  files: number
  bytes: number
  people: number
  /**
   * Unix seconds.
   */
  last_at: number
}

export type UploadIncomplete = { code: string; received: Array<number> }

export type UploadPerson = {
  username: string
  files: number
  bytes: number
  /**
   * Unix seconds.
   */
  last_at: number
}

export type UploadReceived = { received: number }

export type UploadRecord = {
  username: string
  /**
   * The shared path they asked for.
   */
  filename: string
  size: number
  bytes: number
  status: UploadStatus
  reason: string | null
  /**
   * Bytes per second.
   */
  speed: number
  /**
   * Unix seconds.
   */
  finished_at: number
}

export type UploadSession = {
  id: string
  /**
   * The largest piece one request may carry, in bytes.
   */
  max_chunk: number
}

export type UploadStatus = "queued" | "connecting" | "transferring" | "completed" | "failed" | "cancelled"

export type WishlistItem = {
  id: string
  query: string
  /**
   * For a single song: its title, matched against file names. Its download is
   * just that file.
   */
  track: string | null
  /**
   * The playlist it came from, if any.
   */
  playlist: string | null
  added_by: string
  /**
   * Unix seconds.
   */
  added_at: number
  /**
   * Start a download (for review) as soon as a good enough copy turns up.
   */
  auto_download: boolean
  min_quality: MinQuality
  paused: boolean
  last_searched: number | null
  /**
   * Good enough copies found by the last search.
   */
  last_matches: number
  /**
   * The best of them.
   */
  best: Candidate | null
  /**
   * The download started for this item, once one has been.
   */
  download_id: string | null
  /**
   * Same-origin address of the album's cover. Always set in responses: the
   * cover it was added with, else one the server looks up from the query.
   */
  cover: string | null
  /**
   * The album's artist, when it's known apart from the query.
   */
  artist: string | null
  /**
   * The album's title, when it's known apart from the query.
   */
  album: string | null
}

export type WishlistRequest = {
  query: string
  track: string | null
  playlist: string | null
  auto_download: boolean
  min_quality: MinQuality
  /**
   * The album's cover, when the client already has it (a Deezer result).
   */
  cover: string | null
  /**
   * The album's artist and title apart, when the client has them (a Deezer
   * result), so the list can show the album over its artist.
   */
  artist: string | null
  album: string | null
}

export type WishlistUpdate = { auto_download: boolean | null; min_quality: MinQuality | null; paused: boolean | null }
