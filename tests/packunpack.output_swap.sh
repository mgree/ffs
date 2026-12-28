#!/bin/sh

# output files are replaced only once the new contents are complete

fail() {
    echo FAILED: $1
    if [ "$D" ]
    then
        cd /
        chmod u+w "$D"/readonly
        rm -r "$D"
    fi
    exit 1
}

D=$(mktemp -d)
cd "$D"
mkdir readonly named list
echo new >named/name
echo elt >list/0

contains() { [ "$(cat "$1")" = "$2" ]; }
mode() { ls -l "$1" | cut -c1-10; }
no_temps() { ! ls -A . readonly named | grep -q '\.ffs-'; }

NEW='{"name":"new"}'

# new file, with ordinary permissions
touch ordinary
pack -o out.json named || fail new_status
contains out.json "$NEW" || fail new
[ "$(mode out.json)" = "$(mode ordinary)" ] || fail new_mode

# existing file: permissions survive, and it's a new file
echo old >out.json
chmod 640 out.json
OLD=$(ls -i out.json)
exec 3<out.json
pack -o out.json named || fail replace_status
contains out.json "$NEW" || fail replace
[ "$(mode out.json)" = "-rw-r-----" ] || fail replace_mode
[ "$(ls -i out.json)" != "$OLD" ] || fail replace_swap
[ "$(cat <&3)" = old ] || fail replace_reader
exec 3<&-

# if the temporary file's name is taken, we use another (`exec` keeps the PID)
echo precious >precious
OLD=$(ls -i out.json)
sh -c 'ln -s precious .out.json.ffs-$$-0; echo stale >.out.json.ffs-$$-1; exec pack -o out.json named' || fail taken_status
contains out.json "$NEW" || fail taken
[ "$(ls -i out.json)" != "$OLD" ] || fail taken_swap
contains precious precious || fail taken_symlink
[ "$(cat .out.json.ffs-*-1)" = stale ] || fail taken_stale
[ "$(ls -A | grep -c '\.ffs-')" -eq 2 ] || fail taken_temps
rm .out.json.ffs-*

# extended attributes survive, too
if command -v setfattr >/dev/null 2>&1
then
    setfattr -n user.keep -v me out.json || fail setfattr
    pack -o out.json named || fail xattr_status
    [ "$(getfattr --only-values -n user.keep out.json)" = me ] || fail xattr
fi

# the directory's default ACL is for new files, not the ones we replace
mkdir acl
if command -v setfacl >/dev/null 2>&1 && setfacl -d -m u:65534:rw acl 2>/dev/null
then
    echo old >acl/out.json
    setfacl -b acl/out.json
    chmod 660 acl/out.json
    OLD=$(ls -i acl/out.json)
    getfacl -n acl/out.json >expected.acl
    pack -o acl/out.json named || fail acl_status
    contains acl/out.json "$NEW" || fail acl_contents
    [ "$(ls -i acl/out.json)" != "$OLD" ] || fail acl_swap
    getfacl -n acl/out.json | diff expected.acl - || fail acl_inherited

    # but a file's own ACL survives
    setfacl -m u:65533:r acl/out.json
    getfacl -n acl/out.json >expected.acl
    pack -o acl/out.json named || fail acl_own_status
    getfacl -n acl/out.json | diff expected.acl - || fail acl_own
fi

# read-only files stay that way
echo old >protected.json
chmod 400 protected.json
if ! [ -w protected.json ]
then
    pack -o protected.json named 2>err && fail protected_status
    grep -q "Unable to open protected.json" err || fail protected_msg
    chmod 600 protected.json
    contains protected.json old || fail protected
fi

# symlinks still point to the file, whether or not it exists
echo old >target.json
ln -s target.json link.json
pack -o link.json named || fail symlink_status
[ -L link.json ] || fail symlink
contains target.json "$NEW" || fail symlink_target
mkdir links
ln -s ../link.json links/first.json
ln -s "$D"/links/first.json links/second.json
echo old >target.json
OLD=$(ls -i target.json)
pack -o links/second.json named || fail symlinks_status
[ -L links/second.json ] && [ -L links/first.json ] && [ -L link.json ] || fail symlinks
contains target.json "$NEW" || fail symlinks_target
[ "$(ls -i target.json)" != "$OLD" ] || fail symlinks_swap
rm target.json
pack -o link.json named || fail dangling_status
[ -L link.json ] || fail dangling
contains target.json "$NEW" || fail dangling_target

# --no-swap overwrites the file, so hard links still share contents
echo a much longer line than what replaces it >hard1.json
ln hard1.json hard2.json
OLD=$(ls -i hard1.json)
pack --no-swap -o hard1.json named 2>err || fail noswap_status
contains hard1.json "$NEW" || fail noswap1
contains hard2.json "$NEW" || fail noswap2
[ "$(ls -i hard1.json)" = "$OLD" ] || fail noswap_inode
grep -q "hard links" err && fail noswap_warning
pack --no-swap -o noswap.json named || fail noswap_new_status
contains noswap.json "$NEW" || fail noswap_new

# otherwise, other hard links keep the old contents, and we say so
echo old >hard1.json
pack -o hard1.json named 2>err || fail hardlink_status
contains hard1.json "$NEW" || fail hardlink1
contains hard2.json old || fail hardlink2
grep -q "hard1.json has other hard links" err || fail hardlink_warning
pack -o hard1.json named 2>err || fail hardlink_again_status
grep -q "hard links" err && fail hardlink_again_warning

# we can write a file in a directory we can't write
echo a much longer line than what replaces it >readonly/out.json
chmod a-w readonly
pack -o readonly/out.json named || fail readonly_status
contains readonly/out.json "$NEW" || fail readonly

# failing leaves everything alone (a list isn't a TOML document)
echo old >out.toml
for f in out.toml readonly/out.json new.toml
do
    [ -e $f ] && cp $f expected
    pack -t toml -o $f list 2>err && fail failing_status
    [ -s err ] || fail failing_msg
    if [ $f = new.toml ]
    then
        ! [ -e $f ] || fail failing_new
    else
        cmp -s $f expected || fail failing_$f
    fi
done
pack --no-swap -o out.toml list 2>/dev/null && fail failing_noswap_status
contains out.toml old || fail failing_noswap

# the output can be in the directory we're packing
pack -o named/out.json named || fail inside_status
contains named/out.json "$NEW" || fail inside
rm named/out.json

# ... and our temporary file doesn't stop that from being a list
pack -o list/out.json list || fail inside_list_status
contains list/out.json '["elt"]' || fail inside_list
rm list/out.json

# not everything is a regular file
mkfifo fifo
cat fifo >from_fifo &
pack -o fifo named || fail fifo_status
wait $!
contains from_fifo "$NEW" || fail fifo
[ -p fifo ] || fail fifo_replaced
if [ -c /dev/full ]
then
    pack -o /dev/full named 2>err && fail full_status
    [ -s err ] || fail full_msg
fi

no_temps || fail temps

chmod u+w readonly
cd /
rm -r "$D" || fail cleanup
