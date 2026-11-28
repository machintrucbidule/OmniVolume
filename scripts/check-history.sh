#!/bin/sh
# Privacy and secret check on the whole history: every file of every commit
# reachable from any branch or tag, and every commit message and author.
#
# Fails when it finds:
#   - any pattern listed in local/privacy-patterns.txt (fixed strings, case
#     insensitive, one per line, '#' comments and blank lines ignored);
#   - a Windows per-user absolute path;
#   - something shaped like a credential: a private key block, a token of a
#     well-known service, or a quoted value assigned to a name such as
#     "password" or "api_key".
#
# The credential rules are a short list of shapes, not a full secret scanner.
# When gitleaks is installed it is run as well.
#
# This script holds no real data. The pattern file is never versioned, and
# its absence is an error: the check refuses to pass with nothing to look for.
#
# Known limit: content stored as UTF-16 is not matched.
#
# Exit codes: 0 clean, 1 something found, 2 check could not run.
set -eu

cd "$(git rev-parse --show-toplevel)"

patterns_file="local/privacy-patterns.txt"
min_len=3

if [ ! -f "$patterns_file" ]; then
    echo "history: $patterns_file is missing; refusing to pass without patterns" >&2
    exit 2
fi

patterns=$(mktemp)
messages=$(mktemp)
trap 'rm -f "$patterns" "$messages"' EXIT

tr -d '\r' < "$patterns_file" \
    | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//' \
    | grep -v -e '^#' -e '^$' > "$patterns" || true

if [ ! -s "$patterns" ]; then
    echo "history: $patterns_file holds no pattern; refusing to pass" >&2
    exit 2
fi

if awk -v min="$min_len" 'length($0) < min { found = 1 } END { exit !found }' "$patterns"; then
    echo "history: a pattern is shorter than $min_len characters (would match everywhere)" >&2
    exit 2
fi

user_path='[a-z]:[\\/]+Users[\\/]+[^\\/[:space:]]'
key_block='-----BEGIN [A-Z ]*PRIVATE KEY-----'
tokens='gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9-]{10,}|sk-[A-Za-z0-9_-]{32,}'
assigned='(password|passwd|secret|api[_-]?key|access[_-]?key|token)[[:space:]]*[:=][[:space:]]*["'"'"'][^"'"'"'[:space:]]{8,}["'"'"']'

status=0
commits=0

for rev in $(git rev-list --all); do
    commits=$((commits + 1))
    if git grep -a -n -i -F -f "$patterns" "$rev" -- .; then
        echo "history: listed pattern found in commit $rev (see above)" >&2
        status=1
    fi
    if git grep -a -n -i -E "$user_path" "$rev" -- .; then
        echo "history: per-user absolute path found in commit $rev (see above)" >&2
        status=1
    fi
    if git grep -a -n -E -e "$key_block" -e "$tokens" "$rev" -- .; then
        echo "history: credential-shaped text found in commit $rev (see above)" >&2
        status=1
    fi
    if git grep -a -n -i -E "$assigned" "$rev" -- .; then
        echo "history: quoted value assigned to a secret-like name in commit $rev (see above)" >&2
        status=1
    fi
    # Tracked paths of that commit.
    if git ls-tree -r --name-only "$rev" | awk '
        NR == FNR { pat[tolower($0)] = 1; next }
        { low = tolower($0); for (p in pat) if (index(low, p)) { print; found = 1; break } }
        END { exit !found }' "$patterns" -; then
        echo "history: listed pattern found in a path of commit $rev (see above)" >&2
        status=1
    fi
done

# Commit messages, authors and committers. awk rather than `grep -i -F -f`:
# that grep combination aborts in the grep shipped with Git for Windows.
git log --all --format='%H %an <%ae> %cn <%ce>%n%B' > "$messages"
if awk '
    NR == FNR { pat[tolower($0)] = 1; next }
    { low = tolower($0); for (p in pat) if (index(low, p)) { print; found = 1; break } }
    END { exit !found }' "$patterns" "$messages"; then
    echo "history: listed pattern found in a commit message or identity (see above)" >&2
    status=1
fi
if grep -n -i -E "$user_path" "$messages"; then
    echo "history: per-user absolute path found in a commit message (see above)" >&2
    status=1
fi

if command -v gitleaks > /dev/null 2>&1; then
    if ! gitleaks git --no-banner --redact .; then
        echo "history: gitleaks reported findings (see above)" >&2
        status=1
    fi
fi

if [ "$status" -eq 0 ]; then
    echo "history: ok ($(wc -l < "$patterns" | tr -d ' ') patterns, $commits commits)"
fi
exit "$status"
