#!/bin/sh

# writing part of a file shouldn't truncate the rest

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

printf 'AB' | dd of="$MNT"/start conv=notrunc 2>/dev/null || fail write_start
printf 'AB' | dd of="$MNT"/middle bs=1 seek=4 conv=notrunc 2>/dev/null || fail write_middle
printf 'ABCD' | dd of="$MNT"/extend bs=4 seek=2 conv=notrunc 2>/dev/null || fail write_extend

[ "$(cat "$MNT"/start)" = "AB23456789" ] || fail start
[ "$(cat "$MNT"/middle)" = "0123AB6789" ] || fail middle
[ "$(cat "$MNT"/extend)" = "01234567ABCD" ] || fail extend

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
kill -0 $PID >/dev/null 2>&1 && fail process

# what we save matters most (and can't come from the kernel's cache)
grep '"start": *"AB23456789"' "$TGT" >/dev/null || fail saved_start
grep '"middle": *"0123AB6789"' "$TGT" >/dev/null || fail saved_middle
grep '"extend": *"01234567ABCD"' "$TGT" >/dev/null || fail saved_extend

rmdir "$MNT" || fail mount
testcase_cleanup
