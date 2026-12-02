#!/bin/sh
# Print the changelog's entry for a version: the notes its release is
# published with. Fails if changelog.txt has none.
#
#   scripts/notes.sh 0.1.1
set -eu
cd "$(dirname "$0")/.."
version=${1:?usage: scripts/notes.sh VERSION}
notes=$(awk -v v="$version" '
    $1 == v { on = 1; next }
    on && /^[0-9]+\.[0-9]+/ { exit }
    on { print }' changelog.txt)
# Without the blank lines around it.
notes=$(printf '%s\n' "$notes" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')
[ -n "$notes" ] || { echo "changelog.txt has no entry for $version: write one first" >&2; exit 1; }
printf '%s\n' "$notes"
