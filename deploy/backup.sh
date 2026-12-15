#!/bin/sh
# Back up a Docker Compose install of delune while it runs:
#
#   1. a consistent copy of its data (database, settings, profile pictures)
#   2. kept here as backups/delune-nightly-<date>.tar.gz (the last 7)
#   3. sent offsite with restic, when backup.env names a repository
#
# ./deploy/setup.sh runs this every night. Safe to run by hand any time.
#
#   --offsite-only   skip the local copy (deploy/update.sh just made one)
#   --quiet          only print problems (for timers)
#
# Restore a local backup: stop delune, empty data/ (keep data/staging), then
#   tar -xzf backups/delune-nightly-<date>.tar.gz -C data
# From offsite: docker compose --profile offsite run --rm offsite restic restore latest --target /restore
# (see the docs: Install > Docker > Backups).

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
OFFSITE_ONLY=""
QUIET=""
for arg in "$@"; do
  case "$arg" in
    --offsite-only) OFFSITE_ONLY=1 ;;
    --quiet) QUIET=1 ;;
    -h | --help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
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
DATA_DIR=$(env_get DATA_DIR)
DATA_DIR="${DATA_DIR:-./data}"
case "$DATA_DIR" in /*) ;; *) DATA_DIR="$ROOT/${DATA_DIR#./}" ;; esac
BACKUPS="$ROOT/backups"
KEEP=7
OFFSITE=""
if [ -f backup.env ] && grep -q '^RESTIC_REPOSITORY=' backup.env; then OFFSITE=1; fi
[ -n "$OFFSITE" ] || [ -z "$OFFSITE_ONLY" ] || exit 0

# An update stops delune and backs up by itself; don't race it. (update.sh calls
# this with --offsite-only while it holds the lock.)
if [ -z "$OFFSITE_ONLY" ] && [ -d "$ROOT/.update.lock" ]; then
  info "An update is running and makes its own backup; skipping this one."
  exit 0
fi

# Inside the container, so the copy is consistent while delune keeps running.
docker compose exec -T delune delune snapshot /data/.snapshot >/dev/null ||
  die "Couldn't copy delune's data. Is it running? (docker compose ps)"

if [ -z "$OFFSITE_ONLY" ]; then
  mkdir -p "$BACKUPS"
  backup="$BACKUPS/delune-nightly-$(date '+%Y%m%d-%H%M%S').tar.gz"
  (umask 077 && tar -czf "$backup" -C "$DATA_DIR/.snapshot" .) || {
    rm -f "$backup"
    die "Couldn't write $backup."
  }
  # shellcheck disable=SC2012 # our own timestamped names
  ls -1t "$BACKUPS"/delune-nightly-*.tar.gz 2>/dev/null | tail -n +$((KEEP + 1)) | while read -r old; do rm -f "$old"; done
  info "Backed up to $backup"
fi

if [ -n "$OFFSITE" ]; then
  mkdir -p "$BACKUPS"
  if docker compose --profile offsite run --rm --no-deps offsite >/dev/null 2>"$BACKUPS/offsite.log"; then
    info "Sent offsite."
  else
    tail -n 20 "$BACKUPS/offsite.log" >&2
    die "The offsite backup failed (above; also in backups/offsite.log)."
  fi
fi
