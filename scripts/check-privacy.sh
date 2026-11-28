#!/bin/sh
# Privacy check on the git index (the staged state of every tracked file).
#
# Fails when a tracked file's content or path contains:
#   - any pattern listed in local/privacy-patterns.txt (fixed strings, case
#     insensitive, one per line, '#' comments and blank lines ignored);
#   - a Windows per-user absolute path (generic rule, needs no pattern).
#
# This script holds no real data. The pattern file is never versioned.
# A missing or empty pattern file is an error: the check refuses to pass
# when it has nothing to look for.
#
# Known limits: commit messages and past commits are not scanned, and content
# stored as UTF-16 is not matched.
#
# Exit codes: 0 clean, 1 leak found, 2 check could not run.
set -eu

cd "$(git rev-parse --show-toplevel)"

patterns_file="local/privacy-patterns.txt"
min_len=3

if [ ! -f "$patterns_file" ]; then
    echo "privacy: $patterns_file is missing; refusing to pass without patterns" >&2
    exit 2
fi

patterns=$(mktemp)
trap 'rm -f "$patterns"' EXIT

tr -d '\r' < "$patterns_file" \
    | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' \
    | grep -v -e '^#' -e '^$' > "$patterns" || true

if [ ! -s "$patterns" ]; then
    echo "privacy: $patterns_file holds no pattern; refusing to pass" >&2
    exit 2
fi

if awk -v min="$min_len" 'length($0) < min { found = 1 } END { exit !found }' "$patterns"; then
    echo "privacy: a pattern is shorter than $min_len characters (would match everywhere)" >&2
    exit 2
fi

status=0

if git grep --cached -a -n -i -F -f "$patterns" -- .; then
    echo "privacy: listed pattern found in tracked content (see above)" >&2
    status=1
fi

# awk rather than `grep -i -F -f`: that grep combination aborts in the grep
# shipped with Git for Windows, which made this check pass on a real leak.
if git ls-files | awk '
    NR == FNR { pat[tolower($0)] = 1; next }
    { low = tolower($0); for (p in pat) if (index(low, p)) { print; found = 1; break } }
    END { exit !found }' "$patterns" -; then
    echo "privacy: listed pattern found in a tracked path (see above)" >&2
    status=1
fi

if git grep --cached -a -n -i -E '[a-z]:[\\/]+Users[\\/]+[^\\/[:space:]]' -- .; then
    echo "privacy: per-user absolute path found in tracked content (see above)" >&2
    status=1
fi

if [ "$status" -eq 0 ]; then
    echo "privacy: ok ($(wc -l < "$patterns" | tr -d ' ') patterns, $(git ls-files | wc -l | tr -d ' ') tracked files)"
fi
exit "$status"
