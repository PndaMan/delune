#!/bin/sh
# Update a Docker Compose install of delune, safely:
#
#   1. fetch the new version (pull the image, or pull commits and build in source mode)
#   2. stop delune for a few seconds and back up its data folder (the last 5 are kept)
#   3. start the new version and wait for its health check
#   4. if it isn't healthy within 5 minutes, put the old version and the old data back
#
# With cosign installed, a downloaded image only runs if its signature shows it was
# built by delune's release workflow (https://docs.sigstore.dev/cosign/system_config/installation/).
#
# ./deploy/setup.sh can run this weekly by itself. Safe to run by hand any time;
# two runs never overlap.
#
#   --quiet     only print what changed (for timers)
#   --force     go through the update and restart even when nothing new arrived
#
# For testing the rollback: DELUNE_UPDATE_SKIP_FETCH=1 uses whatever image is
# already tagged locally instead of fetching.

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
QUIET=""
FORCE=""
for arg in "$@"; do
  case "$arg" in
    --quiet) QUIET=1 ;;
    --force) FORCE=1 ;;
    -h | --help) sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $arg (see --help)" >&2; exit 2 ;;
  esac
done

log() { printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*"; }
info() { [ -n "$QUIET" ] || log "$@"; }
die() {
  log "error: $*" >&2
  exit 1
}

[ -f .env ] || die "No .env here. Run ./deploy/setup.sh first."
env_get() { sed -n "s/^$1=//p" .env | tail -n 1 | sed "s/^'\(.*\)'\$/\1/"; }

# Never two at once (a timer firing while someone runs it by hand).
LOCK="$ROOT/.update.lock"
if ! mkdir "$LOCK" 2>/dev/null; then
  # A lock left by a crashed run is stale after 2 hours.
  if [ -n "$(find "$LOCK" -maxdepth 0 -mmin +120 2>/dev/null)" ]; then
    rmdir "$LOCK" && mkdir "$LOCK"
  else
    info "Another update is running; leaving it to finish."
    exit 0
  fi
fi
# Whatever happens, never leave delune stopped: if this script stopped it and exits
# early, start it again on the way out.
STOPPED=""
# shellcheck disable=SC2329 # called by the EXIT trap
finish() {
  if [ -n "$STOPPED" ]; then
    docker compose up -d delune >/dev/null 2>&1 || true
  fi
  rmdir "$LOCK" 2>/dev/null || true
}
trap finish EXIT
trap 'exit 130' INT HUP TERM

TAG=$(env_get DELUNE_IMAGE_TAG)
IMAGE="ghcr.io/pndaman/delune:${TAG:-latest}"
BUILD=$(env_get DELUNE_BUILD)
DATA_DIR=$(env_get DATA_DIR)
DATA_DIR="${DATA_DIR:-./data}"
case "$DATA_DIR" in /*) ;; *) DATA_DIR="$ROOT/${DATA_DIR#./}" ;; esac
BACKUPS="$ROOT/backups"
KEEP=5
# The last version that passed its health check. A tag of its own keeps it from
# becoming an untagged image when a new one takes the main tag.
KNOWN_GOOD="delune-local:known-good"

image_id() { docker image inspect --format '{{.Id}}' "$1" 2>/dev/null || true; }

wait_healthy() {
  container=$(docker compose ps -q delune)
  [ -n "$container" ] || return 1
  tries=0
  while [ $tries -lt 60 ]; do
    status=$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$container" 2>/dev/null || echo gone)
    case "$status" in
      healthy) return 0 ;;
      exited | dead | gone) return 1 ;;
    esac
    sleep 5
    tries=$((tries + 1))
  done
  return 1
}

# ------------------------------------------------------------------ fetch ----

# Installs from before the known-good tag: a healthy delune now is known good.
if [ -z "$(image_id "$KNOWN_GOOD")" ] && [ -n "$(image_id "$IMAGE")" ] && wait_healthy; then
  docker tag "$IMAGE" "$KNOWN_GOOD"
fi
before=$(image_id "$KNOWN_GOOD")
[ -n "$before" ] || before=$(image_id "$IMAGE")
revision=""
if [ -n "${DELUNE_UPDATE_SKIP_FETCH:-}" ]; then
  info "Using the image already here ($IMAGE)."
elif [ "$BUILD" = source ]; then
  if ! git diff --quiet || ! git diff --cached --quiet; then
    die "This checkout has local changes, so it wasn't updated. Commit or stash them, or delete them with git checkout ."
  fi
  revision=$(git rev-parse HEAD)
  git fetch --quiet || die "Couldn't fetch new commits."
  upstream=$(git rev-parse '@{u}' 2>/dev/null) || die "This branch doesn't track a remote branch; check out main."
  if [ "$revision" != "$upstream" ] || [ -z "$before" ] || [ -n "$FORCE" ]; then
    git merge --ff-only --quiet '@{u}' || die "Couldn't fast-forward to the new commits."
    info "Building $(git rev-parse --short HEAD)…"
    docker compose build --quiet delune || {
      git reset --quiet --hard "$revision"
      die "The new version didn't build, so nothing changed."
    }
  fi
else
  docker compose pull --quiet || die "Couldn't download the new images. Nothing changed."
fi
after=$(image_id "$IMAGE")

# A new download must be delune's own release before it runs. Checked by digest, so
# it's the image that was pulled, not whatever the tag points at by now.
SIGNER='^https://github.com/PndaMan/delune/.github/workflows/release.yml@refs/tags/v'
if [ -z "$BUILD" ] && [ -z "${DELUNE_UPDATE_SKIP_FETCH:-}" ] && [ "$before" != "$after" ]; then
  if command -v cosign >/dev/null 2>&1; then
    digest=$(docker image inspect --format '{{range .RepoDigests}}{{println .}}{{end}}' "$IMAGE" | grep -i '^ghcr.io/pndaman/delune@' | head -n 1)
    if [ -z "$digest" ] || ! cosign verify --certificate-identity-regexp "$SIGNER" \
      --certificate-oidc-issuer https://token.actions.githubusercontent.com "$digest" >/dev/null 2>&1; then
      [ -z "$before" ] || docker tag "$before" "$IMAGE"
      die "The downloaded image isn't signed by delune's release workflow, so it wasn't used. Nothing changed."
    fi
    info "Signature checked: built by delune's release workflow."
  else
    info "cosign isn't installed, so the image's signature wasn't checked."
  fi
fi

if [ "$before" = "$after" ] && [ -z "$FORCE" ]; then
  # Navidrome may still have a new image: recreating only touches what changed.
  docker compose up -d --remove-orphans >/dev/null 2>&1 || true
  info "delune is up to date."
  exit 0
fi

# ----------------------------------------------------------------- backup ----

mkdir -p "$BACKUPS"
stamp=$(date '+%Y%m%d-%H%M%S')
backup="$BACKUPS/delune-data-$stamp.tar.gz"
log "Updating delune; backing up its data first."
STOPPED=1
docker compose stop delune >/dev/null 2>&1 || true
# staging/ only holds downloads waiting for review, and can be large; .snapshot is
# the nightly backup's working copy.
if ! tar -czf "$backup" -C "$DATA_DIR" --exclude=./staging --exclude=./.snapshot .; then
  rm -f "$backup"
  die "Couldn't back up $DATA_DIR, so delune wasn't updated."
fi
chmod 600 "$backup"
# Keep the newest few.
# shellcheck disable=SC2012 # our own timestamped names
ls -1t "$BACKUPS"/delune-data-*.tar.gz 2>/dev/null | tail -n +$((KEEP + 1)) | while read -r old; do rm -f "$old"; done

# ------------------------------------------------------------- start ---------

docker compose up -d --remove-orphans >/dev/null || true
STOPPED=""
if wait_healthy; then
  docker tag "$IMAGE" "$KNOWN_GOOD"
  version=$(docker compose exec -T delune delune --version 2>/dev/null | awk '{print $2}' || true)
  log "Updated delune${version:+ to $version}. Backup: $backup"
  docker image prune -f >/dev/null 2>&1 || true
  # The same moment, offsite too (when set up). A failure there doesn't undo the update.
  "$ROOT/deploy/backup.sh" --offsite-only --quiet || log "The offsite copy failed; the nightly backup tries again."
  exit 0
fi

# --------------------------------------------------------------- rollback ----

log "The new version didn't become healthy. Its last lines:"
docker compose logs --tail 30 delune 2>&1 | sed 's/^/    /' || true
[ -n "$(image_id "$KNOWN_GOOD")" ] || die "There's no earlier version to go back to."

STOPPED=1
docker compose stop delune >/dev/null 2>&1 || true
# Put the data back as it was (the new version may have changed the database),
# leaving downloads waiting for review where they are.
find "$DATA_DIR" -mindepth 1 -maxdepth 1 ! -name staging ! -name .snapshot -exec rm -rf {} +
tar -xzf "$backup" -C "$DATA_DIR" || die "Couldn't restore $backup into $DATA_DIR. Restore it by hand."
docker tag "$KNOWN_GOOD" "$IMAGE"
[ -z "$revision" ] || git reset --quiet --hard "$revision"
docker compose up -d delune >/dev/null || true
STOPPED=""
if wait_healthy; then
  die "Rolled back to the previous version, which is running again. The update will be tried next time."
fi
die "Rolled back, but delune still isn't healthy. See: docker compose logs delune"
