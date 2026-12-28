#!/bin/sh

# --no-swap overwrites the output file, so its other hard links stay in sync

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
D=$(mktemp -d)

testcase_cleanup() { rm -r "$D"; }

echo '{"name":"old"}' >"$D"/file.json
ln "$D"/file.json "$D"/link.json

ffs -i --no-swap -m "$MNT" "$D"/file.json 2>"$D"/err &
PID=$!
"$WAITFOR" mount "$MNT"
echo both >"$MNT"/name
"$WAITFOR" umount "$MNT" || fail unmount1
"$WAITFOR" exit $PID

grep -q both "$D"/file.json || fail no_swap
grep -q both "$D"/link.json || fail no_swap_link
grep -q "hard links" "$D"/err && fail no_swap_warning

ffs -i -m "$MNT" "$D"/file.json 2>"$D"/err &
PID=$!
"$WAITFOR" mount "$MNT"
echo one >"$MNT"/name
"$WAITFOR" umount "$MNT" || fail unmount2
"$WAITFOR" exit $PID

grep -q one "$D"/file.json || fail swap
grep -q both "$D"/link.json || fail swap_link
grep -q "file.json has other hard links" "$D"/err || fail swap_warning

rmdir "$MNT" || fail mount
rm -r "$D" || fail cleanup
