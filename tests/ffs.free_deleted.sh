#!/bin/sh

# deleted files don't use memory, unless they're still open

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/mnt
testcase_cleanup() { rm -rf "$D"; }

mkdir "$MNT"
echo '{"keep": "k", "open": "still here", "over": "still here, too", "dir": {}}' >"$D"/in.json
ffs -o "$D"/out.json -m "$MNT" "$D"/in.json &
PID=$!
"$WAITFOR" mount "$MNT"

exec 3<"$MNT"/open 4<"$MNT"/over
rm "$MNT"/open
echo new >"$MNT"/new
mv "$MNT"/new "$MNT"/over
rmdir "$MNT"/dir

# 200MB in all
head -c 10000000 /dev/zero | tr '\0' a >"$D"/big
for _ in 1 2 3 4 5 6 7 8 9 10
do
    cp "$D"/big "$MNT"/deleted || fail cp1
    rm "$MNT"/deleted
    cp "$D"/big "$MNT"/tmp || fail cp2
    mv "$MNT"/tmp "$MNT"/replaced
done
echo small >"$MNT"/tmp
mv "$MNT"/tmp "$MNT"/replaced

KB=$(ps -o rss= -p $PID)
[ "$KB" -lt 100000 ] || fail "memory: $KB KB"

[ "$(cat <&3)" = "still here" ] || fail open
[ "$(cat <&4)" = "still here, too" ] || fail over
exec 3<&- 4<&-
[ "$(cat "$MNT"/over)" = new ] || fail new

"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
wait $PID || fail status

[ "$(cat "$D"/out.json)" = '{"keep":"k","over":"new","replaced":"small"}' ] || fail out

rm -r "$D" || fail cleanup
