#!/bin/sh

# SIGUSR1 reloads the input

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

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
# is there a new error (matching $1)?
reported() { grep "Unable to reload.*$1" "$D"/err >/dev/null; }
reload_fails() {
    : >"$D"/err
    kill -USR1 $PID
    eventually reported "$1" || fail "$2: no error"
    kill -0 $PID 2>/dev/null || fail "$2: died"
}

cd "$D"
echo '{"name": "old", "gone": "x", "dir": {"a": "1", "sub": {"deep": "old"}}, "kind": "file"}' >data.json
ffs -o out.json data.json -m "$(mkdir data; echo data)" 2>>err &
PID=$!
"$WAITFOR" mount "$MNT"

# get the kernel to cache everything
find "$MNT" -type f -exec cat {} + >/dev/null
exec 3<"$MNT"/dir/sub/deep

echo '{"name": "new and longer", "dir": {"b": "2", "sub": {"deep": "new"}}, "kind": {"is": "dir"}}' >data.json
kill -USR1 $PID
eventually contains "$MNT"/name "new and longer" || fail name
contains "$MNT"/dir/sub/deep new || fail deep
contains "$MNT"/kind/is dir || fail kind
[ -e "$MNT"/gone ] && fail gone
case $(ls "$MNT") in
    (dir*kind*name) ;;
    (*) fail ls;;
esac
[ "$(ls "$MNT"/dir | tr '\n' ' ')" = "b sub " ] || fail lsdir
exec 3<&-

# if we can't reload, keep what we have
echo '{"name": ' >data.json
reload_fails "json" syntax
echo '"just a string"' >data.json
reload_fails "must be a directory" root
rm data.json
reload_fails "No such file" missing
mkfifo data.json
reload_fails "regular file" fifo
rm data.json
contains "$MNT"/name "new and longer" || fail kept

# don't throw away changes
echo '{"name": "newest"}' >data.json
echo mine >"$MNT"/name
reload_fails "unsaved changes" unsaved
contains "$MNT"/name mine || fail unsaved_kept

# but it's okay once they're saved
kill -USR2 $PID
eventually grep mine out.json >/dev/null || fail saved
kill -USR1 $PID
eventually contains "$MNT"/name newest || fail newest

# what we reloaded is what we save
"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
wait $PID || fail status
[ "$(cat out.json)" = '{"name":"newest"}' ] || fail output

# can't reload stdin
echo '{"name": "old"}' | ffs --no-output -m "$MNT" 2>err &
"$WAITFOR" mount "$MNT"
PID=$!
reload_fails "no input file" stdin
contains "$MNT"/name old || fail stdin_kept
"$WAITFOR" umount "$MNT" || fail unmount2
"$WAITFOR" exit $PID

# empty files work just like they do on startup
echo '{"name": "old"}' >data.json
ffs --no-output -m "$MNT" data.json &
PID=$!
"$WAITFOR" mount "$MNT"
contains "$MNT"/name old || fail empty_before
: >data.json
kill -USR1 $PID
is_empty() { [ -z "$(ls "$MNT")" ]; }
eventually is_empty || fail empty
"$WAITFOR" umount "$MNT" || fail unmount3
"$WAITFOR" exit $PID

echo '{"name": "old"}' >data.json
ffs --strict --no-output -m "$MNT" data.json 2>err &
PID=$!
"$WAITFOR" mount "$MNT"
: >data.json
reload_fails "json" strict_empty
contains "$MNT"/name old || fail strict_kept
"$WAITFOR" umount "$MNT" || fail unmount4
"$WAITFOR" exit $PID

cd - >/dev/null
testcase_cleanup
