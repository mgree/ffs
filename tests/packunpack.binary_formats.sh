#!/bin/sh

# binary files are saved as base64 strings, even if the base64 looks like
# something else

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

mkdir dir
printf '\377\000\001' >dir/bytes
printf '\327\155\370' >dir/number
printf '\266\273\236' >dir/bool
printf '\377' >dir/padded

JSON='{"bool":"true","bytes":"/wAB","number":"1234","padded":"/w=="}'
[ "$(pack -t json dir)" = "$JSON" ] || fail json

cat >expected.toml <<'END'
bool = "true"
bytes = "/wAB"
number = "1234"
padded = "/w=="
END
pack -t toml dir | diff expected.toml - || fail toml

pack -t yaml dir >out.yaml || fail yaml_status
cat >expected.yaml <<'END'
---
bool: "true"
bytes: "/wAB"
number: "1234"
padded: "/w=="
END
diff expected.yaml out.yaml || fail yaml

# they're all still strings when we read them back
unpack --into dir2 out.yaml || fail unpack
[ "$(pack -t json dir2)" = "$JSON" ] || fail roundtrip

cd /
rm -r "$D" || fail cleanup
