# Architecture

This document explains how delune is put together and where to find things. It's
meant to be read top to bottom once; after that, the crate-level docs
(`cargo doc --open`) are the detailed reference.

## The shape of the system

```mermaid
flowchart TB
    subgraph host["Navidrome host"]
        direction TB
        server["delune serve<br>(axum HTTP API + embedded web UI)"]
        slsk["Soulseek client<br>delune-soulseek"]
        lib["Library<br>delune-library"]
        db[("Data folder<br>jobs · accounts · settings (JSON)")]
        music[/"Music folder"/]
        nd["Navidrome"]
        server --> slsk
        server --> lib
        server --> db
        lib --> music
        nd --> music
        server -- "startScan (Subsonic API)" --> nd
    end
    web["Web UI<br>(browser)"] -- HTTP + SSE --> server
    tui["delune-tui<br>(any machine)"] -- HTTP + SSE --> server
    slsk <-- "TCP" --> network(("Soulseek<br>network"))
    server -. "metadata" .-> mb["MusicBrainz · Deezer · iTunes · LRCLIB"]
```

- **One server, two clients.** The server owns all state and all work. The web UI
  and the TUI are thin: they render what the API returns and send user intent back.
  Nothing is possible in one client that isn't possible over the API.
- **Same host as Navidrome.** Navidrome can't accept uploads, so delune needs write
  access to the music folder. See [ADR 0001](adr/0001-rust-single-binary.md).
- **Two binaries.** `delune` is the server with the compiled web UI, plus `delune
  setup`. `delune-tui` is the terminal client, small enough to install anywhere; it
  finds the server by its address, its host, or the Navidrome address next to it.

## Crates

Dependencies point downward; nothing depends on `delune-server` except the binary.

```mermaid
flowchart TB
    bin[delune] --> server[delune-server]
    bin -- "setup wizard" --> tui[delune-tui]
    client[delune-tui binary] --> tui
    server --> bandcamp[delune-bandcamp]
    server --> soundcloud[delune-soundcloud]
    server --> resolve[delune-resolve]
    server --> library[delune-library]
    server --> soulseek[delune-soulseek]
    server --> navidrome[delune-navidrome]
    tui --> core[delune-core]
    resolve --> core
    library --> core
    soulseek --> core
    navidrome --> core
    server --> core
```

| Crate | Responsibility | I/O? |
|---|---|---|
| `delune-core` | Shared vocabulary: `Quality`, `Provider`, `SourcePolicy`, `Release`, API types | None |
| `delune-resolve` | Understand pasted links; match a release across services | HTTP (resolution) |
| `delune-soulseek` | Speak the Soulseek protocol: server session, peers, search, transfers, sharing | TCP |
| `delune-navidrome` | Subsonic API: auth, ownership checks, scans | HTTP |
| `delune-library` | Naming templates, layout detection, tagging, verification, import | Filesystem |
| `delune-server` | HTTP API, job orchestration, persistence, web UI assets | All of the above |
| `delune-bandcamp` | Bandcamp search, release pages, a fan's purchases and downloads | HTTP |
| `delune-soundcloud` | SoundCloud profiles, RSS feeds and track pages (no API keys) | HTTP |
| `delune-tui` | Terminal client, and the screens of `delune setup` | HTTP to the server |

Keeping pure logic in `delune-core` and at the bottom of each crate (for example
`delune-soulseek::wire`, `delune-library::naming`) means most behaviour is tested
without networks or disks.

## The main flow

What happens between typing into the search bar and a new album appearing in
Navidrome.

1. **Classify input**: `delune_resolve::classify` decides whether the input is a
   link or text. Clients call `GET /api/v1/classify` as the user types so both UIs
   show the same "Spotify album" hint.
2. **Resolve**: links become a release or track from each service's public metadata
   (`delune_resolve::Resolver`: Deezer and iTunes APIs, Spotify's embed page, oEmbed,
   JSON-LD, Open Graph, MusicBrainz), cached for an hour. Playlists become a list of
   songs; `GET /api/v1/playlists/albums` groups them into the albums they're on (see
   *Album hunts* below). See [ADR 0003](adr/0003-link-resolution.md).
3. **Search**: `SourcePolicy::search_order()` decides which sources are asked, in
   what order; Soulseek is always first, enforced in one tested function.
   `GET /api/v1/search` streams a `resolved` event for links, then results over
   Server-Sent Events as peers answer.
4. **Rank**: responses are grouped into one candidate per folder and sorted by
   lossless-first, completeness, `Quality::rank` and availability (`Candidate::rank`).
   For links, the web client ranks folders holding the linked tracklist first. See
   [ADR 0004](adr/0004-quality-ranking.md). Library state (`/api/v1/library/album`)
   marks what Navidrome already has.
5. **Download**: `POST /api/v1/downloads` creates a job for a folder (or some of its
   files); every file is queued with the peer at once through
   `delune-soulseek::transfer` into `<data dir>/staging/<job>/`, resuming from
   `.part` files. Jobs survive restarts (saved in `delune.db`, see below) and can be stopped and resumed.
6. **Verify and plan**: every file is decoded end to end and checked for transcodes
   (`delune_library::verify`); tags and the naming template decide where each file
   goes (`delune_library::import::plan`), and conflicts are found before anything moves.
7. **Review**: the job waits for its requester; with approval required, for an admin.
   See [ADR 0005](adr/0005-always-review.md).
8. **Import**: files move into the library (copying across filesystems), then in the
   background artwork is embedded, lyrics are fetched from LRCLIB, and Navidrome
   rescans (`delune_server::finishing`).

## Album hunts

"Get best copy" (web, `b` in the TUI, and every album of a pasted playlist) starts
a hunt: `POST /api/v1/hunts`, or `/api/v1/hunts/batch` for a playlist's albums. A
hunt lives in `delune_server::hunts` and works on whole albums only.

Before a hunt starts, the server asks Navidrome (`library::lookup`) whether the
album is there. If it has every track (`library::has_whole`), nothing starts:
`POST /hunts` answers 409 `in-library` unless the request says `again`, and the
batch counts the album in `in_library`. An album the library only partly has is
got whole, and review skips or upgrades the tracks already there. If Navidrome
can't be reached, the hunt goes ahead.

1. **Tracklist**: the client's (a pasted album link's), Deezer's when the album is
   found there, or failing both a guess from the copies on Soulseek
   (`delune_library::album_check::consensus`): the biggest folder holding the most
   songs any two folders share, never just the popular songs everyone has. A guess
   is marked (`tracks_guessed`), only ever grows, and gives way to Deezer's
   tracklist on a later search. Every request to Deezer is paced (~110 ms apart,
   `music::deezer_turn`) and retried with backoff on its quota error or a network
   failure; the hunt keeps the album's Deezer id so a failed tracklist read is
   retried. A playlist song's single is kept only when Deezer answered that no
   album has the song; when Deezer couldn't be asked, the song is left unmatched.
2. **Search and choose**: Soulseek is searched (two hunts at a time); disc folders
   are joined into one candidate, each candidate is assessed against the tracklist
   (`album_check::assess`: missing, extra and wrong-length tracks, and whether every
   track is the same codec and depth/rate or lossy bitrate band), and the best
   complete one is picked by the "Best copy" setting, exactness, then the usual
   ranking. Copies tried in the last day aren't tried again.
3. **Download and watch**: a normal download job, tagged with the hunt's id. A
   failed file, 30 minutes without progress, or a stopped job ends the attempt and
   the next copy is tried, up to five. Lossy copies are never started on their
   own: when there's no FLAC at all, the hunt says "No FLAC" and keeps the best
   lossy copies as options (most complete, then bitrate) for "Get anyway".
4. **Check**: once the job is checked for review, `hunts::checked` runs the same
   album check on the files that arrived, always against the whole release
   (counting tracks the library already has when it joins the library's copy); a
   hunt's download never gets the "a few chosen songs" exemption, and one without a
   tracklist can't pass. A faulty copy is blocked from import, discarded, and the
   hunt moves on; a clean one waits in Review like any download (ADR 0005 still
   holds). Only a copy someone picked goes to Review with its faults listed.
5. **No perfect copy**: after five sources, or when nothing complete exists, the
   hunt keeps its closest copies as options to pick from (one `pick-a-copy`
   notification per batch) and goes back to **watching**, sharing the wishlist's
   search allowance.

Manual downloads get the same album check: `ReviewReport.faults` lists what's
wrong and blocks the import until someone allowed to import accepts it
(`POST /api/v1/downloads/{id}/accept-faults`). Hunts are private to whoever started
them, and picking or retrying one needs the right to download.

After "Get all" on a pasted playlist, clients ask "Make playlist?" (skipped when the
person's "Auto-create playlists" preference is on, `PUT /api/v1/session/preferences`).
`POST /api/v1/playlists/navidrome` (`delune_server::mirrors`) keeps a mirror of the
original per person and link, finds each song in the library with `search3` (the
album's copy over a single's) and replaces the Navidrome playlist's songs in the
original's order, so pasting again updates the same playlist. delune's Navidrome
account makes it and gives it to the person's Navidrome account; songs the library
lacks are left out until an import of one of the playlist's hunts syncs it again,
once Navidrome has scanned.

## Explore

`GET /api/v1/explore` (`delune_server::explore`) suggests albums the library doesn't
have, built per person from their own plays. A build weighs the person's albums from
Navidrome (`getAlbumList2` frequent, recent, starred, highest) by plays, how recently
and stars or ratings, keeps the top 25 as seeds, and asks ListenBrainz Labs and
Deezer for artists like the seeds' artists. A similar artist counts when both
sources agree, or one is at least 0.8 sure; their studio albums are scored by seed
weight × similarity and spread across "Because you play …" rows, at most two per
artist. Albums in the library, hunted, requested, wishlisted or dismissed are left
out. Builds run nightly and on `POST /explore/refresh` (once per ten minutes), in the
background; outside answers are kept for a week in the `lookups` table. Getting a
pick (`POST /explore/picks/{id}/get`) starts a hunt, or files a request for someone
who can't download. Subsonic only gives the signed-in user their own play counts and
delune keeps no passwords, so for now only the Navidrome account in the config has
plays (`explore::PlaySource`); everyone else sees `needs-plays`.

## Integrations

Settings → Integrations connects Deezer, Qobuz, Tidal and YouTube Music with the
admin's own account (`delune_server::integrations`). delune has no service-specific
download code: it runs a downloader program the admin installs (by default
`/opt/delune-rip/delune-rip`) with `check`, `fetch` and `login` argument templates, the
login only in its environment (`DELUNE_CREDENTIAL`, `DELUNE_PROVIDER`), never in an
argument or a log. Logins are sealed (AES-256-GCM, key in `integrations.secret`). The
integrations switched on and connected make up the saved `SourcePolicy` (key
`source-policy`), so `GET /api/v1/sources` and hunts both follow `search_order()`:
Soulseek first, then the admin's order. A hunt that finds nothing usable hands its
album to them once, one service at a time and one fetch at a time server-wide; exit 3
moves on quietly, exit 77 marks the login for reconnecting and tells admins. The outside
downloader goes after them, and whatever arrives waits in Review.

Beside the main flow: the **wishlist** repeats searches on Soulseek's wishlist
interval; **automation** follows artists and looks for quality upgrades; **sharing**
indexes the library, answers searches (including from the distributed network) and
serves uploads; **chat** keeps private messages and rooms.

## Storage

Everything delune keeps lives in its data directory:

- `delune.db`: one SQLite database (WAL mode, readable only by delune). Each part of
  the server saves its state as a JSON document under its own key (`jobs`,
  `accounts`, `wishlist`, `hunts`, `requests`, `notifications`, settings…), written in one
  transaction. A `peers` table records how downloads from each Soulseek user went,
  which breaks ties when ranking results. A `lookups` table keeps answers from outside
  services (Explore's) for a week. JSON files from before the database are
  imported on first start and kept as `*.json.imported`.
- `config.toml`: connections set from the web UI (library folder, Navidrome,
  Soulseek); flags and `DELUNE_*` variables override it.
- `staging/<job>/`: downloads waiting for review.
- `avatars/`, `share-cache.json`: profile pictures, and a cache of audio properties
  that makes re-indexing the library for sharing fast.

## API

- REST under `/api/v1`, JSON bodies, versioned by path.
- Search and chat stream over Server-Sent Events; downloads and uploads are polled.
- Sign-in checks Navidrome credentials and issues delune's own session: an
  `HttpOnly` cookie for browsers, a bearer token for the TUI. See
  [ADR 0006](adr/0006-navidrome-accounts.md). Every route except health and the
  session needs one; permissions (split by area, with role presets, quotas and
  escalation rules: [ADR 0007](adr/0007-roles-and-quotas.md)) are checked per
  handler, and quotas in `quotas.rs` on every path that starts a download.
- `GET /api/v1/openapi.json` describes every route (OpenAPI 3.1, from `#[utoipa::path]`
  annotations on the handlers); a test fails if a registered route isn't described.
- `web/src/lib/api.generated.ts` is generated from `delune-core::api`
  (`scripts/generate-types.sh`), and `api-contract.ts` checks the hand-written web
  types against it at compile time. CI fails if the generated file is stale.

## Web UI

React 19, Vite, TanStack Query, Tailwind CSS v4 and shadcn/ui components on Base UI.
Built into `web/dist` and embedded into the binary with `rust-embed`; unknown paths
fall back to `index.html` for client-side routing, unknown `/api/*` paths return 404.

Design rules (full detail in [design/web-ui.md](design/web-ui.md)): dense and keyboard-first (⌘K / `/` focus search), one accent colour
taken from album artwork, IBM Plex Sans with tabular figures, designed
empty and error states, and correct at 400px wide.

## Terminal UI

ratatui with the standard single-state model: `App` holds state, `ui::draw` is a
pure function of it, and background tasks talk to the event loop over a channel
instead of touching the terminal. Three screens (Search, Downloads, Review) cover
the whole flow; destructive actions ask for confirmation. `b` gets the best copy of
the album under the cursor, Downloads lists hunts above downloads with a pick-a-copy
list, and a pasted playlist opens as its albums. Catalogue albums (from Deezer) get
their own mark and colour, apart from copies on Soulseek. Covers are drawn with
`ratatui-image`.

## Testing

- Unit tests live next to the code (`#[cfg(test)]`). Protocol and parser code is
  tested against byte-level fixtures and published test vectors.
- Server routes are tested in-process with `tower::ServiceExt::oneshot`.
- The Soulseek client is tested end to end against fake servers and peers over real
  sockets: searching, downloading and resuming, browsing, chat, uploads, answering
  searches and joining the distributed network.
- Live tests (`cargo test -p delune-resolve --test live -- --ignored`) check link
  resolution against the real services.
- `nix flake check` boots a NixOS VM with the module and checks the service answers.
- CI runs `cargo fmt --check`, `clippy -D warnings`, `cargo test`, rustdoc with
  warnings denied, and the web typecheck, lint and build on every push.
