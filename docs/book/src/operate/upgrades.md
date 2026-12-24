# Upgrades and backups

## Upgrading

| Installed with | Upgrade with |
|---|---|
| Install script | Run it again. It skips a version that's already installed and restarts your user service. |
| NixOS | `nix flake lock --update-input delune`, then `nixos-rebuild switch` |
| Docker Compose | `./deploy/update.sh` (backs up, updates, rolls back if unhealthy; [details](../install/docker.md#updates)) |
| Arch / Homebrew | your package manager |
| Source | `git pull`, rebuild the web app and the binaries, restart |

The database upgrades itself on start. Downloads in progress pick up where they left
off; a fetch (command or Bandcamp) that was running is marked failed, to be fetched
again.

## Backups

Docker installs back themselves up: see [Docker: Backups](../install/docker.md#backups).

Elsewhere, back up the [data folder](../reference/data-folder.md). `delune snapshot
<folder>` writes a consistent copy of everything worth keeping while delune runs, for
restic, borg or similar to pick up:

```sh
delune snapshot /var/lib/delune/.snapshot   # DELUNE_DATA_DIR says where the data is
```

It only ever replaces an earlier snapshot in that folder.

Your music is in Navidrome's folder, not delune's, and your listening history is in
Navidrome's database.

## Logs

| | |
|---|---|
| systemd (user) | `journalctl --user -u delune -f` |
| systemd (system) | `journalctl -u delune -f` |
| NixOS container mode | `podman logs -f delune` |
| Docker | `docker compose logs -f delune` |

`DELUNE_LOG=debug` (or `info,delune_soulseek=debug`) shows more.

## Health

`delune doctor` checks an install from the outside, server running or not, and exits
1 if something needs fixing. `delune doctor --bundle report.txt` also saves a report to
attach to a bug, with passwords and tokens left out.

Under systemd, delune runs as `Type=notify` with `WatchdogSec=120`: if it stops
responding, systemd restarts it. Elsewhere it exits by itself after two minutes stuck,
for Docker or your service manager to restart.

`GET /api/v1/health` answers without sign-in:

```sh
curl -s http://127.0.0.1:7474/api/v1/health
# {"name":"delune","version":"0.1.0","commit":"564744c5af0c37d1258c48e2e49f4a2c22b7ab6d","status":"ok"}
```

`commit` is what the server was deployed from. The NixOS module fills it in; elsewhere
it's null, unless `DELUNE_COMMIT_FILE` names a file holding the commit.
