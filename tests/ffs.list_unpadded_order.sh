#!/bin/sh

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
OUT=$(mktemp)
EXP=$(mktemp)

testcase_cleanup() { rm -f "$OUT" "$EXP"; }

# with --unpadded, element 10 is named '10', which sorts before '2' as a
# string; lists must still save in numeric order
printf '[0,1,2,3,4,5,6,7,8,9,10]' >"$EXP"

ffs --unpadded -m "$MNT" -o "$OUT" "$EXP" &
PID=$!
"$WAITFOR" mount "$MNT"

# a new element named 11 goes at the end, too
echo 11 >"$MNT"/11 || fail add

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID || fail process

[ "$(cat "$OUT")" = '[0,1,2,3,4,5,6,7,8,9,10,11]' ] || fail order

rmdir "$MNT" || fail mount
rm "$OUT" "$EXP"
