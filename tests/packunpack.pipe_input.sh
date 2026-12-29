#!/bin/sh

# pipes have no length, but that doesn't mean they're empty

fail() {
    echo FAILED: $1
    if [ "$D" ]
    then
        cd /
        rm -r "$D"
    fi
    exit 1
}

D=$(mktemp -d)
cd "$D"

mkfifo pipe
echo '{"a":1}' >pipe &
unpack -t json --into full pipe || fail full_status
[ "$(cat full/a)" = 1 ] || fail full

: >pipe &
unpack -t json --into empty pipe || fail empty_status
[ -z "$(ls empty)" ] || fail empty

: >pipe &
unpack --strict -t json --into strict pipe 2>/dev/null && fail strict

cd /
rm -r "$D" || fail cleanup
