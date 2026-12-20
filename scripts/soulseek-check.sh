#!/usr/bin/env bash
# Check that a delune server's Soulseek downloads and uploads work.
#
#   scripts/soulseek-check.sh [https://your-delune]       (default http://localhost:7474)
#
# Signs in as an admin. It asks for the username and password, or reads DELUNE_USER and
# DELUNE_PASSWORD from the environment. The password is never printed, logged or put on a
# command line. Read-only apart from one test search. Exits 1 if anything needs fixing.
set -euo pipefail

base="${1:-${DELUNE_URL:-http://localhost:7474}}"
base="${base%/}"
command -v curl >/dev/null || { echo "needs curl"; exit 2; }
command -v jq >/dev/null || { echo "needs jq"; exit 2; }

user="${DELUNE_USER:-}"
pass="${DELUNE_PASSWORD:-}"
[ -n "$user" ] || read -rp "Admin username: " user
[ -n "$pass" ] || { read -rsp "Password: " pass; echo; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 700 "$work"

# Body and auth header go through files, so neither shows in `ps`.
jq -n --arg u "$user" --arg p "$pass" '{username: $u, password: $p, token: true}' > "$work/login.json"
unset pass DELUNE_PASSWORD
token=$(curl -fsS -H 'content-type: application/json' --data @"$work/login.json" "$base/api/v1/session" | jq -r '.token // empty') \
  || { echo "✗ sign-in failed at $base"; exit 1; }
rm -f "$work/login.json"
[ -n "$token" ] || { echo "✗ sign-in gave no token"; exit 1; }
printf 'header = "authorization: Bearer %s"\n' "$token" > "$work/auth"
unset token

get() { curl -fsS -K "$work/auth" "$base$1"; }
bad=0
ok() { echo "✓ $*"; }
no() { echo "✗ $*"; bad=1; }

me=$(get /api/v1/session) || { no "session"; exit 1; }
[ "$(jq -r .admin <<<"$me")" = true ] || { no "$user isn't an admin"; exit 1; }

# Connection
st=$(get /api/v1/soulseek) || { no "Soulseek status didn't load"; exit 1; }
state=$(jq -r '.state' <<<"$st")
if [ "$state" = online ]; then
  ok "connected as $(jq -r '.username // "?"' <<<"$st")"
else
  no "not connected: $state $(jq -r '.message // ""' <<<"$st")"
fi

# Uploads need the listen port reachable from outside
port=$(jq -r '.listen_port // "?"' <<<"$st")
case "$(jq -r '.reachable' <<<"$st")" in
  true) ok "port $port reachable from outside ($(jq -r '.public_ip // "?"' <<<"$st"))" ;;
  false) no "port $port not reachable from outside, so others can't download from you. Forward it on the router. $(jq -r '.port_mapping // ""' <<<"$st")" ;;
  *) echo "? port $port: reachability not known yet" ;;
esac

# Share
sh=$(get /api/v1/sharing) || { no "share status didn't load"; sh='{}'; }
files=$(jq -r '.files // 0' <<<"$sh")
if [ -n "$(jq -r '.error // empty' <<<"$sh")" ]; then
  no "share: $(jq -r .error <<<"$sh")"
elif [ "$files" -gt 0 ]; then
  ok "sharing $files files in $(jq -r '.folders // 0' <<<"$sh") folders"
else
  no "sharing nothing"
fi

# Transfers
stats=$(get /api/v1/soulseek/stats) || stats='{}'
jq -r '"  uploads: \(.uploads_running // 0) running, \(.uploads_waiting // 0) waiting, \(.uploads_completed // 0) done; downloads running: \(.downloads_running // 0)"' <<<"$stats"

failed=$(get /api/v1/downloads | jq '[.[]? | select(.status == "failed")] | length' 2>/dev/null || echo "?")
[ "$failed" = 0 ] && ok "no failed downloads" || echo "? failed downloads: $failed (open Downloads for reasons)"

# One test search (server-sent events): any candidates prove searching (and so downloading) reaches the network.
hits=$(curl -sS -N -m 20 -K "$work/auth" -G --data-urlencode "q=${SOULSEEK_CHECK_QUERY:-pink floyd wish you were here flac}" \
  "$base/api/v1/search" 2>/dev/null | grep -c '"type":"candidates"' || true)
if [ "$hits" -gt 0 ]; then ok "test search found results"; else no "test search found nothing in 20s"; fi

[ "$bad" = 0 ] && echo "All good" || echo "Something needs fixing (see ✗ above)"
exit "$bad"
