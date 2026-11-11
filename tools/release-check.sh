#!/usr/bin/env bash
# Fails when a build from this tree must not be published yet. One rule for now: the in-app updater
# must trust at least one release key (crates/norse-update/release-keys.txt has a `release <id> <key>`
# line). Without one, a published copy can still look for updates but installs none, so a release
# would strand everyone on it. Also fails for a line that is not a public key line (only public keys
# belong in the file). The key parser itself is tested in crates/norse-update (keys.rs).
#
#   tools/release-check.sh        prints "release-check: ok, N trusted release key(s): <ids>" or fails
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
KEYS="$ROOT/crates/norse-update/release-keys.txt"
[[ -f "$KEYS" ]] || { echo "release-check: FAIL: $KEYS is missing" >&2; exit 1; }

ids=()
bad=0
n=0
while IFS= read -r raw || [[ -n "$raw" ]]; do
  n=$((n + 1))
  line="${raw%%#*}"
  line="$(echo "$line" | xargs)"
  [[ -z "$line" ]] && continue
  read -r word id key extra <<<"$line"
  if [[ "$word" == release && -n "${id:-}" && -n "${key:-}" && -z "${extra:-}" \
        && "$id" =~ ^[A-Za-z0-9._-]{1,40}$ && "$key" =~ ^[A-Za-z0-9+/]{43}=$ ]]; then
    ids+=("$id")
  else
    echo "release-check: FAIL: line $n of release-keys.txt is not 'release <id> <base64 public key>'" >&2
    bad=1
  fi
done <"$KEYS"

[[ $bad -eq 0 ]] || exit 1
if [[ ${#ids[@]} -eq 0 ]]; then
  echo "release-check: FAIL: crates/norse-update/release-keys.txt trusts no release key; a published copy could not install updates" >&2
  exit 1
fi
echo "release-check: ok, ${#ids[@]} trusted release key(s): ${ids[*]}"
