% PACK(1) Version 0.2.0 | File Filesystem Documentation
% Michael Greenberg

# NAME

pack - pack a directory into semi-structured data

# SYNOPSIS

| pack \[*OPTIONS*\] *INPUT*
| pack *--completions* *SHELL*
| pack \[*-h*\|*--help*\]
| pack \[*-V*\|*--version*\]


# DESCRIPTION

*pack* turns an ordinary directory tree into semi-structured data
(JSON, TOML, or YAML): directories become named fields or lists, and
files become other values. It is the inverse of *unpack*(1).

*pack* reads each file's and directory's type from the *user.type*
extended attribute, as set by *unpack*, and infers types that aren't
recorded (see **Data model** below).

## Flags

-d, --debug

: Give debug output on stderr

--exact

: Don't strip the newline from the end of each file's contents

--no-output

: Don't output the packed data (normally on stdout)

--no-xattr

: Ignore extended attributes, inferring all types automatically

--no-swap

: Overwrite an existing output file in place, instead of replacing it
  with a new file (see *--output*). Any other hard links to it get the
  new contents, too, but a crash while saving can lose the old ones.

--pretty

: Pretty-print output (may increase size)

-q, --quiet

: Quiet mode (turns off all errors and warnings, enables
  *--no-output*)

--strict

: Strictly conform to format specifications

--time

: Emit timing information on stderr in an 'event,time' format; time is in nanoseconds

-P

: Never follow symbolic links; *pack* ignores them. This is the default.

-L

: Follow symbolic links. *pack* refuses to follow links out of the
  directory being packed (see *--allow-symlink-escape*) and stops on
  links that cause loops; *--max-depth* gives a further safeguard.

--allow-symlink-escape

: With *-L*, allow following symbolic links that point outside of the
  directory being packed

--keep-macos-xattr

: Include ._\* extended attribute/resource fork files on macOS

-h, --help

: Prints help information (and exits)

-V, --version

: Prints version information (and exits)

## Options

--max-depth *MAXDEPTH*

: Don't descend more than *MAXDEPTH* levels below *INPUT*

--munge *MUNGE*

: Set the name munging policy; applies to '.', '..', empty names,
  and names with NUL and '/' in them [default: rename] [possible
  values: filter, rename]
  
    - Under *--munge rename* (the default), fields named '.' and '..'
      will be renamed to '\_.' and '\_..', respectively, and fields
      with empty names to '\_'. Every NUL byte will be replaced with the text '\_NUL\_' and every forward
      slash will be replaced with the text '\_SLASH\_'. If a file's *user.original\_name* extended
      attribute (as set by *unpack*(1)) holds a name that had to be
      munged, *pack* restores it, i.e., '\_..' will turn back into a
      field called '..', and 'and\_SLASH\_or' will be turned back into
      'and/or'. Files without the attribute keep their current names.
    - Under *--munge filter*, fields named '.', '..', with empty names, or
      with NUL or '/' in them will simply be dropped (with a warning).

-o, --output *OUTPUT*

: Sets the output file (defaults to stdout)

  An existing file is replaced only once the new contents are complete,
  so an error won't lose what was there. To do this, *pack* writes to a
  temporary file in the same directory. If that's not possible, *pack*
  overwrites the file instead; *--no-swap* makes it always do so. If
  *pack* is killed while saving, it can leave the temporary file behind;
  it's named like *.out.json.ffs-1234-0* and is safe to delete.

  Replacing a file that has other hard links leaves them with the old
  contents (with a warning).

-t, --target *TARGET_FORMAT*

: Specify the output format explicitly. By default, it's inferred from
  the extension of *OUTPUT*; otherwise, it's JSON. [possible values:
  json, toml, yaml]

--completions *SHELL*

: Generate shell completions (and exits) [possible values: bash,
  elvish, fish, powershell, zsh]

## Arguments

*INPUT*

: The directory to pack (required)

## Data model

The data model for *pack* is a superset of that of its supported
formats (currently, JSON, TOML, and YAML); *pack* maps files and
directories to values in these formats. Here are the different types
and how they're mapped:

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

: Mapped to a **directory**. The elements are the directory's
  entries, ordered by the integer at the start of each name
  (numerically, so *10* comes after *9*), with ties broken by name;
  names that don't start with an integer come last. Otherwise, the
  names themselves are ignored.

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

By default, *pack* removes one trailing newline from every file's
contents, since *unpack*(1) adds one. To keep files' contents exactly,
use *--exact*.

*pack* reads each file's and directory's type from the extended
attribute *user.type* (use *xattr* on macOS and
*attr*/*getfattr*/*setfattr* on Linux), as set by *unpack*(1). The
names given here are the valid values for the *user.type* attribute.
Without one, a directory whose entries all have numeric names (like
*0*, *1*, or *-2*) is packed as a list, any other directory as named,
and files are auto.

# ENVIRONMENT

RUST_LOG

: Configures tracing output, e.g., *pack=debug*. The default is
  *pack=warn,nodelike=warn*. Setting *-q* turns off all output;
  setting *-d* sets *pack=debug,nodelike=debug*.

# EXIT STATUS

0

: Success.

1

: A filesystem error occurred, e.g., *INPUT* doesn't exist or a
  symbolic link loops or escapes.

2

: Command-line argument parsing error.

# EXAMPLES

```shell-session
$ unpack data.json
$ echo three >data/a/3
$ pack data
{"a":[1,"two",null,"three"],"b":{"c":true}}
$ pack -o data.yaml data
$ cat data.yaml
---
a:
  - 1
  - two
  - ~
  - three
b:
  c: true
```

# SEE ALSO

ffs(1), unpack(1), getfattr(1), setfattr(1), xattr(1)

# BUGS

See
[https://github.com/mgree/ffs/issues](https://github.com/mgree/ffs/issues).

# LICENSE

Copyright 2026 (c) Michael Greenberg. Licensed under the GPL, version 3 or (at your option) any later version.
