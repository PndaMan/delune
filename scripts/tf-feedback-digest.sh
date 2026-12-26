#!/usr/bin/env bash
# Daily TestFlight feedback digest (orca). Decrypts the newest encrypted feed with scripts/tf-feedback-fetch.sh, then
# mails the items not mailed before, per app and marked owner or ask-first, to the owner's own Gmail, from that same
# account. That mail is how readers without the age key (the morning sweep) see new feedback. No tester emails or
# names go in it.
#
#   scripts/tf-feedback-digest.sh             # fetch, decrypt, mail
#   scripts/tf-feedback-digest.sh --dry-run   # fetch, decrypt, print the mail text, send nothing, mark nothing seen
#   scripts/tf-feedback-digest.sh --test N    # mail the newest N items that have screenshots, sent or not; marks nothing
#
# Each item's screenshots are attached, named <app>-b<build>-<id>-<n>.jpg, and the same names are listed under the
# item. Big mails are split into numbered parts (17 MB of images each, under Gmail's 25 MB); each part's items are
# marked sent only once that part went out. Images over 3 MB are shrunk with ImageMagick when it's installed.
#
# Env: TF_DIGEST_TO (the Gmail address; required), TF_DIGEST_PASSWORD_FILE (a Gmail app password, default
# ~/.config/secrets/delune/gmail-app-password, mode 600), plus tf-feedback-fetch.sh's TF_AGE_KEY, TF_FEEDBACK_DIR.
#
# Daily at 06:50 SAST, after the 06:23 SAST workflow run, as a systemd user timer:
#   ~/.config/systemd/user/tf-feedback-digest.service
#     [Service]
#     Type=oneshot
#     Environment=TF_DIGEST_TO=you@gmail.com
#     ExecStart=%h/projects/delune/scripts/tf-feedback-digest.sh
#   ~/.config/systemd/user/tf-feedback-digest.timer
#     [Timer]
#     OnCalendar=*-*-* 04:50:00 UTC
#     Persistent=true
#     [Install]
#     WantedBy=timers.target
#   systemctl --user daemon-reload && systemctl --user enable --now tf-feedback-digest.timer
set -euo pipefail
umask 077

die() { echo "tf-feedback-digest: $*" >&2; exit 1; }
dry=0; test_n=
case ${1:-} in
  --dry-run) dry=1 ;;
  --test) [[ ${2:-} =~ ^[0-9]{1,2}$ ]] || die "--test takes a number of items"; test_n=$2 ;;
  "") ;;
  *) die "unknown option $1" ;;
esac
here=$(cd "$(dirname "$0")/.." && pwd)
base=${TF_FEEDBACK_DIR:-$HOME/.local/share/delune-agents/tf-feedback}
to=${TF_DIGEST_TO:-}
pwfile=${TF_DIGEST_PASSWORD_FILE:-$HOME/.config/secrets/delune/gmail-app-password}
[[ $to =~ ^[^[:space:]@\<\>]+@[^[:space:]@\<\>]+$ ]] || die "set TF_DIGEST_TO to the Gmail address"
if [ $dry = 0 ]; then
  [ -r "$pwfile" ] || die "no app password at $pwfile"
  case $(stat -c %a "$pwfile") in 600 | 400) ;; *) die "$pwfile should be mode 600" ;; esac
fi

out=$("$here/scripts/tf-feedback-fetch.sh")
first=${out%%$'\n'*}
dir=${first##* -> }
[ -f "$dir/index.json" ] || die "no decrypted feed in $dir"

seen=$base/digest-seen.txt
work=$(mktemp -d "$base/.digest.XXXXXX") # inside the feed folder (mode 700), never /tmp; removed on exit
trap 'rm -rf "$work"' EXIT
touch "$seen"
parts=$(node "$here/.github/scripts/tf-feedback-encrypted.mjs" digest "$dir" "$seen" "$work" ${test_n:+--newest "$test_n"})
if [ $dry = 1 ]; then
  for ((i = 1; i <= parts; i++)); do
    awk '/^Subject: /{print} /^Content-Type: text\/plain/{t=1;next} t&&/^--digest-/{exit} t' "$work/part-$i.eml"
  done
  exit 0
fi
for ((i = 1; i <= parts; i++)); do
  { printf 'From: TestFlight feed <%s>\r\nTo: <%s>\r\nDate: %s\r\n' "$to" "$to" "$(date -R)"
    sed 's/$/\r/' "$work/part-$i.eml"; } >"$work/mail"
  # The password goes to curl on stdin as a config line, so it is never on a command line or in the environment.
  printf 'user = "%s:%s"\n' "$to" "$(tr -d '\n' <"$pwfile")" |
    curl -sS --config - --ssl-reqd --url "smtps://smtp.gmail.com:465" \
      --mail-from "$to" --mail-rcpt "$to" --upload-file "$work/mail"
  # Mark this part's items sent only once it went out (never in a test).
  [ -n "$test_n" ] || cat "$work/part-$i.ids" >>"$seen"
  echo "mailed: $(sed -n 's/^Subject: //p;/^$/q' "$work/part-$i.eml")"
done
