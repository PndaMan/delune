# Other sources (outside downloader)

delune doesn't download from streaming services: that means getting around copy
protection and their terms. Instead, an admin can give delune a downloader they trust,
and delune hands it a link. Whatever it fetches goes through the same
[review](review.md) as everything else.

Settings → Other sources → **Use my own downloader**, then pick a **Mode**. Changing
it, and the **Test** button, need the permission to manage settings. It's switched off
when delune runs in open mode.

## Command

delune runs a program on the server.

- **Program**: for example `yt-dlp`, found on delune's `PATH`, or a full path.
- **Arguments**: one per line. `{url}` is replaced with the link and `{output}` with
  the folder to write into; both are required.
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

The program is started directly, not through a shell, and only `{url}` and `{output}`
are substituted, so a link can't become a command. It runs as the delune service, with
an hour's limit, and can be stopped from Downloads. delune reviews what's in the
folder when the program exits.

## Webhook

delune POSTs the link to a downloader that runs as its own service.

- **Address**: `https://…`. Plain `http://` is allowed only to this machine or the
  local network (loopback, `10/8`, `172.16/12`, `192.168/16`, `100.64/10`, `fc00::/7`).
  Link-local and cloud-metadata addresses are always refused, whatever a name
  resolves to, and redirects aren't followed.
- **Secret**: optional. Sent as `Authorization: Bearer <secret>`, and the key for
  signing callbacks. It's never shown again once saved; leave the field empty to keep
  it.

For each link delune sends:

```json
{
  "url": "https://example.com/some/album",
  "output": "/var/lib/delune/staging/18c2f0a1b2c30001",
  "job_id": "18c2f0a1b2c30001",
  "callback": "https://delune.example.com/api/v1/external/callback/18c2f0a1b2c30001/<token>"
}
```

Answer with any `2xx` straight away, write the files into `output` (the downloader
needs to see delune's data folder), then report back by POSTing to `callback`:

```http
POST /api/v1/external/callback/<job_id>/<token>
Content-Type: application/json
X-Delune-Signature: sha256=<hex HMAC-SHA256 of the exact body>

{"ok": true}
```

or `{"ok": false, "error": "what went wrong"}`. The HMAC key is the secret, or the
callback's token when no secret is set. delune then reviews what's in `output`.

- The callback address works once, and lapses when the job does (an hour, or when
  it's stopped). A stale or unknown token, or a bad signature, gets `401`.
- Bodies over 16 KiB get `413`.
- The callback's host is delune's public address (Settings → Server), or the address
  the fetch was started from.

**Test** POSTs `{"test": true}` with the bearer secret and shows the status and how
long it took, such as `200 in 84 ms`.

Once it's set up, pasting a link delune can't search for offers **Fetch with …**.
