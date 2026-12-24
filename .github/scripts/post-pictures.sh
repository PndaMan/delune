#!/usr/bin/env bash
# Puts what pictures.py made on the pull request, in one comment that later runs update: post-pictures.sh <folder>
#
# The pictures are one commit on refs/pictures/<number>, replaced each time. It isn't a branch, so clones don't
# fetch it and no list shows it. Needs GH_TOKEN, GITHUB_REPOSITORY and PR.
set -euo pipefail
cd "$1"

git init --quiet
git add --all -- ':!comment.md'
git -c user.name="github-actions[bot]" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
  commit --quiet --allow-empty --message "Pictures for #$PR"
# The token goes through the environment, so it's in no command line, file or log.
GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="http.https://github.com/.extraheader" \
  GIT_CONFIG_VALUE_0="AUTHORIZATION: basic $(printf 'x-access-token:%s' "$GH_TOKEN" | base64 --wrap=0)" \
  git push --quiet --force "https://github.com/$GITHUB_REPOSITORY.git" "HEAD:refs/pictures/$PR"

pictures="https://raw.githubusercontent.com/$GITHUB_REPOSITORY/$(git rev-parse HEAD)"
sed -i "s#{pictures}#$pictures#g" comment.md
cat comment.md >> "$GITHUB_STEP_SUMMARY"

posted=$(gh api "repos/$GITHUB_REPOSITORY/issues/$PR/comments" --paginate \
  --jq '.[] | select(.user.login == "github-actions[bot]" and (.body | startswith("<!-- delune-pictures -->"))) | .id' | head -n 1)
if [[ -n "$posted" ]]; then
  gh api --method PATCH "repos/$GITHUB_REPOSITORY/issues/comments/$posted" --field body=@comment.md --silent
else
  gh api --method POST "repos/$GITHUB_REPOSITORY/issues/$PR/comments" --field body=@comment.md --silent
fi
