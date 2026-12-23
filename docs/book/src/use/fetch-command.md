# Other sources (outside downloader)

delune doesn't download from streaming services: that means getting around copy
protection and their terms. Instead, an admin can give delune a downloader they trust,
and delune hands it a link. Whatever it fetches goes through the same
[review](review.md) as everything else.

Settings → Other sources → **Use my own downloader**, then pick a **Mode**. Changing
it, and the **Test** button, need the permission to manage settings. It's switched off
when delune runs in open mode.

**Name** is what the apps call it, as in **Fetch with …**. Left empty, it's the
program's file name (never its full path) or the webhook's host.

## Command

delune runs a program on the server.

- **Program**: for example `yt-dlp`, found on delune's `PATH`, or a full path.
- **Arguments**: one per line. `{url}` is replaced with the link and `{output}` with
  the folder to write into; both are required. The album's details can go in too
  (see [Placeholders](#placeholders)).
- **Check with**: arguments for **Test**, such as `--version`. Left empty, Test only
  looks for the program.

```text
-x
--audio-format
flac
-o
{output}/%(title)s.%(ext)s
{url}
```

The program is started directly, not through a shell, and only the placeholders below
are substituted, in one pass, each value staying inside the argument it was written
in, so a link or an album title can't become a command or another argument. It runs
as the delune service, with an hour's limit, and can be stopped from Downloads. delune
reviews what's in the folder when the program exits.

When it exits 0 without leaving any files, delune first tries the next link it has
for `{url}` (the [Spotify link](#spotify-links), when it found one), then says so once,
in plain words: `yt-dlp couldn't find this song.` when its last line says it found
nothing (`No tracks found`, `No results`, `not found`), otherwise `yt-dlp didn't get
anything.` The last line itself is kept on the download as it was printed. A program
that stops with an error says so with its exit code and last line, such as `yt-dlp
stopped (exit 1). Last line: ERROR: Unsupported URL`. Each run is logged once at info
level, with the program, its arguments (credentials and web addresses past their host
hidden), the exit status and the folder.

### Placeholders

| Placeholder     | Value                                         |
| --------------- | --------------------------------------------- |
| `{url}`         | The link                                      |
| `{output}`      | The folder to write into                      |
| `{kind}`        | `album`, or `track` for one song              |
| `{artist}`      | The album's artist                            |
| `{album}`       | The album's title                             |
| `{track}`       | The song's title, for one song                |
| `{title}`       | The song's title for one song, else the album's |
| `{deezer_url}`  | `https://www.deezer.com/album/<id>`, or `https://www.deezer.com/track/<id>` for one song |
| `{deezer_id}`   | The album's Deezer id                         |
| `{spotify_url}` | Its [Spotify link](#spotify-links), `https://open.spotify.com/album/<id>` or `/track/<id>` |
| `{upc}`         | Its barcode                                   |
| `{isrc}`        | The song's ISRC, for one song                 |
| `{isrcs}`       | Its tracks' ISRCs, comma-separated (the song's own for one song) |
| `{track_count}` | How many tracks it has (1 for one song)       |

Anything delune doesn't know is empty. Other text in braces is left as written. For a
link pasted into Search only `{url}`, `{output}`, `{album}` and `{artist}` are known;
a [fallback](#use-as-fallback) knows them all.

### Spotify links

Some downloaders only take Spotify links. [SpotiFLAC](https://pypi.org/project/SpotiFLAC/)
refuses anything but `open.spotify.com` and `spotify:` links, then exits 0 saying
`No tracks found to download.`. delune can find an album's or a song's Spotify link
from Deezer's barcode (UPC) or ISRC, or else from its exact title and artist, with
Spotify's Web API. That needs an app's keys: create one at
[developer.spotify.com](https://developer.spotify.com/dashboard) (no redirect or
sign-in is used) and set `DELUNE_SPOTIFY_CLIENT_ID` and `DELUNE_SPOTIFY_CLIENT_SECRET`
(or their `_FILE` variants) where delune runs. Without them delune never asks Spotify.

- A downloader called SpotiFLAC (its **Name**, or its program's file name) gets the
  Spotify link as `{url}`, and isn't run when there's none: the download says
  `SpotiFLAC needs a Spotify link, …`.
- Any other downloader gets Deezer's link as `{url}` first, and the Spotify link only
  if that left nothing. `{spotify_url}` is always the Spotify link (empty if none).
- A link someone pasted is handed over as it is.
- Lookups give up after 8 seconds, are kept a quarter of a second apart, and are
  remembered (a week when found, an hour when not). They send nothing but the code or
  the names being looked for, with a plain `delune/<version>` User-Agent.

For SpotiFLAC, `{url}` and `{output}` on two lines are enough.

## Webhook

delune POSTs the link to a downloader that runs as its own service.

- **Address**: `https://…`. Plain `http://` is allowed only to this machine or the
  local network (loopback, `10/8`, `172.16/12`, `192.168/16`, `100.64/10`, `fc00::/7`).
  Link-local and cloud-metadata addresses are always refused, whatever a name
  resolves to, and redirects aren't followed.
- **Secret**: optional. Sent as `Authorization: Bearer <secret>`, and the key for
  signing callbacks. It's never shown again once saved; leave the field empty to keep
  it.

For each link delune sends the same details as the [placeholders](#placeholders),
`null` (or `[]`) when unknown:

```json
{
  "url": "https://www.deezer.com/album/302127",
  "output": "/var/lib/delune/staging/18c2f0a1b2c30001",
  "job_id": "18c2f0a1b2c30001",
  "callback": "https://delune.example.com/api/v1/external/callback/18c2f0a1b2c30001/<token>",
  "artist": "Daft Punk",
  "album": "Discovery",
  "deezer_url": "https://www.deezer.com/album/302127",
  "deezer_id": 302127,
  "spotify_url": "https://open.spotify.com/album/2noRn2Aes5aoNVsU6iWThc",
  "upc": "724384960650",
  "isrcs": ["GBDUW0000053", "GBDUW0000054"],
  "track_count": 14
}
```

Answer with any `2xx` straight away, write the files into `output` (the downloader
needs to see delune's data folder), then report back by POSTing to `callback`:

```http
POST /api/v1/external/callback/<job_id>/<token>
Content-Type: application/x-www-form-urlencoded
X-Delune-Signature: sha256=<hex HMAC-SHA256 of the exact body>

status=ok
```

or `status=failed&error=what+went+wrong`. The HMAC key is the secret, or the
callback's token when no secret is set. delune then reviews what's in `output`.

The token and signature are checked before the body is read, and the body is parsed by
hand, not by a general deserializer. It must be exactly that form: `status` is `ok` or
`failed`; `error` is optional, only with `failed`, percent-encoded (`+` for a space)
and at most 300 characters. Any other key, a key twice, or anything else gets `400`.

- The callback address works once, and lapses when the job does (an hour, or when
  it's stopped). A stale or unknown token, or a bad signature, gets `401`.
- Bodies over 16 KiB get `413`.
- The callback's host is delune's public address (Settings → Server), or the address
  the fetch was started from.

**Test** POSTs `{"test": true}` with the bearer secret and shows the status and how
long it took, such as `200 in 84 ms`.

Once it's set up, pasting a link delune can't search for offers **Fetch with …**.
So does a song on an album's page (hold it) and on the song's own page: the downloader
gets the song's link, `https://www.deezer.com/track/<id>`, with `{kind}` set to `track`,
never the album's.

When a fetch doesn't get anything, the hunt says so plainly (`tool couldn't find this
album.`), or what the downloader printed last when that says something else
(`tool: Rate limited`), or how it failed (`tool stopped (exit 1).`, not
installed, timed out); **Not found with …** only when it said nothing. A hunt whose
fetch missed can be fetched again by hand (**Fetch with …**, on the album, the hunt or
the playlist's Missing screen), within the daily limit.

## Use as fallback

With **Use as fallback** on, a Get best copy hunt that ends without a
usable copy on Soulseek hands the album to the downloader on its own, with `{url}`
set to the album's Deezer link and the other details filled in. The hunt and the
release show **Fetching with …**, then the result.

- Off by default; only people who manage settings can switch it on or change it.
- On its own at most once per hunt (never again after a fetch by hand either), and
  **A day** times a day across everyone, by hand or not (5 unless set, at most 50). A
  refused fetch is noted on the hunt and not tried again; the hunt keeps watching
  Soulseek. The requester's own download limit applies too.
- Only for albums delune found on Deezer, and not in open mode.
- What it fetches always waits in Review, never imports itself, and is checked like
  any other copy. When it doesn't hold exactly the album's tracks (`Got 9 of 12
  tracks`), that's flagged and blocks the import until someone accepts it.
