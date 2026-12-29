#!/bin/sh

# strings that look like numbers keep their quotes in YAML, even if we never
# looked at them

WAITFOR="$(cd ../utils; pwd)/waitfor"
. ./fail.def

D=$(mktemp -d)
MNT="$D"/data
testcase_cleanup() { rm -rf "$D"; }

mkdir "$MNT"
cat >"$D"/in.yaml <<'END'
---
lazy:
  "0o17": "0o17"
list:
  - "++5"
  - 5
END
ffs -m "$MNT" -o "$D"/out.yaml "$D"/in.yaml &
PID=$!
"$WAITFOR" mount "$MNT"
[ "$(cat "$MNT"/list/0)" = "++5" ] || fail read
"$WAITFOR" umount "$MNT" || fail unmount
"$WAITFOR" exit $PID
diff "$D"/in.yaml "$D"/out.yaml || fail saved

testcase_cleanup
