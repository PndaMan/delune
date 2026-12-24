# Configuration

delune reads its settings from three places. **Command-line flags and environment
variables win**; `config.toml` fills in the rest; everything else lives in delune's
database and is changed from the web app. Connections set by flags or variables show
as fixed in Settings → Connections.

## `delune serve`

| Flag | Environment variable | Default | |
|---|---|---|---|
| `--bind` | `DELUNE_BIND` | `0.0.0.0:7474` | Address for the web app and API |
| `--public-url` | `DELUNE_PUBLIC_URL` | — | Where people reach delune from anywhere, like `https://nas.tail1234.ts.net`; phones pair with it. Can also be set in the apps (Server settings); when this is set it wins and the apps show it locked |
| `--data-dir` | `DELUNE_DATA_DIR` | `delune-data` | Where delune keeps its data ([what's in it](data-folder.md)) |
| `--library-dir` | `DELUNE_LIBRARY_DIR` | — | The music folder Navidrome scans; imports go here |
| `--naming-template` | `DELUNE_NAMING_TEMPLATE` | `{album_artist}/[{year} - ]{album}/{track} - {title}` | Until naming is saved in the web app |
| `--slsk-username` | `DELUNE_SLSK_USERNAME` | — | Soulseek account (with the password) |
| `--slsk-password` | `DELUNE_SLSK_PASSWORD` | — | |
| `--slsk-port` | `DELUNE_SLSK_PORT` | `2234` | Port other Soulseek users connect to |
| `--navidrome-url` | `DELUNE_NAVIDROME_URL` | — | Turns on sign-in, library checks and rescans (with the next two) |
| `--navidrome-username` | `DELUNE_NAVIDROME_USERNAME` | — | A Navidrome **admin** |
| `--navidrome-password` | `DELUNE_NAVIDROME_PASSWORD` | — | |

| Environment variable | |
|---|---|
| `DELUNE_LOG` | Log filter, e.g. `debug` or `info,delune_soulseek=debug` (default `info`) |
| `DELUNE_COMMIT_FILE` | A file holding the git commit you deployed, shown next to the version. Read each time, so it can change without a restart. The NixOS module sets it |
| `DELUNE_TICKETMASTER_KEY` | A Ticketmaster Discovery API key: turns on concerts near you. Or `DELUNE_TICKETMASTER_KEY_FILE`, a file holding it |
| `DELUNE_LASTFM_KEY` | A Last.fm API key: turns on Last.fm scrobbling (with the next one). Or `DELUNE_LASTFM_KEY_FILE`, a file holding it |
| `DELUNE_LASTFM_SECRET` | That API account's shared secret. Or `DELUNE_LASTFM_SECRET_FILE` |
| `DELUNE_SPOTIFY_CLIENT_ID` | A Spotify app's client id: lets delune find Spotify links for a downloader that only takes those, like SpotiFLAC ([Spotify links](../use/fetch-command.md#spotify-links)). Or `DELUNE_SPOTIFY_CLIENT_ID_FILE` |
| `DELUNE_SPOTIFY_CLIENT_SECRET` | That app's client secret. Or `DELUNE_SPOTIFY_CLIENT_SECRET_FILE` |

Prefer environment variables (or `config.toml`) for passwords: flags end up in shell
history and process listings.

### Last.fm scrobbling

1. Make an API account at <https://www.last.fm/api/account/create>. Leave the
   callback URL empty.
2. Give delune its key and shared secret, preferably as files from your secret store:
   `DELUNE_LASTFM_KEY_FILE=/run/secrets/lastfm-key` and
   `DELUNE_LASTFM_SECRET_FILE=/run/secrets/lastfm-secret`.
3. Restart delune. Each person then taps **Connect** next to Last.fm in their account
   settings and approves delune on last.fm.

Without both values Last.fm stays hidden in the apps. delune scrobbles what Navidrome
says is playing (its "now playing" must be on, as it is by default), so leave
Navidrome's own Last.fm scrobbling off or plays count twice. Each person's Last.fm
session key is kept sealed in the database under `lastfm.secret` in the data folder;
they can also revoke it at <https://www.last.fm/settings/applications>.

## `config.toml`

Written by `delune setup` and by Settings → Connections, in the data folder, readable
only by its owner:

```toml
library_dir = "/srv/music"

[soulseek]
username = "your-name"
password = "…"
port = 2234

[navidrome]
url = "http://127.0.0.1:4533"
username = "delune"
password = "…"
```

Every part is optional. Changing connections in the web app saves this file and
restarts delune in place.

## `delune setup`

| Flag | Environment variable | |
|---|---|---|
| `--data-dir` | `DELUNE_DATA_DIR` | Where the configuration goes (asked for too) |

## `delune-tui`

| Argument / flag | Environment variable | |
|---|---|---|
| `SERVER` | `DELUNE_SERVER` | delune's address, its host, or Navidrome's address |
| `--username` | `DELUNE_USERNAME` | Navidrome username |
| `--password` | `DELUNE_PASSWORD` | Navidrome password (prefer the prompt) |
| `--forget` | | Forget the saved server and session |

## Settings in the web app

Everything else is set in the web app and saved in the database: appearance, naming and
import options, automation, sharing and speed limits, people and permissions, the fetch
command, Bandcamp links, follows and favourites.
