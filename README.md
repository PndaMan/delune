<div align="center">

<img src="docs/assets/logo.svg" width="112" alt="">

# delune

**Find music, check it, and file it into Navidrome. Soulseek first.**

A self-hosted server with a web UI and a terminal UI. Paste a link from any
service or type what you're looking for; delune finds the best copy on Soulseek,
lets you review it, and puts it in your library with the tags, artwork, lyrics and
file names you asked for.

[![CI](https://github.com/PndaMan/delune/actions/workflows/ci.yml/badge.svg)](https://github.com/PndaMan/delune/actions/workflows/ci.yml)
[![Docs](https://img.shields.io/badge/docs-pndaman.github.io%2Fdelune-aeb8ff)](https://pndaman.github.io/delune/)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-4f5bd5)](LICENSE)
[![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-aeb8ff)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/runs_on-Linux%20·%20macOS%20·%20NixOS%20·%20Docker-aeb8ff)](https://pndaman.github.io/delune/install/script.html)

**[Documentation](https://pndaman.github.io/delune/)** ·
[Quick start](https://pndaman.github.io/delune/quick-start.html) ·
[Install](https://pndaman.github.io/delune/install/script.html) ·
[Troubleshooting](https://pndaman.github.io/delune/operate/troubleshooting.html)

<img src="docs/assets/results.png" alt="Searching for Pink Floyd's The Dark Side of the Moon: Pink Floyd's picture at the top, filters for artists, albums and songs, the album on Deezer, and matching songs on Soulseek with their quality" width="860">

</div>

> [!NOTE]
> **delune works end to end** — search, download, review, import, sharing — and runs in
> production next to its author's Navidrome, but there's no tagged release yet, so
> install [from source](https://pndaman.github.io/delune/install/source.html) or with
> [Nix](https://pndaman.github.io/delune/install/nixos.html) for now. Progress is in the
> [roadmap](docs/ROADMAP.md).

<table>
  <tr>
    <td width="50%"><img src="docs/assets/search.png" alt="The search screen: tonight's moon above a large search field"></td>
    <td width="50%"><img src="docs/assets/release.png" alt="A release opened: large album cover, quality, availability, the full tracklist with every track ticked, and buttons to follow the artist or keep the album complete"></td>
  </tr>
  <tr>
    <td align="center">Search, under tonight's actual moon phase</td>
    <td align="center">Every release opens with its artwork and tracks to pick from</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/assets/library.png" alt="Library and imports settings: naming presets, the template split into artist folder, album folder and file, and a live folder-tree preview"></td>
    <td width="50%"><img src="docs/assets/tui.png" alt="delune-tui in a terminal: search results with quality and library marks, and the album cover beside the selected release's files"></td>
  </tr>
  <tr>
    <td align="center">Name files your way, previewed as a folder tree</td>
    <td align="center"><code>delune-tui</code>: the whole flow in a terminal, covers included</td>
  </tr>
</table>

<p align="center">
  <img src="docs/assets/phone.png" alt="delune on a phone: the artist at the top of the results, filters, and albums from Deezer" width="300">
  <br><sub>Designed for phones, and installable as an app</sub>
</p>

## Why

Getting an album into a self-hosted library usually means juggling a Soulseek
client, a link converter, a tagger and a file manager, then waiting for a scan.
delune is one tool for the whole path, built around a few rules:

- **Soulseek is always searched first.** Streaming services are only used if you
  switch them on.
- **Nothing reaches your library without review.** You see the tracklist,
  quality, artwork and any problems before you approve an import.
- **Your library's conventions win.** delune learns how your existing folders are
  named and follows them; every detail is adjustable.
- **It's a good Soulseek citizen.** It shares your library, rate-limits searches and
  respects other people's upload queues.

## How it works

```mermaid
flowchart LR
    A[Paste a link<br>or type a search] --> B[Resolve the release<br>MusicBrainz · UPC · ISRC]
    B --> C{Already in<br>Navidrome?}
    C -- no, or a better copy exists --> D[Search Soulseek]
    D -. only if enabled .-> E[Streaming sources]
    D --> F[Rank by match,<br>completeness, quality]
    E --> F
    F --> G[Download to staging<br>and verify]
    G --> H[Tag · artwork · lyrics]
    H --> I[You review]
    I -- approve --> J[Move into library<br>and rescan Navidrome]
```

The server runs on the same machine as Navidrome, because Navidrome has no upload
API: delune writes into the music folder and then asks Navidrome to rescan just
that folder. The web UI and the terminal client are both clients of the server's
HTTP API, so `delune-tui` runs on your laptop and finds the server from its address
or your Navidrome's.

## Features

**Find**
- Search Soulseek, or paste a link from Spotify, Apple Music, Tidal, Qobuz, Deezer,
  YouTube Music, SoundCloud, Bandcamp or MusicBrainz. Links resolve to the release,
  and results rank by how much of its tracklist each folder holds.
- **Get best copy** of any album, from a search, a Deezer album or a pasted link.
  delune checks every copy on Soulseek against the release's tracklist, downloads
  the best complete one at a single quality, and moves on to someone else's copy
  when one fails, stalls or turns out incomplete. When no copy is perfect, it lists
  the closest ones to pick from.
- Paste a Spotify, Apple Music or Deezer playlist to see the albums its songs are on,
  with the ones you own greyed out, and get the best copy of the rest in one press.
  It can become a Navidrome playlist in the original's order too, filling in as the
  albums arrive (asked each time, or always with "Auto-create playlists").
- Albums from the Deezer catalogue carry a small mark; copies on Soulseek show who
  shares them.
- Results ranked lossless first, complete before partial, then resolution and
  availability, with artwork, "in library" and "N missing" badges, and filters.
- A wishlist that keeps searching and downloads good copies for review. Follow an
  artist and their new albums join it; upgrading lossy albums is opt-in.
- Artist, album and song pages (with lyrics) that open from anywhere and share as links.
- Search results lead with the artist you named, and switch between artists, albums
  and single songs; a song downloads on its own, with its album's cover.
- New releases from the artists you follow, and a notification when one arrives
  (on your phone, in ntfy or on Discord).

**Soulseek, natively** (no slskd)
- Searching, downloads with queue position, resume and retry, stop and resume.
- Browse anyone's shares and profile; any folder opens like a search result.
- Star favourite people: their shares are kept, so they open instantly.
- Private messages and chat rooms.
- Share your library (opt-in): uploads with slots, speed limits, per-person queues,
  blocking, a leecher policy, and the distributed search network, so people find you.
- Uploads you can follow: who downloaded what, your ratio, and totals kept across restarts.

**Check and import**
- Every download waits for review. Each file is decoded, and transcodes posing as
  FLAC are flagged. Albums missing tracks, with tracks of the wrong length or at mixed
  quality are held until you accept what's wrong.
- Naming templates with live preview, matched to your library; imports land in the
  Navidrome folder and trigger a scan.
- Synced lyrics from LRCLIB (a sidecar `.lrc`, in the tags, or both) and cover art on
  every import, from Deezer when the download has none.
- Better copies replace worse ones; tracks you add join the album you already have,
  renumbered to its current tracklist. Keep an album complete as the artist adds to it.
- A library check that merges albums split over folders, makes tracks agree on which
  album they're on, and removes doubled tracks. Nothing is deleted: every change can be
  undone.
- Add music you already have: tracks, a folder or a zip, checked like any download.

**Bandcamp and SoundCloud**
- Albums show their Bandcamp price, with a link to buy there (delune never takes payment).
- Link your own Bandcamp account: purchases are listed, albums you own say so, and
  "Get the files" downloads them for review.
- Artist pages show the artist's SoundCloud and newest tracks. Follow them there and
  new tracks join the wishlist; free downloads open where the artist offers them.
  Only public pages and SoundCloud's own RSS feeds are read, and no audio is pulled
  from SoundCloud.

**People**
- Sign in with Navidrome accounts; Navidrome admins are admins.
- Per-person permissions and an optional admin approval step.
- Profile pictures, themes (Night, Blue hour, Midnight, Forest) and accents.

**Everywhere**
- A web app that installs as a PWA and is designed for phones, not just shrunk to fit.
- `delune-tui`, a terminal client for any machine that does the whole flow: search,
  download, review, import.
- `delune setup`, a terminal wizard that configures and starts everything.
- A NixOS module, a Docker image, an Arch package and a Homebrew formula.

Planned: transcoding options, and release binaries and packages. Streaming sources come last, and only if you opt in.

## Quick start (development)

You need Rust 1.90+ and [Bun](https://bun.sh).

```sh
git clone https://github.com/PndaMan/delune && cd delune

# Web UI (rebuild whenever you want it embedded in the binary)
(cd web && bun install && bun run build)

# Server on http://localhost:7474
cargo run -- serve

# In another terminal: the terminal client
cargo run -p delune-tui -- localhost
```

To search, give the server a Soulseek account (a new username is registered the
first time it logs in):

```sh
DELUNE_SLSK_USERNAME=you DELUNE_SLSK_PASSWORD=secret cargo run -- serve
```

For web development, `scripts/dev.sh` runs the API server and the hot-reloading
web UI together; open http://localhost:5173.

### Accounts

Point delune at Navidrome and everyone signs in with their Navidrome account;
Navidrome admins are delune admins ([ADR 0006](docs/adr/0006-navidrome-accounts.md)):

```sh
DELUNE_NAVIDROME_URL=http://localhost:4533 \
DELUNE_NAVIDROME_USERNAME=admin DELUNE_NAVIDROME_PASSWORD=secret \
cargo run -- serve
```

Without Navidrome, delune runs in **open mode**: no sign-in, and whoever can reach
it is an admin. Keep an open-mode server off the internet.

## Install

### Docker, in one command

On any Linux machine with Docker:

```sh
git clone https://github.com/PndaMan/delune && cd delune && ./deploy/setup.sh
```

It asks for your music folder, whether you already run Navidrome (if not, it runs
one alongside delune and creates its admin account), and a Soulseek account. It
checks each answer, starts everything, and waits until delune is healthy. It can
also put delune on your Tailscale address over HTTPS, send iPhone notifications, and
back up offsite with restic. Then it offers to look after delune by itself: a backup
every night, and once a week an update (signed releases only, when cosign is
installed) that puts the old version back if the new one doesn't come up healthy.

After that there's nothing to look after: both containers restart with the machine,
logs rotate, a stuck delune restarts itself, Soulseek reconnects after drops (and
restarts its session if it stays offline, telling admins if that doesn't help), and
delune's settings, database and sessions live in `./data` next to the checkout.
`./deploy/setup.sh` again changes answers, `./deploy/update.sh` updates now, and
`./deploy/doctor.sh` checks everything and saves a report for bug reports. To pair the
iPhone app, open your profile picture in the web UI, choose **Pair a phone**, and scan
the code.

### Install script

On Linux or macOS, once there's a tagged release:

```sh
curl -fsSL https://raw.githubusercontent.com/PndaMan/delune/main/install.sh | sh
```

It works out your system (Linux or macOS, Intel or ARM), installs `delune` and
`delune-tui` from the latest release (checking the download's checksum; the Linux
builds are static, so they run on any distribution, NixOS included) and starts
`delune setup`: a wizard in the terminal that asks
for your music folder, Navidrome and Soulseek, tries each one, writes the settings,
and sets delune up as a systemd service. Run `delune setup` again any time.

Run the script again to upgrade, or with `--uninstall` to remove delune (your data
stays). `sh -s -- --help` lists the rest: a specific `--version`, `--bin-dir`,
`--no-setup`, `--dry-run` and more. The
[install guide](https://pndaman.github.io/delune/install/script.html) has the details.

On another computer, `delune-tui myserver` connects to it. Give it delune's address,
the host name, or your Navidrome's address; it looks next to Navidrome, remembers
where it found delune, and keeps you signed in.

However you install it, you can also open delune in a browser the first time: it asks for your
music folder, Navidrome and a Soulseek account, checks each one, and saves them to
`config.toml` in its data folder (readable only by delune). Flags and `DELUNE_*`
environment variables still work and take precedence; settings made that way show
as fixed in the web UI.

### NixOS

delune is a flake with a NixOS module:

```nix
{
  inputs.delune.url = "github:PndaMan/delune";

  outputs = { nixpkgs, delune, ... }: {
    nixosConfigurations.server = nixpkgs.lib.nixosSystem {
      modules = [
        delune.nixosModules.default
        {
          services.delune = {
            enable = true;
            libraryDir = "/srv/music";               # the folder Navidrome scans
            group = "navidrome";                     # so it can write there
            soulseek.username = "your-name";
            navidrome.url = "http://127.0.0.1:4533";
            navidrome.username = "admin";
            environmentFile = "/run/secrets/delune.env"; # DELUNE_SLSK_PASSWORD, DELUNE_NAVIDROME_PASSWORD
            openFirewall = true;                     # the Soulseek port
          };
        }
      ];
    };
  };
}
```

The service listens on `127.0.0.1:7474`; put your reverse proxy in front of it.
`nix build github:PndaMan/delune` builds the binaries, and
`nix profile install github:PndaMan/delune` puts `delune-tui` on your path.

**Through a VPN.** Soulseek shows peers your IP address. To keep delune's traffic on a
VPN (and stop it if the VPN drops), either run it inside a VPN container's network or
in a network namespace that only has the VPN:

```nix
services.delune.vpn.container = "gluetun";  # delune runs as a container in gluetun's network
services.delune.listen = "0.0.0.0:7474";    # publish 7474 and the Soulseek port on gluetun
services.delune.vpn.user = "1024:100";      # match the owner of a NAS music share

# or, with namespaced WireGuard:
services.delune.vpn.namespace = "wg";       # /run/netns/wg
```

Settings → Connections shows the address Soulseek sees, so you can check it's the VPN's.
With Docker, `compose.yaml` has the same setup with gluetun, commented out.

### Docker by hand

```sh
cp .env.example .env   # set MUSIC_DIR (and PUID/PGID to its owner); the rest is optional
docker compose up -d
```

[`compose.yaml`](compose.yaml) mounts your music folder at `/music`, keeps delune's
own data in `./data`, and has a health check, log rotation and an optional bundled
Navidrome (`COMPOSE_PROFILES=navidrome`). A missing or unwritable folder stops
delune at startup with a message saying what to fix.

### Arch Linux

[`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD) builds delune with a hardened
systemd service:

```sh
sudoedit /etc/delune/delune.env   # library folder, Soulseek and Navidrome details
sudo systemctl enable --now delune
```

The service can write to `/srv/music`. For a library elsewhere, `systemctl edit delune`
and add `ReadWritePaths=/path/to/music`.

### Homebrew and release binaries

Tagged releases publish binaries for Linux and macOS (x86_64 and ARM) on the
[releases page](https://github.com/PndaMan/delune/releases), and
[`packaging/homebrew/delune.rb`](packaging/homebrew/delune.rb) installs them
(`brew services start delune` runs it in the background). On other Linux systems,
copy the binary to `/usr/bin` and use the unit in [`packaging/systemd/`](packaging/systemd/).

## Other sources

delune downloads from Soulseek. It has no built-in downloaders for streaming
services: fetching from them means getting around their copy protection and terms,
which delune won't do. If you already have a downloader you trust, Settings has an
opt-in "Other sources" section where someone who manages delune can name a program
(`yt-dlp`, say) and its arguments. delune runs it for a link — directly, with no
shell, substituting only the link and the folder to write to — and whatever it
fetches goes through the same review before it reaches your library. The program
runs as the delune server, so only point it at something you'd run yourself.

## Project layout

```text
crates/
  delune            the server binary: `delune serve`, `delune setup`
  delune-core       domain types and pure logic: quality, providers, releases
  delune-soulseek   native Soulseek protocol client
  delune-resolve    link parsing and cross-service release matching
  delune-navidrome  Subsonic API client for Navidrome
  delune-library    naming templates, tagging, import into the library
  delune-server     HTTP API and embedded web UI
  delune-tui        the terminal client (`delune-tui`) and the setup wizard's screens
  delune-bandcamp   Bandcamp releases, prices and purchases
  delune-soundcloud SoundCloud profiles, feeds and tracks
web/                React + TypeScript web UI (shadcn/ui on Base UI)
docs/               architecture, decisions (ADRs), research, roadmap
```

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for how the pieces fit, and
[docs/adr/](docs/adr/) for why things are the way they are.

## Contributing

Issues and pull requests are welcome; start with
[CONTRIBUTING.md](CONTRIBUTING.md). Security problems go through
[SECURITY.md](SECURITY.md), not public issues.

## A note on use

delune is a tool for managing *your* music library. Soulseek is a file-sharing
network: share what you're comfortable sharing and respect the network's rules.
Streaming integrations are off by default, and using them may break those
services' terms. You're responsible for what you download and where you live.

## Credits

delune ships these free resources, under their own licences:

- [IBM Plex Sans](https://github.com/IBM/plex), the type on the web and on the iPhone:
  SIL Open Font License 1.1. The web gets it from
  [@fontsource/ibm-plex-sans](https://fontsource.org/fonts/ibm-plex-sans); the iPhone bundles the
  font files with their licence (`ios/Delune/Resources/Fonts/OFL.txt`).
- [Lucide](https://lucide.dev) icons on the web (`lucide-react`): ISC License (the parts from Feather: MIT).
- The [EFF large word list](https://www.eff.org/dice) for suggested passwords: CC BY 3.0 US.
- [SF Symbols](https://developer.apple.com/sf-symbols/) on the iPhone, drawn by iOS at runtime under
  Apple's terms for apps on its platforms. The repo ships none of their files.

No Radix Colors, Phosphor or Tabler icons are used.

## License

[AGPL-3.0-or-later](LICENSE). If you run a modified delune as a service for other
people, you must offer them your source.
