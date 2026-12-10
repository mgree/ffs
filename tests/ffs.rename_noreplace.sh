#!/bin/sh

WAITFOR="$(cd ../utils; pwd)/waitfor"
RENAMEAT2="$(cd ../utils; pwd)/renameat2"
. ./fail.def

MNT=$(mktemp -d)
OUT=$(mktemp)
EXP=$(mktemp)
LOG=$(mktemp)

testcase_cleanup() { rm -f "$OUT" "$EXP" "$LOG"; }

printf '{"eyes":2,"fingernails":10,"human":true,"nom":"Michael Greenberg"}' >"$EXP"

# log calls so we can check the flags really reach ffs
ffs -d -m "$MNT" -o "$OUT" --target json ../json/object.json 2>"$LOG" &
PID=$!
"$WAITFOR" mount "$MNT"

# can't clobber an existing file (NB the kernel answers this one itself)...
[ "$("$RENAMEAT2" noreplace "$MNT"/name "$MNT"/eyes 2>&1)" = EEXIST ] || fail clobber
[ "$(cat "$MNT"/eyes)" = 2 ] || fail eyes
[ "$(cat "$MNT"/name)" = "Michael Greenberg" ] || fail name

# ...but a fresh name is fine
"$RENAMEAT2" noreplace "$MNT"/name "$MNT"/nom || fail fresh
[ -e "$MNT"/name ] && fail stale

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID || fail process

diff "$OUT" "$EXP" || fail diff
grep -q "rename{.*flags=RenameFlags(RENAME_NOREPLACE)" "$LOG" || fail "RENAME_NOREPLACE never reached ffs"

rmdir "$MNT" || fail mount
rm "$OUT" "$EXP" "$LOG"
