#!/bin/sh
# usage: unpublished-crates.sh
#
# Prints the workspace's crates whose current version isn't on crates.io
# yet, one per line, in the order they must be published (ffs-nodelike
# first, since the others depend on it). Publishing only these makes
# releasing safe to re-run, and lets a release skip crates that were
# published by hand.
set -eu
VERSION=$(cargo metadata --no-deps --format-version 1 | jq -r '.packages[0].version')

for crate in ffs-nodelike ffs ffs-pack ffs-unpack; do
    status=$(curl -s -o /dev/null -w '%{http_code}' \
        -A 'ffs-release-ci (https://github.com/mgree/ffs)' \
        "https://crates.io/api/v1/crates/$crate/$VERSION")
    case $status in
        (200) ;;
        (404) echo "$crate" ;;
        (*) echo "error: crates.io returned HTTP $status for $crate $VERSION" >&2; exit 1 ;;
    esac
done
