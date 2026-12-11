#!/bin/sh
# Read every file in the mounted tree to /dev/null.
# `+` runs as few `cat`s as possible: one per file would mostly time process
# startup, which varies a lot by platform (e.g., uutils vs. GNU coreutils).
find "$1" -type f -exec cat {} + > /dev/null
