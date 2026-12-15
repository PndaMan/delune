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
#   AUTO_UPDATE               1 to install the weekly update and nightly backup timers
#   TAILSCALE                 1 to serve delune on this machine's Tailscale address
#   OFFSITE                   1 for offsite backups, with RESTIC_REPOSITORY, RESTIC_PASSWORD
#                             (and AWS_* or B2_* for those repositories)
#   DELUNE_APNS_KEY_FILE      iPhone notifications: path to an AuthKey_<ID>.p8 file, with
#                             DELUNE_APNS_KEY_ID and DELUNE_APNS_TEAM_ID; or DELUNE_PUSH_RELAY
#                             (and DELUNE_PUSH_RELAY_INVITE) for a push relay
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

# ------------------------------------------------------------ iPhone push ---

# The app's notifications need Apple's push service: either the APNs key of the
# Apple developer account the app was built with, or a relay someone runs with one.
APNS_KEY_ID="${DELUNE_APNS_KEY_ID:-$(env_get DELUNE_APNS_KEY_ID)}"
APNS_TEAM_ID="${DELUNE_APNS_TEAM_ID:-$(env_get DELUNE_APNS_TEAM_ID)}"
APNS_KEY_FILE="$(env_get DELUNE_APNS_KEY_FILE)"
APNS_KEY_SOURCE=""
PUSH_RELAY="${DELUNE_PUSH_RELAY:-$(env_get DELUNE_PUSH_RELAY)}"
PUSH_RELAY_INVITE="${DELUNE_PUSH_RELAY_INVITE:-$(env_get DELUNE_PUSH_RELAY_INVITE)}"
# Non-interactive: a key file path given on the way in is copied like an answer.
if [ -n "${DELUNE_APNS_KEY_FILE:-}" ] && [ -f "$DELUNE_APNS_KEY_FILE" ]; then
  APNS_KEY_SOURCE="$DELUNE_APNS_KEY_FILE"
fi
PUSH=none
if [ -n "$APNS_KEY_FILE" ] || [ -n "$APNS_KEY_SOURCE" ]; then PUSH=key; elif [ -n "$PUSH_RELAY" ]; then PUSH=relay; fi

if interactive; then
  if [ "$PUSH" = none ]; then default=n; else default=y; fi
  if confirm "Send iPhone notifications? (needs the app's APNs key, or a push relay)" "$default"; then
    if [ "$PUSH" = none ]; then PUSH=key; fi
    ask PUSH "An APNs key file, or a push relay? (key/relay)" "$PUSH"
    case "$PUSH" in
      relay)
        ask PUSH_RELAY "Push relay address (https://…)?" "$PUSH_RELAY"
        case "$PUSH_RELAY" in https://?*) ;; *) die "The relay address must start with https://" ;; esac
        if [ -n "$PUSH_RELAY_INVITE" ]; then
          ask_secret PUSH_RELAY_INVITE "Relay invite code? (Enter keeps the saved one)"
        else
          ask_secret PUSH_RELAY_INVITE "Relay invite code? (Enter if it doesn't need one)"
        fi
        APNS_KEY_FILE="" APNS_KEY_ID="" APNS_TEAM_ID=""
        ;;
      *)
        PUSH=key
        prompt="Path to the AuthKey_XXXXXXXXXX.p8 file?"
        [ -z "$APNS_KEY_FILE" ] || prompt="Path to the AuthKey_XXXXXXXXXX.p8 file? (Enter keeps the saved one)"
        ask APNS_KEY_SOURCE "$prompt" ""
        case "$APNS_KEY_SOURCE" in "~"*) APNS_KEY_SOURCE="$HOME${APNS_KEY_SOURCE#\~}" ;; esac
        if [ -n "$APNS_KEY_SOURCE" ]; then
          [ -f "$APNS_KEY_SOURCE" ] || die "There's no file at $APNS_KEY_SOURCE."
          grep -q 'BEGIN PRIVATE KEY' "$APNS_KEY_SOURCE" || die "$APNS_KEY_SOURCE isn't an APNs key (.p8) file."
          # Apple names the file after the key: AuthKey_<KEY ID>.p8.
          guess=$(basename "$APNS_KEY_SOURCE" | sed -n 's/^AuthKey_\([A-Za-z0-9]*\)\.p8$/\1/p')
          [ -z "$guess" ] || APNS_KEY_ID="$guess"
        elif [ -z "$APNS_KEY_FILE" ]; then
          die "An APNs key file is needed for iPhone notifications."
        fi
        ask APNS_KEY_ID "Key ID?" "$APNS_KEY_ID"
        ask APNS_TEAM_ID "Team ID?" "$APNS_TEAM_ID"
        PUSH_RELAY="" PUSH_RELAY_INVITE=""
        ;;
    esac
  else
    PUSH=none
  fi
fi
case "$PUSH" in
  key)
    for value in "$APNS_KEY_ID" "$APNS_TEAM_ID"; do
      printf '%s' "$value" | grep -Eq '^[A-Za-z0-9]{10}$' ||
        die "APNs key and team IDs are 10 letters and digits (got \"$value\")."
    done
    APNS_KEY_FILE=/data/secrets/apns.p8
    step "iPhone notifications: sent with key $APNS_KEY_ID"
    ;;
  relay) step "iPhone notifications: through $PUSH_RELAY" ;;
  *) APNS_KEY_FILE="" APNS_KEY_ID="" APNS_TEAM_ID="" PUSH_RELAY="" PUSH_RELAY_INVITE="" ;;
esac

# --------------------------------------------------------------- tailscale ---

# With Tailscale, delune gets an HTTPS address that works from anywhere you're
# signed in to your tailnet (not the open internet), and phones pair with it.
PUBLIC_URL="${DELUNE_PUBLIC_URL:-$(env_get DELUNE_PUBLIC_URL)}"
TAILSCALE="${TAILSCALE:-}"
TS_NAME=""
if has tailscale && tailscale status >/dev/null 2>&1; then
  TS_NAME=$(tailscale status --json 2>/dev/null | sed -n '/"Self"/,$s/.*"DNSName": *"\([^"]*\)".*/\1/p' | head -n 1)
  TS_NAME="${TS_NAME%.}"
fi
if [ -n "$TS_NAME" ] && [ -z "$TAILSCALE" ] && interactive; then
  if [ -z "$PUBLIC_URL" ] || [ "$PUBLIC_URL" = "https://$TS_NAME" ]; then default=y; else default=n; fi
  confirm "Reach delune from anywhere with Tailscale, at https://$TS_NAME?" "$default" && TAILSCALE=1
fi
if [ "$TAILSCALE" = 1 ]; then
  [ -n "$TS_NAME" ] || die "Tailscale isn't running here (tailscale status), so delune can't be served on it."
  port="${DELUNE_PORT:-7474}"
  # Serving needs operator rights; ask sudo only if this user doesn't have them.
  # A tailnet without HTTPS certificates gets a link to turn them on.
  if tailscale serve --bg "$port" >/dev/null 2>&1 ||
    { has sudo && sudo tailscale serve --bg "$port"; }; then
    PUBLIC_URL="https://$TS_NAME"
    step "Tailscale: $PUBLIC_URL"
  else
    warn "Tailscale didn't serve delune (turn on HTTPS for your tailnet in its admin console, then run this again)."
  fi
fi

# ----------------------------------------------------------------- offsite ---

# Restic keeps encrypted, deduplicated copies anywhere it can write: S3, Backblaze B2,
# a rest-server, a USB disk. Its settings go in backup.env, which delune never sees.
BACKUP_ENV="$ROOT/backup.env"
benv_get() {
  [ -f "$BACKUP_ENV" ] || return 0
  sed -n "s/^$1=//p" "$BACKUP_ENV" | tail -n 1 | sed "s/^'\(.*\)'\$/\1/"
}
RESTIC_REPO="${RESTIC_REPOSITORY:-$(benv_get RESTIC_REPOSITORY)}"
RESTIC_PASS="${RESTIC_PASSWORD:-$(benv_get RESTIC_PASSWORD)}"
AWS_ID="${AWS_ACCESS_KEY_ID:-$(benv_get AWS_ACCESS_KEY_ID)}"
AWS_SECRET="${AWS_SECRET_ACCESS_KEY:-$(benv_get AWS_SECRET_ACCESS_KEY)}"
B2_ID="${B2_ACCOUNT_ID:-$(benv_get B2_ACCOUNT_ID)}"
B2_KEY="${B2_ACCOUNT_KEY:-$(benv_get B2_ACCOUNT_KEY)}"
BACKUP_REPO_DIR="$(env_get BACKUP_REPO_DIR)"
[ "$RESTIC_REPO" != /repo ] || RESTIC_REPO="$BACKUP_REPO_DIR"
OFFSITE="${OFFSITE:-}"
NEW_RESTIC_PASS=""
if [ -z "$OFFSITE" ] && interactive; then
  if [ -n "$RESTIC_REPO" ]; then default=y; else default=n; fi
  confirm "Back up offsite too? (S3, Backblaze B2, a USB disk: anything restic can write to)" "$default" && OFFSITE=1
elif [ -z "$OFFSITE" ] && [ -n "$RESTIC_REPO" ]; then
  OFFSITE=1
fi
if [ "$OFFSITE" = 1 ]; then
  ask RESTIC_REPO "Where to? (s3:host/bucket, b2:bucket:path, rest:https://…, or a folder)" "$RESTIC_REPO"
  case "$RESTIC_REPO" in
    s3:*)
      ask AWS_ID "Access key ID?" "$AWS_ID"
      [ -z "$AWS_SECRET" ] || ! interactive || ask_secret AWS_SECRET "Secret access key? (Enter keeps the saved one)"
      [ -n "$AWS_SECRET" ] || ask_secret AWS_SECRET "Secret access key?"
      ;;
    b2:*)
      ask B2_ID "Backblaze key ID?" "$B2_ID"
      [ -z "$B2_KEY" ] || ! interactive || ask_secret B2_KEY "Application key? (Enter keeps the saved one)"
      [ -n "$B2_KEY" ] || ask_secret B2_KEY "Application key?"
      ;;
    rest:*) ;;
    "~"* | /*)
      case "$RESTIC_REPO" in "~"*) RESTIC_REPO="$HOME${RESTIC_REPO#\~}" ;; esac
      mkdir -p "$RESTIC_REPO" || die "Couldn't create $RESTIC_REPO."
      BACKUP_REPO_DIR="$RESTIC_REPO"
      ;;
    "") die "Offsite backups need a repository." ;;
    *) die "delune's backups can use s3:, b2:, rest: or a folder (not $RESTIC_REPO)." ;;
  esac
  if [ -z "$RESTIC_PASS" ]; then
    RESTIC_PASS=$(random_secret)$(random_secret)
    NEW_RESTIC_PASS=1
  fi
  old_umask=$(umask)
  umask 077
  {
    echo "# Offsite backups (deploy/backup.sh). Only the backup container reads this."
    case "$RESTIC_REPO" in /*) echo "RESTIC_REPOSITORY=/repo" ;; *) echo "RESTIC_REPOSITORY=$RESTIC_REPO" ;; esac
    echo "RESTIC_PASSWORD=$RESTIC_PASS"
    case "$RESTIC_REPO" in
      s3:*) echo "AWS_ACCESS_KEY_ID=$AWS_ID" && echo "AWS_SECRET_ACCESS_KEY=$AWS_SECRET" ;;
      b2:*) echo "B2_ACCOUNT_ID=$B2_ID" && echo "B2_ACCOUNT_KEY=$B2_KEY" ;;
    esac
  } >"$BACKUP_ENV.new"
  mv -f "$BACKUP_ENV.new" "$BACKUP_ENV"
  umask "$old_umask"
  step "Offsite backups: $RESTIC_REPO"
elif [ -f "$BACKUP_ENV" ] && interactive; then
  rm -f "$BACKUP_ENV"
  BACKUP_REPO_DIR=""
  note "Offsite backups are off (the copies already there are untouched)."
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
  [ -z "$PUBLIC_URL" ] || echo "DELUNE_PUBLIC_URL=$(quote "$PUBLIC_URL")"
  if [ "$PUSH" = key ]; then
    echo "DELUNE_APNS_KEY_FILE=$APNS_KEY_FILE"
    echo "DELUNE_APNS_KEY_ID=$APNS_KEY_ID"
    echo "DELUNE_APNS_TEAM_ID=$APNS_TEAM_ID"
  fi
  if [ "$PUSH" = relay ]; then
    echo "DELUNE_PUSH_RELAY=$(quote "$PUSH_RELAY")"
    [ -z "$PUSH_RELAY_INVITE" ] || echo "DELUNE_PUSH_RELAY_INVITE=$(quote "$PUSH_RELAY_INVITE")"
  fi
  [ -z "$BACKUP_REPO_DIR" ] || echo "BACKUP_REPO_DIR=$(quote "$BACKUP_REPO_DIR")"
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

# The APNs key lives in the data folder, readable only by delune's user.
if [ -n "$APNS_KEY_SOURCE" ]; then
  as_owner=""
  [ "$(id -u)" = "$PUID" ] || as_owner=sudo
  if ! { $as_owner mkdir -p "$ROOT/data/secrets" &&
    $as_owner install -m 600 -o "$PUID" -g "$PGID" "$APNS_KEY_SOURCE" "$ROOT/data/secrets/apns.p8" &&
    $as_owner chmod 700 "$ROOT/data/secrets" &&
    $as_owner chown "$PUID:$PGID" "$ROOT/data/secrets"; }; then
    die "Couldn't copy the APNs key into data/secrets."
  fi
fi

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
case "$PUSH" in
  key | relay)
    if docker compose logs delune 2>&1 | grep -q 'iPhone push notifications are off'; then
      warn "iPhone notifications didn't start:"
      docker compose logs delune 2>&1 | grep 'iPhone push notifications are off' | tail -n 1 | sed 's/^/    /' >&2
    fi
    ;;
esac
# What update.sh goes back to if an update doesn't come up healthy.
docker tag "ghcr.io/pndaman/delune:${IMAGE_TAG:-latest}" delune-local:known-good

if [ "$OFFSITE" = 1 ]; then
  mkdir -p "$ROOT/data/.snapshot"
  restic_run() { docker compose --profile offsite run --rm --no-deps --entrypoint restic offsite --no-cache "$@"; }
  if ! restic_run cat config >/dev/null 2>&1; then
    restic_run init >/dev/null || die "Couldn't create the offsite repository at $RESTIC_REPO (see above)."
  fi
  "$ROOT/deploy/backup.sh" --quiet || die "The first offsite backup failed (see above)."
  step "First offsite backup done"
fi

# --------------------------------------------------------------- updates ----

# install_timer NAME CRON-LINE: a systemd timer when we can write system units, a
# cron entry otherwise.
install_timer() {
  name=$1
  cron_line=$2
  if has systemctl && [ -d /run/systemd/system ]; then
    sudo_cmd=""
    [ "$(id -u)" = 0 ] || sudo_cmd=sudo
    if [ -z "$sudo_cmd" ] || has sudo; then
      tmp=$(mktemp -d)
      sed -e "s#@ROOT@#$ROOT#g" -e "s#@USER@#$(id -un)#g" "$ROOT/deploy/systemd/$name.service" >"$tmp/$name.service"
      cp "$ROOT/deploy/systemd/$name.timer" "$tmp/$name.timer"
      if $sudo_cmd cp "$tmp/$name.service" "$tmp/$name.timer" /etc/systemd/system/ &&
        $sudo_cmd systemctl daemon-reload &&
        $sudo_cmd systemctl enable --now "$name.timer" >/dev/null 2>&1; then
        rm -rf "$tmp"
        return 0
      fi
      rm -rf "$tmp"
    fi
  fi
  if has crontab; then
    { crontab -l 2>/dev/null | grep -v "deploy/${name#delune-}.sh" || true; echo "$cron_line"; } | crontab - && return 0
  fi
  return 1
}

AUTO_UPDATE="${AUTO_UPDATE:-}"
if [ -z "$AUTO_UPDATE" ] && interactive; then
  confirm "Keep delune updated and backed up by itself? (backups nightly, updates weekly, rolls back if anything breaks)" y && AUTO_UPDATE=1
fi
if [ "$AUTO_UPDATE" = 1 ]; then
  mkdir -p "$ROOT/backups"
  if install_timer delune-update "17 4 * * 1 $ROOT/deploy/update.sh --quiet >>$ROOT/deploy/update.log 2>&1" &&
    install_timer delune-backup "43 2 * * * $ROOT/deploy/backup.sh --quiet >>$ROOT/backups/backup.log 2>&1"; then
    step "Backups every night, updates every Monday night (backed up first, rolled back if unhealthy)"
  else
    warn "Couldn't install the timers here. Run ./deploy/update.sh and ./deploy/backup.sh now and then."
  fi
fi

# ------------------------------------------------------------------ done ----

port="${DELUNE_PORT:-7474}"
address=""
if has hostname; then
  address=$(hostname -I 2>/dev/null | awk '{print $1}')
fi
[ -n "$address" ] || address=localhost

say ""
if [ -n "$PUBLIC_URL" ]; then
  say "  ${BOLD}Done.${RESET} Open ${ACCENT}$PUBLIC_URL${RESET} (or ${ACCENT}http://$address:$port${RESET} at home)"
else
  say "  ${BOLD}Done.${RESET} Open ${ACCENT}http://$address:$port${RESET}"
fi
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
[ -n "$PUBLIC_URL" ] || note "Away from home: $DOCS/connect/remote.html"
if [ -n "$NEW_RESTIC_PASS" ] && interactive; then
  say ""
  say "  Offsite backups are locked with ${BOLD}$RESTIC_PASS${RESET}"
  note "Save it in your password manager: if this machine dies, it's the only way to read them."
fi
say ""
