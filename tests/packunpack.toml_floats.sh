#!/bin/sh

# only TOML's own names for special floats are floats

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
for s in 1.5 1e999 inf -inf +nan Nan infinity +INF
do
    echo "$s" >"dir/$s"
done

cat >expected.toml <<'END'
"+INF" = "+INF"
"+nan" = nan
-inf = -inf
"1.5" = 1.5
1e999 = "1e999"
Nan = "Nan"
inf = inf
infinity = "infinity"
END
pack -t toml dir | diff expected.toml - || fail auto

cd /
rm -r "$D" || fail cleanup
