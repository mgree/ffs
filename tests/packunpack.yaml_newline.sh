#!/bin/sh

# YAML output ends with a newline, so that documents can be concatenated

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

printf -- '---\n- 1\n- 2\n' >expected.yaml
unpack --into list expected.yaml || fail unpack
pack -t yaml list >out.yaml || fail pack
cmp expected.yaml out.yaml || fail newline

pack -t yaml list >>out.yaml || fail pack2
unpack --into both out.yaml || fail unpack2
[ "$(pack -t json both)" = '[[1,2],[1,2]]' ] || fail concatenated

cd /
rm -r "$D" || fail cleanup
