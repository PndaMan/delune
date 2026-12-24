#!/usr/bin/env bash
# The quick checks CI would fail on, for the parts this branch changed since it left origin/main:
#
#   Rust            cargo fmt --check, scripts/check-rust-lints.py (clippy)
#   web/            typecheck, lint, tests
#   iOS tests       scripts/check-swift-tests.py
#   iOS or API types  scripts/check-ios-api.py
#
#   scripts/check-before-push.sh      by hand
#   ln -s ../../scripts/check-before-push.sh "$(git rev-parse --git-path hooks)/pre-push"      before every push
#
# Claude Code sessions run it before each `git push` (.claude/settings.json, with --claude and the call on stdin).
# Exit code 2 stops that push and shows Claude what's below; 0 lets it go on.
# It reads the files as they are now, so uncommitted edits count. A part whose tools aren't installed is skipped.
set -uo pipefail
here=$(dirname "$(readlink -f "$0")")

claude=false
edits=false
folders=("$PWD")
if [ "${1:-}" = --claude ]; then
  claude=true
  call=$(cat)
  # This runs for every git command, so leave at once unless it could be a push.
  [[ $call == *push* ]] || exit 0
  command -v python3 >/dev/null || { echo '{"systemMessage":"Push not checked: python3 is not installed."}'; exit 0; }
  folders=()
  while read -r folder; do folders+=("$folder"); done < <(python3 "$here/push-target.py" <<<"$call")
  [ ${#folders[@]} -gt 0 ] || exit 0
  # "git commit ... && git push" in one call: the commit isn't there yet, so the edits stand in for it.
  [[ $call == *commit* ]] && edits=true
elif [ $# -eq 2 ] && [ ! -t 0 ]; then
  # git's own pre-push hook: "<ref> <sha> <remote ref> <remote sha>" per line; all zeros is a deletion.
  pushes=false
  while read -r _ sha _; do [[ $sha =~ ^0+$ ]] || pushes=true; done
  $pushes || exit 0
fi
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
skipped=()
failed=0

# start "what to run by hand" command...: runs it in the background, keeping its output.
start() {
  local n=${#names[@]}
  names+=("$1")
  shift
  "$@" >"$work/$n" 2>&1 </dev/null &
  pids+=($!)
}

has() { command -v "$1" >/dev/null; }

check() { # one checkout
  local root base changed
  root=$(git -C "$1" rev-parse --show-toplevel 2>/dev/null) || return 0
  [ -d "$root/crates/delune-core" ] || return 0 # a push of some other repository
  cd "$root" || return 0
  if ! base=$(git merge-base HEAD origin/main 2>/dev/null); then
    skipped+=("everything, there is no origin/main to compare with")
    return 0
  fi
  if $edits; then
    changed=$(git diff --name-only --no-renames "$base"; git ls-files --others --exclude-standard)
  else
    changed=$(git diff --name-only --no-renames "$base" HEAD)
  fi
  touched() { grep -qE "$1" <<<"$changed"; }
  names=()
  pids=()

  if touched '^crates/|(^|/)Cargo\.(toml|lock)$|^(clippy|rustfmt)\.toml$'; then
    if has python3 && has cargo && cargo fmt --version >/dev/null 2>&1 && cargo clippy --version >/dev/null 2>&1; then
      start "Rust: cargo fmt --all --check" cargo fmt --all --check -- -l
      start "Rust: cargo clippy" python3 "$here/check-rust-lints.py" "$base"
    else
      skipped+=("Rust, it needs python3 and cargo with fmt and clippy")
    fi
  fi
  if touched '^web/'; then
    if ! has bun; then
      skipped+=("web, bun isn't installed")
    elif ! (cd web && bun install --frozen-lockfile) >"$work/install" 2>&1; then
      start "Web: bun install --frozen-lockfile" sh -c "cat '$work/install'; exit 1"
    else
      start "Web: bun run typecheck" sh -c 'cd web && bun run --silent typecheck'
      start "Web: bun run lint" sh -c 'cd web && bun run --silent lint'
      start "Web: bun test" sh -c 'cd web && bun test --only-failures'
    fi
  fi
  if ! has python3; then
    touched '^ios/|^web/src/lib/api\.generated\.ts$' && skipped+=("iOS, python3 isn't installed")
  else
    if touched '^ios/.*\.swift$' && [ -f scripts/check-swift-tests.py ]; then
      start "iOS tests: scripts/check-swift-tests.py" python3 scripts/check-swift-tests.py
    fi
    if touched '^ios/.*\.swift$|^web/src/lib/api\.generated\.ts$' && [ -f scripts/check-ios-api.py ]; then
      start "iPhone and server types: scripts/check-ios-api.py" python3 scripts/check-ios-api.py
    fi
  fi

  local i
  for i in "${!pids[@]}"; do
    wait "${pids[$i]}" && continue
    failed=$((failed + 1))
    printf '\n%s failed in %s\n' "${names[$i]}" "$root" >&2
    grep -v '^[[:space:]]*$' "$work/$i" | tail -n 30 | cut -c 1-400 >&2
  done
  if [ "$failed" -gt 0 ] && [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "There are uncommitted edits, and these checks read them too." >&2
  fi
}

for folder in "${folders[@]}"; do
  check "$folder"
done

note=
[ ${#skipped[@]} -eq 0 ] || note=$(printf 'Not checked before the push: %s. ' "${skipped[@]}")
if [ "$failed" -gt 0 ]; then
  printf '\n%sNothing was pushed: CI would fail on this too. Fix it, commit, and push again.\n' "${note:+$note$'\n'}" >&2
  exit 2
fi
if $claude; then
  [ -z "$note" ] || printf '{"systemMessage":"%s"}\n' "${note% }"
elif [ -n "$note" ]; then
  echo "$note"
fi
exit 0
