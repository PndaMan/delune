#!/usr/bin/env bash
# Downloads the newest encrypted TestFlight feedback artifact (.github/workflows/tf-feedback-encrypted.yml),
# decrypts it with the local age key, and prints one line per submission: date, app, build, kind, owner or
# ask-first, the comment's first line, file paths, and for delune the `delune reports` command that finds what the
# app and server logged at that moment (docs/book/src/use/problem-reports.md). Files land in <date>/<app
# name>/<item>/. Runs on the owner's machine only; the plaintext never goes back to the repo.
#
#   scripts/tf-feedback-fetch.sh [run id]
#
# Env: TF_AGE_KEY (default ~/.config/delune-tf/age.key), TF_FEEDBACK_DIR (default
# ~/.local/share/delune-agents/tf-feedback), TF_REPO (default PndaMan/delune).
set -euo pipefail
umask 077

repo=${TF_REPO:-PndaMan/delune}
key=${TF_AGE_KEY:-$HOME/.config/delune-tf/age.key}
base=${TF_FEEDBACK_DIR:-$HOME/.local/share/delune-agents/tf-feedback}
here=$(cd "$(dirname "$0")/.." && pwd)

die() { echo "tf-feedback-fetch: $*" >&2; exit 1; }
[ -r "$key" ] || die "no age key at $key"
case $(stat -c %a "$key") in 600 | 400) ;; *) die "$key should be mode 600" ;; esac

if command -v age >/dev/null; then
  age_cmd=(age)
else
  age_cmd=(nix --extra-experimental-features 'nix-command flakes' shell nixpkgs#age -c age)
fi

if [ $# -ge 1 ]; then
  run=$1
else
  run=$(gh run list -R "$repo" --workflow tf-feedback-encrypted.yml --status success -L 1 --json databaseId -q '.[0].databaseId')
fi
[[ $run =~ ^[0-9]+$ ]] || die "no successful run found"
created=$(gh run view -R "$repo" "$run" --json createdAt -q .createdAt)
date=${created:0:10}
[[ $date =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || die "unexpected run date"

mkdir -p "$base"
chmod 700 "$base"
work=$(mktemp -d "$base/.download.XXXXXX")
trap 'rm -rf "$work"' EXIT
gh run download -R "$repo" "$run" -n tf-feedback-encrypted -D "$work" >/dev/null
[ -f "$work/tf-feedback.tar.gz.age" ] || die "the artifact has no tf-feedback.tar.gz.age"

dest=$base/$date
rm -rf "$dest.new"
mkdir -m 700 "$dest.new"
"${age_cmd[@]}" -d -i "$key" "$work/tf-feedback.tar.gz.age" |
  tar -xzf - -C "$dest.new" --strip-components=1 --no-same-owner --no-same-permissions
rm -rf "$dest"
mv "$dest.new" "$dest"
chmod -R go-rwx "$dest"

echo "run $run, $date -> $dest"
node "$here/.github/scripts/tf-feedback-encrypted.mjs" list "$dest"
