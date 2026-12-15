#!/bin/sh
# Check a Docker Compose install of delune, and save a report to attach when asking
# for help. Passwords and tokens are left out of the report.
#
#   ./deploy/doctor.sh
#
# Works whether delune is running or not.

set -eu

ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
[ -f .env ] || { echo "No .env here. Run ./deploy/setup.sh first." >&2; exit 1; }

report="$ROOT/delune-report-$(date '+%Y%m%d-%H%M%S').txt"
umask 077
status=0
if [ -n "$(docker compose ps -q --status running delune 2>/dev/null)" ]; then
  docker compose exec -T delune delune doctor --bundle - >"$report" || status=$?
else
  docker compose run --rm --no-deps -T delune doctor --bundle - >"$report" || status=$?
fi
{
  printf '\nContainers\n'
  docker compose ps --all 2>&1 | sed 's/^/  /'
  printf '\nLast log lines\n'
  docker compose logs --no-color --tail 300 delune 2>&1 | sed 's/^/  /'
} >>"$report"

# The checks themselves, on screen; the rest is in the file.
sed '/^Environment$/,$d' "$report"
echo "Report saved to $report"
exit "$status"
