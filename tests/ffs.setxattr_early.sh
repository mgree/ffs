#!/bin/sh

# setting an attribute works as soon as we've mounted, even if ffs is still
# starting up

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

if ! command -v setfattr >/dev/null 2>&1
then
    echo "you must have setfattr (try installing the \`attr\` package)" >&2
    exit 1
fi

MNT=$(mktemp -d)

# Until ffs mounts, we'll be setting attributes on the directory itself.
if ! setfattr -n user.type -v list "$MNT" 2>/dev/null
then
    echo "skipping: no extended attributes on $MNT"
    rmdir "$MNT"
    exit 0
fi

for _ in 1 2 3 4 5 6 7 8 9 10
do
    ffs --no-output -m "$MNT" ../json/object.json &
    PID=$!

    # don't wait for the mount: some of these should come while ffs is starting
    tries=0
    while [ $tries -lt 40 ]
    do
        setfattr -n user.type -v list "$MNT" || fail setfattr
        tries=$((tries + 1))
    done

    "$WAITFOR" mount "$MNT" || fail mount
    "$WAITFOR" umount "$MNT" || fail unmount
    "$WAITFOR" exit $PID || fail process
done

rmdir "$MNT" || fail cleanup
