#!/usr/bin/env bash
# Adds the files of a folder to the release of a tag: publish.sh v1.2.3 dist
# Each system does this when it is done, so several can do it at the same time.
set -euo pipefail
tag=$1 folder=$2

# The first one makes the release.
gh release create "$tag" --verify-tag --generate-notes --latest=false || gh release view "$tag" > /dev/null
gh release upload "$tag" "$folder"/* --clobber

# All of them write SHA256SUMS. Whoever writes last looks at it again, so in the end no file is missing.
ours=$(cd "$folder" && sha256sum -- *)
sums=$(mktemp -d)/SHA256SUMS
for _ in {1..20}; do
  all=$(gh release view "$tag" --json assets -q '.assets[] | select(.name != "SHA256SUMS") | "\(.digest // "" | ltrimstr("sha256:"))  \(.name)"' | LC_ALL=C sort -k2)
  if [ -z "$(grep -vFxf <(echo "$all") <<< "$ours")" ]; then
    [ "$(gh release download "$tag" -p SHA256SUMS -O - || true)" = "$all" ] && exit 0
    echo "$all" > "$sums"
    gh release upload "$tag" "$sums" --clobber || true
  fi
  sleep $((RANDOM % 6 + ${PAUSE:-3}))
done
echo "SHA256SUMS of $tag is not complete" >&2
exit 1
