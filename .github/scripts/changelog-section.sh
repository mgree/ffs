#!/bin/sh
# usage: changelog-section.sh VERSION
#
# Prints the body of VERSION's section of CHANGELOG.md (headed
# `## VERSION - DATE`), for release notes. Fails if there's no such
# section, or if it's empty.
set -eu
VERSION=$1

NOTES=$(awk -v v="$VERSION" '
    /^## / {
        if (found) exit
        if ($0 == "## " v || index($0, "## " v " ") == 1) found = 1
        next
    }
    found && (NF || started) { started = 1; print }
' CHANGELOG.md)

if [ -z "$(printf '%s' "$NOTES" | tr -d '[:space:]')" ]; then
    echo "error: no changelog entries for $VERSION in CHANGELOG.md" >&2
    exit 1
fi
printf '%s\n' "$NOTES"
