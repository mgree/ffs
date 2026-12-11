#!/bin/sh
# Sum all leaf files whose content is a bare number; print total to stdout.
# `+` runs as few `cat`s as possible: one per file would mostly time process
# startup, which varies a lot by platform (e.g., uutils vs. GNU coreutils).
find "$1" -type f -exec cat {} + | awk '/^-?[0-9]+\.?[0-9]*$/ { sum += $1 } END { print sum+0 }'
