#!/bin/sh

# YAML values that don't match their tags are errors, not files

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

rejects() {
    unpack --into out bad.yaml 2>err && fail "$1: status"
    grep "Unable to read bad.yaml as yaml: " err >/dev/null || fail "$1: message"
    [ -e out ] && fail "$1: left a directory"
}

for tag in int float bool null
do
    echo "a: !!$tag foo" >bad.yaml
    rejects $tag
done
printf 'ok: 1\nb:\n  - null\n  - {c: !!float foo}\n' >bad.yaml
rejects nested
printf 'a: 1\n---\nb: !!bool foo\n' >bad.yaml
rejects document
echo 'a: &x [1, *x]' >bad.yaml
rejects recursive

# tags that match, or that we don't know, are fine
cat >good.yaml <<'END'
int: !!int 42
"null": !!null ~
custom: !custom foo
text: bad YAML value
twice: [&x [1], *x]
END
unpack --into good good.yaml || fail good
[ "$(pack -t json good)" = '{"custom":"foo","int":42,"null":null,"text":"bad YAML value","twice":[[1],[1]]}' ] || fail contents

cd /
rm -r "$D" || fail cleanup
