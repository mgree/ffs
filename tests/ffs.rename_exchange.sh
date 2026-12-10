#!/bin/sh

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

MNT=$(mktemp -d)
OUT=$(mktemp)
EXP=$(mktemp)
LOG=$(mktemp)

testcase_cleanup() { rm -f "$OUT" "$EXP" "$LOG"; }

printf '{"eyes":"Michael Greenberg","fingernails":{"x":true},"human":"hi","name":2,"sub":10}' >"$EXP"

# make sure this mv can exchange at all (GNU coreutils >= 9.5, or uutils)
CHK=$(mktemp -d)
touch "$CHK"/a "$CHK"/b
mv -T --exchange "$CHK"/a "$CHK"/b || { rm -r "$CHK"; fail "mv --exchange unsupported"; }
rm -r "$CHK"

# log calls so we can check the flags really reach ffs
ffs -d -m "$MNT" -o "$OUT" --target json ../json/object.json 2>"$LOG" &
PID=$!
"$WAITFOR" mount "$MNT"

mkdir "$MNT"/sub || fail mkdir
echo hi >"$MNT"/sub/x || fail echo

# both names must exist
mv -T --exchange "$MNT"/name "$MNT"/nope 2>/dev/null && fail missing
[ -e "$MNT"/nope ] && fail nope

# swap two files (types go with the values)
mv -T --exchange "$MNT"/name "$MNT"/eyes || fail swap
[ "$(cat "$MNT"/name)" = 2 ] || fail name
[ "$(cat "$MNT"/eyes)" = "Michael Greenberg" ] || fail eyes

# swap across directories
mv -T --exchange "$MNT"/human "$MNT"/sub/x || fail across
[ "$(cat "$MNT"/human)" = hi ] || fail human
[ "$(cat "$MNT"/sub/x)" = true ] || fail x

# swap a file and a directory
mv -T --exchange "$MNT"/fingernails "$MNT"/sub || fail filedir
[ -d "$MNT"/fingernails ] || fail fingernails
[ "$(cat "$MNT"/sub)" = 10 ] || fail sub

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID || fail process

diff "$OUT" "$EXP" || fail diff
grep -q "rename{.*flags=RenameFlags(RENAME_EXCHANGE)" "$LOG" || fail "RENAME_EXCHANGE never reached ffs"

rmdir "$MNT" || fail mount
rm "$OUT" "$EXP" "$LOG"
