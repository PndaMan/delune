#!/bin/sh
# delune with Docker Compose, set up in one go.
#
#   git clone https://github.com/PndaMan/delune && cd delune && ./deploy/setup.sh
#
# Asks for your music folder, Navidrome (yours, or a new one alongside delune) and a
# Soulseek account, checks each answer, writes .env, starts delune, waits until it's
# healthy, and offers to keep it up to date by itself. Run it again any time: your
# earlier answers are the defaults.
#
# Without questions (scripts, CI): DELUNE_SETUP_YES=1 plus the answers as variables:
#   MUSIC_DIR                 your music folder (required)
#   NAVIDROME                 "bundled" (run one here), "none", or Navidrome's address
#   DELUNE_NAVIDROME_USERNAME / DELUNE_NAVIDROME_PASSWORD   for your own Navidrome
#   DELUNE_SLSK_USERNAME / DELUNE_SLSK_PASSWORD             optional
#   AUTO_UPDATE               1 to install the weekly update timer
#   DELUNE_BUILD              "source" to build the image here instead of pulling it

set -eu

DOCS="https://pndaman.github.io/delune"
ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
ENV_FILE="$ROOT/.env"
YES="${DELUNE_SETUP_YES:-}"

# ---------------------------------------------------------------- output -----

if [ -t 2 ] && [ -z "${NO_COLOR:-}" ] && [ "${TERM:-}" != "dumb" ]; then
  ACCENT=$(printf '\033[38;2;174;184;255m')
  GREEN=$(printf '\033[38;2;111;211;155m')
  RED=$(printf '\033[38;2;255;122;133m')
  YELLOW=$(printf '\033[38;2;242;193;107m')
  MUTED=$(printf '\033[38;2;139;145;168m')
  BOLD=$(printf '\033[1m')
  RESET=$(printf '\033[0m')
else
  ACCENT="" GREEN="" RED="" YELLOW="" MUTED="" BOLD="" RESET=""
fi

say() { printf '%s\n' "$*" >&2; }
step() { printf '  %s✓%s %s\n' "$GREEN" "$RESET" "$*" >&2; }
note() { printf '    %s%s%s\n' "$MUTED" "$*" "$RESET" >&2; }
warn() { printf '  %s!%s %s\n' "$YELLOW" "$RESET" "$*" >&2; }
die() {
  printf '  %s✗%s %s\n' "$RED" "$RESET" "$*" >&2
  exit 1
}

has() { command -v "$1" >/dev/null 2>&1; }
interactive() { [ -z "$YES" ] && (: </dev/tty) 2>/dev/null; }

# ask VAR "Question" "default"
ask() {
  if interactive; then
    if [ -n "$3" ]; then
      printf '  %s?%s %s %s[%s]%s ' "$ACCENT" "$RESET" "$2" "$MUTED" "$3" "$RESET" >&2
    else
      printf '  %s?%s %s ' "$ACCENT" "$RESET" "$2" >&2
    fi
    read -r answer </dev/tty || answer=""
    [ -n "$answer" ] || answer="$3"
  else
    answer="$3"
  fi
  eval "$1=\$answer"
}

# ask_secret VAR "Question" — keeps the existing value when left empty.
ask_secret() {
  if interactive; then
    printf '  %s?%s %s ' "$ACCENT" "$RESET" "$2" >&2
    stty -echo </dev/tty 2>/dev/null || true
    read -r answer </dev/tty || answer=""
    stty echo </dev/tty 2>/dev/null || true
    printf '\n' >&2
    if [ -n "$answer" ]; then eval "$1=\$answer"; fi
  fi
  return 0
}

confirm() {
  # confirm "Question" default(y|n)
  if ! interactive; then [ "$2" = y ]; return; fi
  if [ "$2" = y ]; then hint="Y/n"; else hint="y/N"; fi
  printf '  %s?%s %s [%s] ' "$ACCENT" "$RESET" "$1" "$hint" >&2
  read -r answer </dev/tty || answer=""
  [ -n "$answer" ] || answer="$2"
  case "$answer" in y | Y | yes | Yes | YES) return 0 ;; *) return 1 ;; esac
}

# Read a value from .env without sourcing it (it may hold anything).
env_get() {
  [ -f "$ENV_FILE" ] || return 0
  sed -n "s/^$1=//p" "$ENV_FILE" | tail -n 1 | sed "s/^'\(.*\)'\$/\1/"
}

random_secret() {
  if has openssl; then
    openssl rand -hex 16
  else
    od -An -N16 -tx1 /dev/urandom | tr -d ' \n'
  fi
}

md5_of() {
  if has md5sum; then
    printf '%s' "$1" | md5sum | cut -d' ' -f1
  elif has md5; then
    printf '%s' "$1" | md5 -q
  else
    printf '%s' "$1" | openssl dgst -md5 | sed 's/.*= //'
  fi
}

# ------------------------------------------------------------- docker -----

say ""
say "  ${ACCENT}☾${RESET} ${BOLD}delune${RESET}  ${MUTED}setting up with Docker${RESET}"
say ""

has docker || die "Docker isn't installed. Get it from https://docs.docker.com/engine/install/ and run this again."
docker info >/dev/null 2>&1 ||
  die "Docker is installed but this user can't use it. Start Docker, or add yourself to the docker group (sudo usermod -aG docker \$USER, then log in again)."
compose_version=$(docker compose version --short 2>/dev/null || true)
[ -n "$compose_version" ] ||
  die "Docker Compose v2 is missing. Install the docker-compose-plugin package and run this again."
case "$compose_version" in
  1.* | 2.[0-9].* | 2.1[0-9].* | 2.2[0-3].*)
    die "Docker Compose $compose_version is too old (2.24 or newer is needed). Update Docker and run this again."
    ;;
esac
step "Docker and Compose $compose_version"

if [ -f "$ENV_FILE" ]; then
  step "Found your earlier answers in .env; press Enter to keep them"
fi

# ------------------------------------------------------------ music folder ---

MUSIC_DIR="${MUSIC_DIR:-$(env_get MUSIC_DIR)}"
[ -n "$MUSIC_DIR" ] || [ -n "$YES" ] || MUSIC_DIR="$HOME/Music"
while :; do
  ask MUSIC_DIR "Your music folder (the one Navidrome scans)?" "$MUSIC_DIR"
  [ -n "$MUSIC_DIR" ] || die "MUSIC_DIR is needed: the folder imports go into."
  case "$MUSIC_DIR" in
    "~"*) MUSIC_DIR="$HOME${MUSIC_DIR#\~}" ;;
    /*) ;;
    *) MUSIC_DIR="$ROOT/$MUSIC_DIR" ;;
  esac
  if [ ! -d "$MUSIC_DIR" ]; then
    if confirm "$MUSIC_DIR doesn't exist. Create it?" y; then
      mkdir -p "$MUSIC_DIR" || die "Couldn't create $MUSIC_DIR."
    elif interactive; then
      continue
    else
      die "$MUSIC_DIR doesn't exist."
    fi
  fi
  break
done

# delune and Navidrome run as the folder's owner, so imported files are yours.
PUID=$(stat -c %u "$MUSIC_DIR" 2>/dev/null || stat -f %u "$MUSIC_DIR")
PGID=$(stat -c %g "$MUSIC_DIR" 2>/dev/null || stat -f %g "$MUSIC_DIR")
if [ "$PUID" = 0 ]; then
  warn "$MUSIC_DIR belongs to root, and delune won't run as root."
  if [ "$(id -u)" != 0 ] && confirm "Make it yours ($(id -un)) with sudo chown?" y; then
    sudo chown -R "$(id -u):$(id -g)" "$MUSIC_DIR" || die "Couldn't change the owner of $MUSIC_DIR."
    PUID=$(id -u) PGID=$(id -g)
  else
    die "Give $MUSIC_DIR an owner other than root (chown -R <you> \"$MUSIC_DIR\"), then run this again."
  fi
fi
step "Music folder: $MUSIC_DIR (files written as uid $PUID)"

# ---------------------------------------------------------------- navidrome --

NAVIDROME="${NAVIDROME:-}"
NAVIDROME_URL="$(env_get DELUNE_NAVIDROME_URL)"
NAVIDROME_USER="${DELUNE_NAVIDROME_USERNAME:-$(env_get DELUNE_NAVIDROME_USERNAME)}"
NAVIDROME_PASS="${DELUNE_NAVIDROME_PASSWORD:-$(env_get DELUNE_NAVIDROME_PASSWORD)}"
NAVIDROME_ADMIN_PASSWORD="$(env_get NAVIDROME_ADMIN_PASSWORD)"
PROFILES=""

if [ -z "$NAVIDROME" ]; then
  if [ "$NAVIDROME_URL" = "http://navidrome:4533" ]; then
    NAVIDROME=bundled
  elif [ -n "$NAVIDROME_URL" ]; then
    NAVIDROME="$NAVIDROME_URL"
  elif interactive; then
    if confirm "Do you already run Navidrome?" n; then
      NAVIDROME=own
    else
      NAVIDROME=bundled
    fi
  else
    NAVIDROME=none
  fi
fi

# Reach a Navidrome on this machine from inside the container.
container_url() {
  printf '%s' "$1" | sed -e 's#://localhost\([:/]\|$\)#://host.docker.internal\1#' \
    -e 's#://127\.0\.0\.1\([:/]\|$\)#://host.docker.internal\1#'
}

# The same address, as this machine (not the container) sees it.
host_url() {
  printf '%s' "$1" | sed 's#://host\.docker\.internal#://localhost#'
}

check_navidrome() {
  # Subsonic ping with a salted token, so the password never appears in a URL.
  salt=$(random_secret | cut -c1-12)
  token=$(md5_of "$3$salt")
  reply=$(curl -fsS --max-time 10 "$(host_url "$1")/rest/ping.view?u=$(printf '%s' "$2" | sed 's/ /%20/g')&t=$token&s=$salt&v=1.16.1&c=delune-setup&f=json" 2>/dev/null) || return 2
  case "$reply" in
    *'"status":"ok"'*) return 0 ;;
    *) return 1 ;;
  esac
}

case "$NAVIDROME" in
  none)
    NAVIDROME_URL="" NAVIDROME_USER="" NAVIDROME_PASS=""
    note "No Navidrome: delune runs in open mode (anyone who can reach it is an admin)."
    note "Add one later by running this again."
    ;;
  bundled)
    PROFILES=navidrome
    NAVIDROME_URL="http://navidrome:4533"
    NAVIDROME_USER="admin"
    [ -n "$NAVIDROME_ADMIN_PASSWORD" ] || NAVIDROME_ADMIN_PASSWORD=$(random_secret)
    NAVIDROME_PASS="$NAVIDROME_ADMIN_PASSWORD"
    step "Navidrome will run alongside delune on port ${NAVIDROME_PORT:-4533}"
    ;;
  *)
    [ "$NAVIDROME" = own ] || NAVIDROME_URL="$NAVIDROME"
    [ -n "$NAVIDROME_URL" ] || NAVIDROME_URL="http://localhost:4533"
    while :; do
      ask NAVIDROME_URL "Navidrome's address?" "$(host_url "$NAVIDROME_URL")"
      NAVIDROME_URL="${NAVIDROME_URL%/}"
      case "$NAVIDROME_URL" in http://* | https://*) ;; *) NAVIDROME_URL="http://$NAVIDROME_URL" ;; esac
      ask NAVIDROME_USER "A Navidrome admin username?" "$NAVIDROME_USER"
      if interactive; then
        if [ -n "$NAVIDROME_PASS" ]; then
          ask_secret NAVIDROME_PASS "Its password? (Enter keeps the saved one)"
        else
          ask_secret NAVIDROME_PASS "Its password?"
        fi
      fi
      if ! has curl; then
        warn "curl isn't installed, so the Navidrome account wasn't checked."
        break
      fi
      if check_navidrome "$NAVIDROME_URL" "$NAVIDROME_USER" "$NAVIDROME_PASS"; then
        step "Signed in to Navidrome at $NAVIDROME_URL"
        break
      else
        status=$?
      fi
      if [ "$status" = 2 ]; then
        warn "Couldn't reach Navidrome at $(host_url "$NAVIDROME_URL")."
      else
        warn "Navidrome didn't accept that username and password."
      fi
      interactive || die "Fix the Navidrome address or account and run this again."
      confirm "Try again?" y || die "Nothing was changed."
    done
    NAVIDROME_URL=$(container_url "$NAVIDROME_URL")
    ;;
esac

# ---------------------------------------------------------------- soulseek ---

SLSK_USER="${DELUNE_SLSK_USERNAME:-$(env_get DELUNE_SLSK_USERNAME)}"
SLSK_PASS="${DELUNE_SLSK_PASSWORD:-$(env_get DELUNE_SLSK_PASSWORD)}"
if interactive; then
  ask SLSK_USER "Soulseek username? (a new one is registered on first login; Enter to skip)" "$SLSK_USER"
  if [ -n "$SLSK_USER" ]; then
    if [ -n "$SLSK_PASS" ]; then
      ask_secret SLSK_PASS "Soulseek password? (Enter keeps the saved one)"
    else
      ask_secret SLSK_PASS "Soulseek password?"
    fi
    [ -n "$SLSK_PASS" ] || die "A Soulseek account needs a password."
  fi
fi
if [ -n "$SLSK_USER" ]; then
  step "Soulseek account: $SLSK_USER"
else
  SLSK_PASS=""
  note "No Soulseek account yet: add one in the web UI (Settings) or by running this again."
fi

# ------------------------------------------------------------------- .env ----

BUILD="${DELUNE_BUILD:-$(env_get DELUNE_BUILD)}"
IMAGE_TAG="${DELUNE_IMAGE_TAG:-$(env_get DELUNE_IMAGE_TAG)}"
DELUNE_PORT="${DELUNE_PORT:-$(env_get DELUNE_PORT)}"

quote() { printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"; }

old_umask=$(umask)
umask 077
{
  echo "# Written by deploy/setup.sh. Run it again to change answers, or edit by hand."
  echo "MUSIC_DIR=$(quote "$MUSIC_DIR")"
  echo "PUID=$PUID"
  echo "PGID=$PGID"
  [ -z "$PROFILES" ] || echo "COMPOSE_PROFILES=$PROFILES"
  [ -z "$NAVIDROME_ADMIN_PASSWORD" ] || [ -z "$PROFILES" ] || echo "NAVIDROME_ADMIN_PASSWORD=$(quote "$NAVIDROME_ADMIN_PASSWORD")"
  if [ -n "$NAVIDROME_URL" ]; then
    echo "DELUNE_NAVIDROME_URL=$(quote "$NAVIDROME_URL")"
    echo "DELUNE_NAVIDROME_USERNAME=$(quote "$NAVIDROME_USER")"
    echo "DELUNE_NAVIDROME_PASSWORD=$(quote "$NAVIDROME_PASS")"
  fi
  if [ -n "$SLSK_USER" ]; then
    echo "DELUNE_SLSK_USERNAME=$(quote "$SLSK_USER")"
    echo "DELUNE_SLSK_PASSWORD=$(quote "$SLSK_PASS")"
  fi
  [ -z "$DELUNE_PORT" ] || echo "DELUNE_PORT=$DELUNE_PORT"
  [ -z "$IMAGE_TAG" ] || echo "DELUNE_IMAGE_TAG=$IMAGE_TAG"
  [ -z "$BUILD" ] || echo "DELUNE_BUILD=$BUILD"
} >"$ENV_FILE.new"
mv -f "$ENV_FILE.new" "$ENV_FILE"
umask "$old_umask"
step "Saved your answers in .env (readable only by you)"

mkdir -p "$ROOT/data"
[ -z "$PROFILES" ] || mkdir -p "$ROOT/navidrome-data"
for dir in "$ROOT/data" "$ROOT/navidrome-data"; do
  [ -d "$dir" ] || continue
  owner=$(stat -c %u "$dir" 2>/dev/null || stat -f %u "$dir")
  if [ "$owner" != "$PUID" ]; then
    if [ "$(id -u)" = "$PUID" ] || [ "$(id -u)" = 0 ]; then
      chown -R "$PUID:$PGID" "$dir"
    else
      sudo chown -R "$PUID:$PGID" "$dir" || die "$dir must belong to uid $PUID (sudo chown -R $PUID:$PGID $dir)."
    fi
  fi
done

docker compose config --quiet || die "The Compose file didn't accept these settings (see above)."

# ------------------------------------------------------------- get + start ---

if [ "$BUILD" = source ]; then
  note "Building delune from this checkout. The first build takes 10–20 minutes."
  docker compose build delune || die "The build failed (see above)."
elif docker compose pull --quiet delune 2>/dev/null; then
  step "Downloaded the delune image"
else
  note "There's no published image to download yet, so delune is built from this checkout."
  note "The first build takes 10–20 minutes; updates rebuild from new commits."
  docker compose build delune || die "The build failed (see above)."
  BUILD=source
  printf 'DELUNE_BUILD=source\n' >>"$ENV_FILE"
fi
[ -z "$PROFILES" ] || docker compose pull --quiet navidrome || die "Couldn't download Navidrome."

docker compose up -d --remove-orphans || die "Couldn't start delune (see above)."

# Wait for the health check to pass (it starts after a minute's grace).
container=$(docker compose ps -q delune)
printf '  %s…%s waiting for delune to start' "$MUTED" "$RESET" >&2
tries=0
health=""
while [ $tries -lt 60 ]; do
  health=$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}{{.State.Status}}{{end}}' "$container" 2>/dev/null || echo gone)
  [ "$health" = healthy ] && break
  case "$health" in exited | dead | gone) break ;; esac
  sleep 5
  tries=$((tries + 1))
  printf '.' >&2
done
printf '\n' >&2
if [ "$health" != healthy ]; then
  say ""
  docker compose logs --tail 40 delune >&2 || true
  die "delune didn't become healthy ($health). The lines above say why; fix it and run this again."
fi
step "delune is running and healthy"
# What update.sh goes back to if an update doesn't come up healthy.
docker tag "ghcr.io/pndaman/delune:${IMAGE_TAG:-latest}" delune-local:known-good

# --------------------------------------------------------------- updates ----

install_timer() {
  # A weekly systemd timer when we can write system units, a cron entry otherwise.
  script="$ROOT/deploy/update.sh"
  if has systemctl && [ -d /run/systemd/system ]; then
    unit_dir=/etc/systemd/system
    sudo_cmd=""
    [ "$(id -u)" = 0 ] || sudo_cmd=sudo
    if [ -n "$sudo_cmd" ] && ! has sudo; then
      :
    else
      tmp=$(mktemp -d)
      sed -e "s#@ROOT@#$ROOT#g" -e "s#@USER@#$(id -un)#g" "$ROOT/deploy/systemd/delune-update.service" >"$tmp/delune-update.service"
      cp "$ROOT/deploy/systemd/delune-update.timer" "$tmp/delune-update.timer"
      if $sudo_cmd cp "$tmp/delune-update.service" "$tmp/delune-update.timer" "$unit_dir/" &&
        $sudo_cmd systemctl daemon-reload &&
        $sudo_cmd systemctl enable --now delune-update.timer >/dev/null 2>&1; then
        rm -rf "$tmp"
        step "Updates: every Monday night, with a backup first and an automatic rollback"
        note "Check on it: systemctl list-timers delune-update.timer"
        return 0
      fi
      rm -rf "$tmp"
    fi
  fi
  if has crontab; then
    line="17 4 * * 1 $script --quiet >>$ROOT/deploy/update.log 2>&1"
    { crontab -l 2>/dev/null | grep -v 'deploy/update.sh' || true; echo "$line"; } | crontab - &&
      step "Updates: every Monday at 04:17 (cron), with a backup first and an automatic rollback" &&
      return 0
  fi
  warn "Couldn't install an update timer here. Run ./deploy/update.sh now and then."
}

AUTO_UPDATE="${AUTO_UPDATE:-}"
if [ -z "$AUTO_UPDATE" ] && interactive; then
  confirm "Keep delune up to date by itself? (weekly, backed up, rolls back if anything breaks)" y && AUTO_UPDATE=1
fi
[ "$AUTO_UPDATE" != 1 ] || install_timer

# ------------------------------------------------------------------ done ----

port="${DELUNE_PORT:-7474}"
address=""
if has hostname; then
  address=$(hostname -I 2>/dev/null | awk '{print $1}')
fi
[ -n "$address" ] || address=localhost

say ""
say "  ${BOLD}Done.${RESET} Open ${ACCENT}http://$address:$port${RESET}"
if [ "$NAVIDROME" = bundled ]; then
  say ""
  say "  Navidrome is at ${ACCENT}http://$address:${NAVIDROME_PORT:-4533}${RESET}"
  say "  Sign in to both as ${BOLD}admin${RESET} with ${BOLD}$NAVIDROME_ADMIN_PASSWORD${RESET}"
  note "(also kept in .env as NAVIDROME_ADMIN_PASSWORD; change it in Navidrome, then here)"
elif [ -n "$NAVIDROME_URL" ]; then
  note "Sign in with your Navidrome account."
fi
say ""
note "On your iPhone: install the delune app, then in the web UI open your"
note "profile picture → Pair a phone, and scan the code."
note "Away from home: $DOCS/connect/remote.html"
say ""
