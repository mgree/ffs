#!/bin/sh

. ./fail.def

DIR=$(mktemp -d)
OUT=$(mktemp)

testcase_cleanup() { rm -rf "$DIR" "$OUT"; }

# list entries are ordered numerically by their names, however large
echo ten  >"$DIR"/10
echo nine >"$DIR"/9
echo big  >"$DIR"/99999999999999999999999999
echo neg  >"$DIR"/-1

pack -o "$OUT" "$DIR" || fail pack
[ "$(cat "$OUT")" = '["neg","nine","ten","big"]' ] || fail order

testcase_cleanup
