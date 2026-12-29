#!/bin/sh

# names that can't be filenames don't clash with other fields, and names that
# can't be fields are errors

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

IN='{"":"empty",".":"dot","_":"real empty","_.":"real dot","a/b":"slash","a_SLASH_b":"real slash","n\u0000":"nul","n_NUL_":"real nul"}'
printf '%s\n' "$IN" >in.json
unpack --into dir in.json || fail unpack
[ "$(ls -A dir | LC_ALL=C sort | tr '\n' ' ')" = "_ _. _._ __ a_SLASH_b a_SLASH_b_ n_NUL_ n_NUL__ " ] || fail ls
[ "$(cat dir/_)" = "real empty" ] || fail real_empty
[ "$(cat dir/__)" = "empty" ] || fail empty
[ "$(cat dir/_.)" = "real dot" ] || fail real_dot
[ "$(cat dir/_._)" = "dot" ] || fail dot
[ "$(cat dir/a_SLASH_b)" = "real slash" ] || fail real_slash
[ "$(cat dir/a_SLASH_b_)" = "slash" ] || fail slash
[ "$(cat dir/n_NUL_)" = "real nul" ] || fail real_nul
[ "$(cat dir/n_NUL__)" = "nul" ] || fail nul
[ "$(pack dir)" = "$IN" ] || fail pack

unpack --munge filter --into filtered in.json || fail filter_status
[ "$(ls -A filtered | LC_ALL=C sort | tr '\n' ' ')" = "_ _. a_SLASH_b n_NUL_ " ] || fail filter

pack_fails() {
    pack "$1" >/dev/null 2>err
    [ $? -eq 1 ] || fail "$2: status"
    grep "$3" err >/dev/null || fail "$2: message"
}

# not every filesystem allows these
mkdir latin1
if touch "$(printf 'latin1/caf\351')" 2>/dev/null
then
    pack_fails latin1 filename "latin1/caf.* isn't valid UTF-8"
fi

if command -v setfattr >/dev/null 2>&1
then
    mkdir attrs
    echo contents >attrs/file
    setfattr -n user.original_name -v 0xff attrs/file || fail setfattr1
    pack_fails attrs original_name "attrs/file.*user.original_name.* isn't valid UTF-8"
    setfattr -x user.original_name attrs/file || fail setfattr2
    setfattr -n user.type -v 0xff attrs/file || fail setfattr3
    pack_fails attrs type "unknown type.*attrs/file"
fi

cd /
rm -r "$D" || fail cleanup
