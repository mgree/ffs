#!/bin/sh

# in TOML, simple values come before subtables, and only arrays of tables get
# [[headers]]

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

cat >in.json <<'END'
{
  "a": {"deep": {"x": "1"}, "simple": "2"},
  "b": [{"n": "1", "sub": {"y": true}}, {}, {"n": "2", "subs": [{"z": "0"}]}],
  "c": ["mixed", {"k": ["1", "2"], "e": {}}, []],
  "d e": {},
  "f": "last"
}
END

cat >expected.toml <<'END'
c = ["mixed", { e = {}, k = ["1", "2"] }, []]
f = "last"

[a]
simple = "2"

[a.deep]
x = "1"

[[b]]
n = "1"

[b.sub]
y = true

[[b]]

[[b]]
n = "2"

[[b.subs]]
z = "0"

["d e"]
END

unpack --into dir in.json || fail unpack
pack -t toml dir >out.toml || fail pack
diff expected.toml out.toml || fail layout

# reading it back gets the same data
unpack --into dir2 expected.toml || fail unpack2
pack -t toml dir2 | diff expected.toml - || fail roundtrip

cat >pretty.toml <<'END'
list = [
    1,
    2,
]
one = [1]
END
mkdir pretty pretty/list pretty/one
echo 1 >pretty/list/0
echo 2 >pretty/list/1
echo 1 >pretty/one/0
pack --pretty -t toml pretty | diff pretty.toml - || fail pretty

# the root has to be a table
pack -t toml pretty/list 2>err && fail list_status
grep -q "unsupported array type" err || fail list_msg

cd /
rm -r "$D" || fail cleanup
