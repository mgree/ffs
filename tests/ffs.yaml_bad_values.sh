#!/bin/sh

# bad YAML values are errors when mounting and when reloading

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

cd "$D"
echo 'a: !!int foo' >data.yaml
ffs data.yaml 2>err &
PID=$!
"$WAITFOR" exit $PID || fail "mounted a bad file"
wait $PID && fail status
grep "Unable to read data.yaml as yaml: " err >/dev/null || fail message
[ -e data ] && fail "left a mountpoint"
[ "$(cat data.yaml)" = 'a: !!int foo' ] || fail "changed the input"

echo 'a: !!int 1' >data.yaml
ffs --no-output data.yaml 2>err &
PID=$!
"$WAITFOR" mount "$MNT"
[ "$(cat "$MNT"/a)" = 1 ] || fail mount

# keep what we had
echo 'a: !!int foo' >data.yaml
kill -USR1 $PID
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20
do
    grep "Unable to reload.*data.yaml as yaml" err >/dev/null && break
    sleep 0.2
done
grep "Unable to reload.*data.yaml as yaml" err >/dev/null || fail "reload message"
[ "$(cat "$MNT"/a)" = 1 ] || fail reload

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
wait $PID || fail "exit status"

cd /
rm -r "$D" || fail cleanup
