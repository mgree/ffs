#!/bin/sh

# SIGUSR2 saves without unmounting

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

if command -v setfattr >/dev/null 2>&1
then
    settype() { setfattr -n user.type -v "$1" "$2"; }
else
    echo "you must have setfattr (try installing the \`attr\` package)" >&2
    exit 1
fi

# signals are asynchronous, so try for a few seconds
eventually() {
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20
    do
        "$@" 2>/dev/null && return 0
        sleep 0.2
    done
    return 1
}
contains() { [ "$(cat "$1")" = "$2" ]; }

cd "$D"

# in place, more than once
echo '{"name": "old", "n": 1}' >data.json
ffs -i data.json &
PID=$!
"$WAITFOR" mount "$MNT"
echo new >"$MNT"/name
kill -USR2 $PID
eventually contains data.json '{"n":1,"name":"new"}' || fail save1
mountpoint -q "$MNT" || fail mounted
echo newer >"$MNT"/name
kill -USR2 $PID
eventually contains data.json '{"n":1,"name":"newer"}' || fail save2

# changing just a type counts as a change
settype string "$MNT"/n || fail settype
"$WAITFOR" umount "$MNT" || fail unmount1
"$WAITFOR" exit $PID
wait $PID || fail status1
contains data.json '{"n":"1","name":"newer"}' || fail save_type

# stdout: a copy per signal, and nothing extra on unmount if nothing changed
mkdir data
ffs -m data data.json >out &
PID=$!
"$WAITFOR" mount "$MNT"
kill -USR2 $PID
eventually contains out '{"n":"1","name":"newer"}' || fail stdout1
kill -USR2 $PID
eventually contains out '{"n":"1","name":"newer"}{"n":"1","name":"newer"}' || fail stdout2
"$WAITFOR" umount "$MNT" || fail unmount2
"$WAITFOR" exit $PID
wait $PID || fail status2
contains out '{"n":"1","name":"newer"}{"n":"1","name":"newer"}' || fail stdout3

# when saving fails, keep going, and we can try again
mkdir dir
ffs -m data -o dir/out.json data.json 2>err &
PID=$!
"$WAITFOR" mount "$MNT"
rmdir dir
echo newest >"$MNT"/name
kill -USR2 $PID
eventually grep "Unable to save.*dir/out.json" err >/dev/null || fail error
contains "$MNT"/name newest || fail working
mkdir dir
kill -USR2 $PID
eventually contains dir/out.json '{"n":"1","name":"newest"}' || fail retry

# don't claim success if the last save fails
echo unsaveable >"$MNT"/name
rm -r dir
"$WAITFOR" umount "$MNT" || fail unmount3
"$WAITFOR" exit $PID
wait $PID
[ $? -eq 1 ] || fail status3

# YAML documents don't run together
echo '[1, 2]' >list.json
ffs -t yaml -m data list.json >out.yaml &
PID=$!
"$WAITFOR" mount "$MNT"
printf -- '---\n- 1\n- 2\n' >one.yaml
kill -USR2 $PID
eventually cmp -s one.yaml out.yaml || fail yaml1
cat one.yaml one.yaml >two.yaml
kill -USR2 $PID
eventually cmp -s two.yaml out.yaml || fail yaml2
"$WAITFOR" umount "$MNT" || fail unmount4
"$WAITFOR" exit $PID

# don't wait for something to read a named pipe
mkfifo fifo
echo '{"name": "old"}' >data.json
ffs -m data -o fifo data.json 2>err &
PID=$!
"$WAITFOR" mount "$MNT"
kill -USR2 $PID
if ! eventually grep "Unable to save.*nothing is reading" err >/dev/null
then
    cat fifo >/dev/null & # so that ffs isn't stuck
    fail fifo_error
fi
contains "$MNT"/name old || fail fifo_working
cat fifo >from_fifo &
CAT=$!
# we don't know when `cat` is ready
save_to_fifo() { kill -USR2 $PID; sleep 0.1; [ -s from_fifo ]; }
eventually save_to_fifo || fail fifo
wait $CAT
grep -F '{"name":"old"}' from_fifo >/dev/null || fail fifo_contents
# ... except when unmounting
echo new >"$MNT"/name
"$WAITFOR" umount "$MNT" || fail unmount5
[ "$(cat fifo)" = '{"name":"new"}' ] || fail fifo_last
"$WAITFOR" exit $PID
wait $PID || fail status5

# The output can overlap with the mountpoint. If we get this wrong, ffs waits for
# itself, which even SIGKILL won't stop.
fail_overlap() {
    DEV=$(awk -v mnt="$MNT" '$5 == mnt { sub(/.*:/, "", $3); print $3 }' /proc/self/mountinfo)
    [ "$DEV" ] && echo 1 >/sys/fs/fuse/connections/"$DEV"/abort
    fail "$1"
}
MNT="$D"/overlap

# relative paths still lead to the directory we've covered, so we can save
covered() {
    mkdir "$MNT"
    echo '{"name": "old"}' >"$MNT"/data.json
    ln -s data.json "$MNT"/link.json
    cd "$MNT"
    ffs -m . "$@" 2>"$D"/err &
    PID=$!
    "$WAITFOR" mount "$MNT"
    echo new >"$MNT"/name
    kill -USR2 $PID
    eventually contains ./data.json '{"name":"new"}' || fail_overlap "covered_save: $*"
    [ -L link.json ] || fail "covered_link: $*"
    contains "$MNT"/name new || fail "covered_working: $*"
    [ -e "$MNT"/data.json ] && fail "covered_mounted: $*"
    cd "$D"
    "$WAITFOR" umount "$MNT" || fail "covered_unmount: $*"
    "$WAITFOR" exit $PID
    wait $PID || fail "covered_status: $*"
    contains "$MNT"/data.json '{"name":"new"}' || fail "covered_saved: $*"
    rm -r "$MNT"
}
covered -i data.json
covered -i --no-swap data.json
covered -i link.json

# paths that go through the mountpoint don't work until we unmount
through() {
    saved="$1"
    shift
    mkdir "$MNT"
    echo '{"name": "old"}' >"$MNT"/data.json
    ffs -m overlap "$@" overlap/data.json 2>err &
    PID=$!
    "$WAITFOR" mount "$MNT"
    echo new >"$MNT"/name
    kill -USR2 $PID
    eventually grep "Unable to save.*under the mountpoint" err >/dev/null || fail_overlap "through_error: $*"
    contains "$MNT"/name new || fail "through_working: $*"
    "$WAITFOR" umount "$MNT" || fail "through_unmount: $*"
    "$WAITFOR" exit $PID
    wait $PID || fail "through_status: $*"
    contains "$MNT"/"$saved" '{"name":"new"}' || fail "through_saved: $*"
    rm -r "$MNT"
}
through data.json -i
through data.json -i --no-swap
through new.json -o "$MNT"/new.json
ln -s overlap/new.json link.json # dangling
through new.json -o link.json

# ... even if we don't get as far as the file
mkdir "$MNT"
ffs -m overlap -o overlap/missing/out.json data.json 2>err &
PID=$!
"$WAITFOR" mount "$MNT"
kill -USR2 $PID
eventually grep "Unable to save.*missing/out.json" err >/dev/null || fail_overlap missing_error
"$WAITFOR" umount "$MNT" || fail missing_unmount
"$WAITFOR" exit $PID
rm -r "$MNT"

# being next to the mountpoint is fine
mkdir overlap
echo '{"name": "old"}' >overlap.json
ffs -i -m overlap overlap.json &
PID=$!
"$WAITFOR" mount "$MNT"
echo new >"$MNT"/name
kill -USR2 $PID
eventually contains overlap.json '{"name":"new"}' || fail beside
"$WAITFOR" umount "$MNT" || fail unmount6
"$WAITFOR" exit $PID

cd - >/dev/null
testcase_cleanup
