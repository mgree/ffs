#!/bin/sh

# fallocate should extend files when needed, but never truncate them

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
SRC=$(mktemp)
TGT=$(mktemp)

testcase_cleanup() { rm -f "$SRC" "$TGT"; }

echo '{"start": "0123456789", "middle": "0123456789", "extend": "0123456789"}' >"$SRC"

ffs --source json --target json -m "$MNT" "$SRC" >"$TGT" &
PID=$!
"$WAITFOR" mount "$MNT"

fallocate -l 4 "$MNT"/start || fail fallocate_start
fallocate -o 3 -l 4 "$MNT"/middle || fail fallocate_middle
fallocate -l 14 "$MNT"/extend || fail fallocate_extend

[ "$(cat "$MNT"/start)" = "0123456789" ] || fail start
[ "$(cat "$MNT"/middle)" = "0123456789" ] || fail middle
[ "$(wc -c <"$MNT"/extend)" -eq 14 ] || fail extend

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
kill -0 $PID >/dev/null 2>&1 && fail process

grep '"start": *"0123456789"' "$TGT" >/dev/null || fail saved_start
grep '"middle": *"0123456789"' "$TGT" >/dev/null || fail saved_middle
grep '"extend": *"0123456789\\n\\u0000\\u0000\\u0000"' "$TGT" >/dev/null || fail saved_extend

rmdir "$MNT" || fail mount
testcase_cleanup
