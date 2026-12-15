# Docker and Compose

## The guided way

```sh
git clone https://github.com/PndaMan/delune && cd delune
./deploy/setup.sh
```

The setup script needs Docker with Compose 2.24 or newer. It asks for:

1. **Your music folder.** delune and Navidrome run as the folder's owner, so imported
   files belong to you. A folder owned by root is offered a `chown` first.
2. **Navidrome.** If you already run it, give its address and an admin account;
   the script signs in to check them (with a salted token, so the password never
   appears in a URL). `localhost` becomes `host.docker.internal`, which is how the
   container reaches your machine. If you don't run Navidrome, the script adds one
   alongside delune and creates its `admin` account with a random password, which
   it shows you at the end.
3. **A Soulseek account** (optional: you can add it later in the web UI).

It writes your answers to `.env` (readable only by you), downloads the image or,
until there's a published release, builds it from the checkout (10–20 minutes the
first time), starts everything, and waits for delune's health check. Run it again any
time: your earlier answers are the defaults.

Without questions, for scripts:

```sh
DELUNE_SETUP_YES=1 MUSIC_DIR=/srv/music NAVIDROME=bundled AUTO_UPDATE=1 ./deploy/setup.sh
```

`NAVIDROME` is `bundled`, `none`, or your Navidrome's address (with
`DELUNE_NAVIDROME_USERNAME` and `DELUNE_NAVIDROME_PASSWORD`).

## What keeps it running

| | |
|---|---|
| Restarts | `restart: unless-stopped`: back after crashes and reboots. |
| Health | `delune healthcheck` asks the server itself every 30 seconds; `docker compose ps` shows it. |
| Logs | Rotated at 10 MB, three files per container. |
| Soulseek | Reconnects with backoff after drops; if another client signs in with the account, delune takes it back later. A wrong password stops it, with the reason in Settings. |
| Navidrome | Reached over plain HTTP per request, so a Navidrome restart needs nothing from delune. |
| Data | `./data`: settings, the database, sessions, staged downloads. |
| Startup checks | A missing or read-only data or music folder stops delune with a message saying what to fix. |

## Updates

```sh
./deploy/update.sh
```

It downloads the new image (or, for builds from the checkout, pulls new commits and
builds), stops delune for a few seconds to back up `./data` (without `staging/`) to
`./backups` (the last five are kept), starts the new version and waits up to five
minutes for its health check. If it doesn't become healthy, the old image and the old
data go back, delune is started again, and the script says so. Two runs never overlap.

The setup script offers to run it weekly (a systemd timer if it can install one, cron
otherwise). Its log is `deploy/update.log`. To turn it off:
`sudo systemctl disable --now delune-update.timer`, or remove the line from `crontab -e`.

## By hand

```sh
cp .env.example .env     # MUSIC_DIR, PUID/PGID; the rest is optional
docker compose up -d
```

## Reaching Navidrome from the container

`localhost` inside the container is the container, not your host. Point
`DELUNE_NAVIDROME_URL` at something the container can reach:

- the bundled Navidrome, or another container on the same Compose network: `http://navidrome:4533`;
- a service on the host: `http://host.docker.internal:4533` (the Compose file maps it);
- your reverse proxy's public name.

If Navidrome only listens on `127.0.0.1` on the host, the container can't reach it at
all. Let it listen on the bridge too, and keep the port closed to your LAN with the
firewall.

## Through a VPN

`compose.yaml` has a commented-out [gluetun](https://github.com/qdm12/gluetun) service.
See [Through a VPN](../connect/vpn.md).

## NAS shares

Mount the share on the host, then bind it in. If it's mounted on demand (autofs,
systemd automount), use `:rslave` so the container sees it once it appears: set
`MUSIC_DIR` and edit the volume line to `${MUSIC_DIR}:/music:rslave`.
