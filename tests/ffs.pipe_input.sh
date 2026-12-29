#!/bin/sh

# pipes have no length, but that doesn't mean they're empty

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

mkdir "$MNT"
mkfifo "$D"/pipe
echo '{"a":1}' >"$D"/pipe &
ffs -t json -m "$MNT" -o "$D"/out.json "$D"/pipe &
PID=$!
"$WAITFOR" mount "$MNT"
[ "$(cat "$MNT"/a)" = 1 ] || fail read
"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
[ "$(cat "$D"/out.json)" = '{"a":1}' ] || fail saved

testcase_cleanup
