#!/bin/sh

# stopping ffs with a signal should save and unmount

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
testcase_cleanup() { rm -rf "$D"; }

cd "$D"
MNT="$D"/data

# we check for warnings, so leave out debugging output (run_tests.sh turns it on)
unset RUST_LOG

# shells start background jobs ignoring SIGINT, so undo that
start() {
    echo '{"name": "old"}' >data.json
    env --default-signal=INT ffs -i data.json 2>err &
    PID=$!
    "$WAITFOR" mount "$MNT"
}

for sig in INT TERM HUP
do
    start
    echo "new $sig" >"$MNT"/name
    kill -$sig $PID
    "$WAITFOR" exit $PID
    wait $PID
    [ $? -eq 0 ] || fail "status_$sig"
    grep "new $sig" data.json >/dev/null || fail "save_$sig"
    [ -e "$MNT" ] && fail "cleanup_$sig"
    [ -s err ] && fail "stderr_$sig"
done

# if the filesystem is in use, wait...
start
exec 3>>"$MNT"/name
kill -TERM $PID
sleep 1.5
kill -0 $PID 2>/dev/null || fail inuse_exited
mountpoint -q "$MNT" && fail inuse_mounted
grep "Interrupt again" err >/dev/null || fail inuse_message
echo more >&3 || fail inuse_write

# ...until signaled again
kill -TERM $PID
"$WAITFOR" exit $PID
wait $PID
[ $? -eq 1 ] || fail twice_status
exec 3>&-
grep "more" data.json >/dev/null || fail twice_save
[ -e "$MNT" ] && fail twice_cleanup

# signals ignored from the start stay ignored, as with nohup
echo '{"name": "old"}' >data.json
(trap '' HUP; exec ffs -i data.json) &
PID=$!
"$WAITFOR" mount "$MNT"
kill -HUP $PID
sleep 0.5
mountpoint -q "$MNT" || fail ignored_unmounted
[ "$(cat "$MNT"/name)" = "old" ] || fail ignored
"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID

cd - >/dev/null
testcase_cleanup
