#!/bin/sh

# names that can't be filenames don't clash with other fields

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

mkdir "$MNT"
IN='{"":"empty",".":"dot","_":"real empty","_.":"real dot","a/b":"slash","a_SLASH_b":"real slash","n\u0000":"nul","n_NUL_":"real nul"}'
printf '%s\n' "$IN" >"$D"/in.json
ffs -m "$MNT" -o "$D"/out.json "$D"/in.json &
PID=$!
"$WAITFOR" mount "$MNT"
[ "$(ls -A "$MNT" | LC_ALL=C sort | tr '\n' ' ')" = "_ _. _._ __ a_SLASH_b a_SLASH_b_ n_NUL_ n_NUL__ " ] || fail ls
[ "$(cat "$MNT"/_)" = "real empty" ] || fail real_empty
[ "$(cat "$MNT"/__)" = "empty" ] || fail empty
[ "$(cat "$MNT"/_.)" = "real dot" ] || fail real_dot
[ "$(cat "$MNT"/_._)" = "dot" ] || fail dot
[ "$(cat "$MNT"/a_SLASH_b)" = "real slash" ] || fail real_slash
[ "$(cat "$MNT"/a_SLASH_b_)" = "slash" ] || fail slash
[ "$(cat "$MNT"/n_NUL_)" = "real nul" ] || fail real_nul
[ "$(cat "$MNT"/n_NUL__)" = "nul" ] || fail nul

# nothing gets lost when we save a change
echo "new dot" >"$MNT"/_._
IN=$(printf '%s' "$IN" | sed 's/"dot"/"new dot"/')
"$WAITFOR" umount "$MNT" || fail unmount1
"$WAITFOR" exit $PID
[ "$(cat "$D"/out.json)" = "$IN" ] || fail saved

ffs --munge filter -m "$MNT" -o "$D"/out.json "$D"/in.json &
PID=$!
"$WAITFOR" mount "$MNT"
[ "$(ls -A "$MNT" | LC_ALL=C sort | tr '\n' ' ')" = "_ _. a_SLASH_b n_NUL_ " ] || fail filter
"$WAITFOR" umount "$MNT" || fail unmount2
"$WAITFOR" exit $PID

testcase_cleanup
