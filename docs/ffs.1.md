% FFS(1) Version 0.2.0 | File Filesystem Documentation
% Michael Greenberg

# NAME

ffs - the file filesystem

# SYNOPSIS

| ffs \[*FLAGS*\] \[*OPTIONS*\] \[*INPUT*\]
| ffs \[*FLAGS*\] \[*OPTIONS*\] --new \[*OUTPUT*\]
| ffs *--completions* *SHELL*
| ffs \[*-h*\|*--help*\]
| ffs \[*-V*\|*--version*\]


# DESCRIPTION

*ffs*---the *f*ile *f*ile*s*ystem---lets you mount semi-structured
data as a filesystem, allowing you to work with modern formats using
familiar shell tools.

*ffs* uses filesystems in userspace (FUSE); you must have these
installed on your system to use *ffs*. 

*ffs* expects its input to be encoded in UTF-8.

## Flags

-d, --debug

: Give debug output on stderr

--eager

: Eagerly load all data on startup. *ffs*'s default behavior is to lazily load
  data on startup, which avoids preparing data that won't be read or written.

--exact

: Don't add newlines to the end of values that don't already have them
  (or strip them when loading)

-i, --in-place

: Writes the output back over the input file

--no-output

: Disables output of filesystem (normally on stdout)

--no-swap

: Overwrite an existing output file in place, instead of replacing it
  with a new file (see *--output*). Any other hard links to it get the
  new contents, too, but a crash while saving can lose the old ones.

--pretty

: Pretty-print output (may increase size)

-q, --quiet

: Quiet mode (turns off all errors and warnings, enables
  *--no-output*)

--readonly

: Mounted filesystem will be readonly

--strict

: Strictly conform to format specifications. By default, an empty
  input file is read as empty data; with *--strict*, an empty JSON
  file is a parse error.

--time

: Emit timing information on stderr in an 'event,time' format; time is in nanoseconds

--unpadded

: Don't pad the numeric names of list elements with zeroes; will not
  sort properly

--no-xattr

: Don't use extended attributes to track metadata (see *man xattr*)

-h, --help

: Prints help information (and exits)

-V, --version

: Prints version information (and exits)

## Options

--dirmode *DIRMODE*

: Sets the default mode of directories (parsed as octal; if
  unspecified, directories will have *FILEMODE*, with execute bits set
  when read bits are set) [default: 755]

--mode *FILEMODE*

: Sets the default mode of files (parsed as octal) [default: 644]

-g, --gid *GID*

: Sets the group id of the generated filesystem (defaults to current
  effective group id)

-m, --mount *MOUNT*

: Sets the mountpoint; will be inferred when using a file, but must be
  specified when running on stdin

-o, --output *OUTPUT*

: Sets the output file for saving changes (defaults to stdout)

  An existing file is replaced only once the new contents are complete,
  so an error won't lose what was there. To do this, *ffs* writes to a
  temporary file in the same directory. If that's not possible, *ffs*
  overwrites the file instead; *--no-swap* makes it always do so. If
  *ffs* is killed while saving, it can leave the temporary file behind;
  it's named like *.out.json.ffs-1234-0* and is safe to delete.

  Replacing a file that has other hard links leaves them with the old
  contents (with a warning).

--munge *MUNGE*

: Set the name munging policy; applies to '.', '..', empty names,
  and names with NUL and '/' in them [default: rename] [possible
  values: filter, rename] 
  
    - Under *--munge rename* (the default), fields named '.' and '..'
      will be renamed to '\_.' and '\_..', respectively, and fields
      with empty names to '\_'. Every NUL byte will be replaced with the text '\_NUL\_' and every forward
      slash will be replaced with the text '\_SLASH\_'. Unless you
      manually change the name of these renamed files, they will be
      saved back with their original names, i.e., '\_..' will turn back
      into a field called '..', and 'and\_SLASH\_or' will be turned back
      into 'and/or'. New files created with such names will not be
      converted back.
    - Under *--munge filter*, fields named '.', '..', with empty names, or
      with NUL or '/' in them will simply be dropped (with a warning).

--new *NEW*

: Mounts an empty filesystem, inferring a mountpoint and output format. Running *--new* *FILE*.*EXT* is morally equivalent to running:
```
echo '{}' | ffs --source json -o *FILE*.*EXT* --target *EXT* -m *FILE*
```
where the mountpoint *FILE* will be created (and removed) by ffs.

--completions *SHELL*

: Generate shell completions (and exits) [possible values: bash,
  elvish, fish, powershell, zsh]

-s, --source *SOURCE_FORMAT*

: Specify the source format explicitly (by default, automatically
  inferred from filename extension) [possible values: json, toml,
  yaml]

-t, --target *TARGET_FORMAT*

: Specify the target format explicitly (by default, automatically
  inferred from filename extension) [possible values: json, toml,
  yaml]

-u, --uid *UID*

: Sets the user id of the generated filesystem (defaults to current
  effective user id)

## Arguments
 
*INPUT*

: Sets the input file (use '-' for stdin) [default: -]

## Data model

The data model for *ffs* is a superset of that of its supported
formats (currently, JSON, TOML, and YAML); *ffs* maps values in these
formats to filesystems. Here are the different types and how they're
mapped to a filesystem:

auto

: Automatically detected. The following order is used for UTF-8
  encodable data: null, boolean, integer, float, datetime, string. If
  data can't be encoded in UTF-8, it will always be bytes.

boolean

: Mapped to a **file**. Either *true* or *false*.

bytes

: Mapped to a **file**. When saving, bytes are typically encoded in
  base64.

datetime

: Mapped to a **file**. Some portion of an [RFC
  3339](https://datatracker.ietf.org/doc/html/rfc3339) date/time.

integer

: Mapped to a **file**. No larger than 64 bits.

float

: Mapped to a **file**. No larger than 64 bits.

list

: Mapped to a **directory**. List directories will have numerically
  named elements, starting from 0. Filenames will be padded with zeros
  so that tools like *ls* list them in order; use *--unpadded* to
  disable padding. While mounted, you are free to use whatever
  filenames you like in a list directory. When list directories are
  saved, the elements are ordered by the integer at the start of each
  name (numerically, so *10* comes after *9*), with ties broken by
  name; names that don't start with an integer come last. Otherwise,
  the names themselves are ignored.

named

: Mapped to a **directory**. Named directories (also known as maps,
  objects, hashes, or dictionaries) will use field names as the
  file/directory names for their contents. Some renaming may occur if
  fields have special characters in them; see *--munge* above.

null

: Mapped to a **file**. The file will be empty.

string

: Mapped to a **file**. The file will be encoded in UTF-8 holding the
  string.

By default every file will have a newline appended to its contents;
this newline will be removed when the filesystem is dumped back to a
file. To disable these newlines, use *--exact*.

You can inspect and alter the types of files and directories using the
extended attribute *user.type* (use *xattr* on macOS and
*attr*/*getfattr*/*setfattr* on Linux; **EXAMPLES** below). The names
given here are the valid values for the *user.type* attribute.

# ENVIRONMENT

RUST_LOG

: Configures tracing output. Use the format *key*=*level*, where *key*
  should probably be *ffs* and *level* should be one of *error*,
  *warn*, *info*, *debug*, or *trace*. The default is
  *ffs=warn,nodelike=warn*. Setting *-q* turns off all output; setting
  *-d* sets *ffs=debug,nodelike=debug*. To get more information from FUSE bindings, add *fuser*, e.g., 
  *ffs=debug,fuser=info*.

# SIGNALS

SIGUSR1

: Reload: read the input file again, replacing everything in the
  filesystem. If there are unsaved changes or the input can't be read,
  *ffs* reports an error and keeps what it has. Reopen any files that
  were open before reloading; until then, using them can give errors or
  their old contents. Doesn't work with *--new* or when reading from
  STDIN.

SIGUSR2

: Save: write the output now, and keep running. When writing to STDOUT,
  each signal writes another copy. (Several copies in a row aren't valid
  TOML.) If the output is a named pipe, something has to be reading it;
  if that program stops reading partway through, the filesystem waits
  for it. If the output's path goes through the mountpoint, *ffs* can't
  save until you unmount. When it can't save, *ffs* reports an error,
  and you can try again.

SIGINT, SIGTERM, SIGHUP

: Save, unmount, and exit. If a program is still using the filesystem,
  *ffs* waits for it to finish; signal *ffs* again to save and exit
  immediately.

*ffs* only handles these signals once it has mounted the filesystem. It
ignores any that it was started ignoring, as with *nohup*.

# EXIT STATUS

0

: Successfully saved and unmounted, whether by *umount* or by
  interrupting *ffs*.

1

: A FUSE or other filesystem error occurred, *ffs* couldn't read its
  input or save its output, or *ffs* was interrupted twice and exited
  while the filesystem was still in use.

2

: Command-line argument parsing error.

# EXAMPLES

The general workflow is to run *ffs*, do some work, and then unmount
the mountpoint using *umount*. It's typical to run *ffs* in the
background, since the program will not terminate until the userspace
filesystem is unmounted.

*umount* can return before *ffs* has finished saving. Before using the
output, wait for *ffs* to exit, e.g., with *wait* in the shell. Its exit
status tells you whether your changes were saved.

Interrupting *ffs* (e.g., with Ctrl-C) also unmounts the filesystem and
saves your changes; see **SIGNALS**.

By default, *ffs* will work off of stdin, in which case you must
specify a mountpoint with *-m*.  If you have a mountpoint/directory
*mnt*, you can download information on GitHub commits, work with them,
and save the modified output to *commits.json* by running:

```shell
curl https://api.github.com/repos/mgree/ffs/commits | ffs -m mnt -o commits.json 
```

If you had already downloaded the file to *commits.json*, you could simply run:

```shell
ffs -i commits.json &
FFS_PID=$!
# do edits in commits directory
umount commits
wait $FFS_PID
# changes are written back to commits.json (-i is in-place mode)
```

You can also save without unmounting, or pick up changes that something
else made to *commits.json*:

```shell
ffs -i commits.json &
FFS_PID=$!
# do edits in commits directory
kill -USR2 $FFS_PID # changes are written back to commits.json
# something else changes commits.json
kill -USR1 $FFS_PID # changes show up in commits directory
```

If you want to create a new file wholesale, the *--new* flag is helpful.

```shell
ffs --new file.json &
FFS_PID=$!
# do edits in file directory
umount file
wait $FFS_PID
# corresponding json is in file.json
```

To mount a JSON file and write back out a YAML file, you could run:

```shell
ffs -o output_data.yaml input_data.json &
FFS_PID=$!
# do edits in the input_data directory ffs created
umount input_data
wait $FFS_PID
# corresponding yaml is in output_data.yaml
```

When filenames are present, extensions will be used to infer the
format being used. You can specify the source and target formats
explicitly with *--source* and *--target*, respectively.

You can use extended attributes to  change a list directory to a named
one (or vice versa); this example uses macOS's `xattr` utility to turn
a list into an object, with Linux alternatives in comments.

```ShellSession
$ ffs -i list.json &
[1] 41361
$ cat list.json
[1,2,"3",false]
$ cd list
$ mv 0 loneliest_number
$ mv 1 to_tango
$ mv 2 three
$ mv 3 not_true
$ xattr -l .                    # Linux: getfattr --match=- .
user.type: list
$ xattr -w user.type named .    # Linux: setfattr -n user.type -v named .
$ ls
loneliest_number not_true         three            to_tango
$ cd ..
$ umount list
$
[1]+  Done                    target/debug/ffs -i list.json
$ cat list.json
{"loneliest_number":1,"not_true":false,"three":"3","to_tango":2}
```

Here, we create a new JSON file and use Linux's `setfattr` to mark a
directory as being a list (macOS alternatives are in comments):

```ShellSession
~$ ffs --new l.json &
[1] 287077
~$ cd l
~/l $ echo 'hi' >a
~/l $ echo 'bye' >b
~/l $ echo 'hello' >a1
~/l $ ls
a  a1  b
~/l $ cd ..
~$ setfattr -n user.type -v list l   # macOS: xattr -w user.type list l
~$ umount l
[1]+  Done                    ffs --new l.json
~$ cat l.json
["hi","hello","bye"]
```

# SEE ALSO

attr(1), fuse(4), fusermount(3), getfattr(1), mount(8), pack(1), setfattr(1), umount(8), unpack(1), xattr(1)

To learn more about FUSE (Filesystem in Userspace), check out libfuse
[https://github.com/libfuse/libfuse](https://github.com/libfuse/libfuse).

To work with these files without FUSE, see pack(1) and unpack(1).

# BUGS

See
[https://github.com/mgree/ffs/issues](https://github.com/mgree/ffs/issues).

# LICENSE

Copyright 2026 (c) Michael Greenberg. Licensed under the GPL, version 3 or (at your option) any later version.
