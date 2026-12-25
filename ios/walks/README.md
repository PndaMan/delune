# Walks

The real iPhone app, in a simulator, against a real delune and Navidrome with a library as big as a heavy user's.
XCUITest does what a person would and fails when a page takes too long, stops at a dead end or gets something wrong.
Demo screenshots (`ios.yml`) can't catch those: their data is small, instant and always right.

`.github/workflows/walks.yml` runs walks A to G, K and L on every pull request that touches the app or the server, and all of
them every night on main. For one state, or another branch: *Actions > Walks > Run workflow*, or push to
`walks/<name>`.

The server builds beside the app, while Navidrome reads the library. Its dependencies come from a cache that the nightly
run on main saves, so a pull request compiles only delune's own crates; one that changes `Cargo.lock` keeps its own copy.

## The walks (`ios/DeluneWalks/DeluneWalks.swift`)

| Walk | What it does |
| --- | --- |
| A | Opens every Library page, times it against its budget, and compares its rows with the server's |
| B | The same for Upgrades |
| C | The first row of each of those pages opened its album, with its songs (tapped during A and B) |
| D | Fetches the songs an album is missing: Navidrome and the app must end with one album, all nine songs |
| E | Finds an album by searching, fetches it with the outside downloader, reviews and imports it |
| F | Fetches one song from its page, which must say when it's done |
| G | A server that answers 502: every page says so, with Try again |
| H | A slow server: the same pages, a few seconds more |
| I | A server without the newest endpoints |
| K | Gets one of an album's missing songs from its row and the rest with the one button: one album, whole, nothing fetched twice |
| L | Library's lights: each check's count is the server's, and Tags and covers' is what `library.py` broke. Fixing or ignoring an album turns its light down, Fix all fixes what it says, and a new check finds nothing left |
| Empty | A library with nothing to fix: every page says so, and every light is a tick |

Identify isn't here: ShazamKit needs a microphone and Shazam's own catalogue, and a simulator has neither.
Neither is anything over Soulseek, which would need a pretend network of peers.

Each run leaves a `walks` artifact and a table on its page. Page times are the simulator's on a shared runner, which can
be several times slower than a phone and vary twofold between runs, so budgets are roomy: they catch minutes.

## What's behind the app

- `library.py` writes the library: invented names, silent FLAC and MP3 files with real tags, and a few percent each of
  gaps, duplicates, mixed quality, split albums, bad tags and missing covers. The same size is always the same library.
- `catalogue.py` stands in for Deezer, over HTTPS, from the same made-up catalogue. delune reaches it through
  `HTTPS_PROXY`, and every other address is refused, so nothing depends on a live service.
- `fake_downloader.py` is the outside downloader: it writes songs of noise, tagged as another release of the album.
- `proxy.py` makes the server slow, broken or old, each on a port of its own.
- `server.py` starts it all in one folder, with a password made up for the run, and `--stop` ends it.
- `measure.py` times each Library endpoint by itself. `collect.py` makes the run's summary and artifact.

The app opens already paired through `DELUNE_WALK_SERVER` and `DELUNE_WALK_TOKEN` (`App/LaunchPairing.swift`), which
only Debug builds read.

## Without a Mac

Everything but the app runs on Linux:

```sh
cargo build -p delune
DELUNE=target/debug/delune NAVIDROME=/path/to/navidrome python3 ios/walks/server.py /tmp/walk
env $(xargs < /tmp/walk/walk.env) python3 ios/walks/measure.py
python3 ios/walks/server.py /tmp/walk --stop
```

## Adding a walk

Add a `test…` method to `DeluneWalks`. `step("name")` keeps a screenshot and the UI tree, `record` a time. An album the
walk needs by name goes at the top of `library.py`'s `build`, so it's there in every size of library.
