#!/bin/sh

# files bigger than a single FUSE read request should be readable

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
SRC=$(mktemp)
EXP=$(mktemp)
GOT=$(mktemp)

testcase_cleanup() { rm -f "$SRC" "$EXP" "$GOT"; }

# ~3MB, and different at every offset, so misplaced chunks are noticed
seq -s , 1 450000 >"$EXP"
printf '{"big": "%s"}' "$(cat "$EXP")" >"$SRC"

ffs --no-output --source json -m "$MNT" "$SRC" &
PID=$!
"$WAITFOR" mount "$MNT"

cat "$MNT"/big >"$GOT" || fail read
cmp "$EXP" "$GOT" || fail contents

# start in the middle
tail -c 1000000 "$EXP" >"$GOT"
tail -c 1000000 "$MNT"/big | cmp - "$GOT" || fail tail

# O_DIRECT sends reads past the end of the file to ffs
dd if="$MNT"/big of="$GOT" iflag=direct bs=4096 skip=2048 count=1 2>/dev/null || fail past_eof
[ -s "$GOT" ] && fail past_eof_nonempty
kill -0 $PID >/dev/null 2>&1 || fail died

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
kill -0 $PID >/dev/null 2>&1 && fail process

rmdir "$MNT" || fail mount
testcase_cleanup
