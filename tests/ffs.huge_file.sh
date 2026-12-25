#!/bin/sh

# making a file too big for memory should be an error, not a crash

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
SRC=$(mktemp)
TGT=$(mktemp)

testcase_cleanup() { rm -f "$SRC" "$TGT"; }

# 4 EiB: under the kernel's limit on file sizes, but too big to ever allocate
HUGE=4611686018427387904

echo '{"truncate": "0123456789", "fallocate": "0123456789", "write": "0123456789", "edited": "no"}' >"$SRC"

ffs --source json --target json -m "$MNT" "$SRC" >"$TGT" &
PID=$!
"$WAITFOR" mount "$MNT"

# an unsaved change, which a crash would lose
echo yes >"$MNT"/edited

truncate -s $HUGE "$MNT"/truncate 2>/dev/null && fail truncate_succeeded
kill -0 $PID >/dev/null 2>&1 || fail truncate_died
fallocate -l $HUGE "$MNT"/fallocate 2>/dev/null && fail fallocate_succeeded
kill -0 $PID >/dev/null 2>&1 || fail fallocate_died
printf 'x' | dd of="$MNT"/write bs=1 seek=$HUGE conv=notrunc 2>/dev/null && fail write_succeeded
kill -0 $PID >/dev/null 2>&1 || fail write_died

for f in truncate fallocate write
do
    [ "$(cat "$MNT"/$f)" = "0123456789" ] || fail $f
done

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
kill -0 $PID >/dev/null 2>&1 && fail process

for f in truncate fallocate write
do
    grep "\"$f\": *\"0123456789\"" "$TGT" >/dev/null || fail saved_$f
done
grep '"edited": *"yes"' "$TGT" >/dev/null || fail saved_edited

rmdir "$MNT" || fail mount
testcase_cleanup
