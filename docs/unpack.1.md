% UNPACK(1) Version 0.2.0 | File Filesystem Documentation
% Michael Greenberg

# NAME

unpack - unpack semi-structured data into a directory

# SYNOPSIS

| unpack \[*OPTIONS*\] \[*INPUT*\]
| unpack *--completions* *SHELL*
| unpack \[*-h*\|*--help*\]
| unpack \[*-V*\|*--version*\]


# DESCRIPTION

*unpack* turns semi-structured data (JSON, TOML, or YAML) into an
ordinary directory tree: named fields and lists become directories,
and other values become files. You can edit these files with any tool
and turn them back into data with *pack*(1).

*unpack* records each value's type in the *user.type* extended
attribute, so that *pack* can restore it (see **Data model** below).
Field names that had to be munged are recorded in
*user.original\_name*.

*unpack* expects its input to be encoded in UTF-8.

## Flags

-d, --debug

: Give debug output on stderr

--exact

: Don't add newlines to the end of values that don't already have them

--no-xattr

: Don't use extended attributes to record types and original names

-q, --quiet

: Quiet mode (turns off all errors and warnings)

--strict

: Strictly conform to format specifications. By default, an empty
  input file is read as empty data; with *--strict*, an empty JSON
  file is a parse error.

--time

: Emit timing information on stderr in an 'event,time' format; time is in nanoseconds

--unpadded

: Don't pad the numeric names of list elements with zeroes; will not
  sort properly

-h, --help

: Prints help information (and exits)

-V, --version

: Prints version information (and exits)

## Options

-i, --into *INTO*

: Sets the directory to unpack into. It may already exist, as long as
  it's empty. When unpacking a file *FILE*.*EXT*, the default is a new
  directory *FILE*; when reading from stdin, *--into* is required.

--munge *MUNGE*

: Set the name munging policy; applies to '.', '..', empty names,
  and names with NUL and '/' in them [default: rename] [possible
  values: filter, rename]
  
    - Under *--munge rename* (the default), fields named '.' and '..'
      will be renamed to '\_.' and '\_..', respectively, and fields
      with empty names to '\_'. Every NUL byte will be replaced with the text '\_NUL\_' and every forward
      slash will be replaced with the text '\_SLASH\_'. The original names are recorded in the
      *user.original\_name* extended attribute, so that *pack*(1) can
      restore them, i.e., '\_..' will turn back into a field called
      '..', and 'and\_SLASH\_or' will be turned back into 'and/or'.
    - Under *--munge filter*, fields named '.', '..', with empty names, or
      with NUL or '/' in them will simply be dropped (with a warning).

-t, --type *TYPE*

: Specify the input format explicitly (by default, automatically
  inferred from filename extension) [possible values: json, toml,
  yaml]

--completions *SHELL*

: Generate shell completions (and exits) [possible values: bash,
  elvish, fish, powershell, zsh]

## Arguments

*INPUT*

: Sets the input file (use '-' for stdin) [default: -]

## Data model

The data model for *unpack* is a superset of that of its supported
formats (currently, JSON, TOML, and YAML); *unpack* maps values in
these formats to files and directories. Here are the different types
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

: Mapped to a **directory**. List directories will have numerically
  named elements, starting from 0. Filenames will be padded with zeros
  to ensure proper sorting; use *--unpadded* to disable padding.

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

By default, *unpack* appends a newline to every file's contents, and
*pack*(1) removes it again. To disable these newlines, use *--exact*.

*unpack* records each value's type in the extended attribute
*user.type* (use *xattr* on macOS and *attr*/*getfattr*/*setfattr* on
Linux). The names given here are the valid values for the *user.type*
attribute; *pack*(1) uses them to turn the directory back into data.

# ENVIRONMENT

RUST_LOG

: Configures tracing output, e.g., *unpack=debug*. The default is
  *unpack=warn,nodelike=warn*. Setting *-q* turns off all output;
  setting *-d* sets *unpack=debug,nodelike=debug*.

# EXIT STATUS

0

: Success.

1

: A filesystem or parsing error occurred, e.g., the target directory
  already exists and isn't empty.

2

: Command-line argument parsing error.

# EXAMPLES

```shell-session
$ cat data.json
{"a":[1,"two",null],"b":{"c":true}}
$ unpack data.json
$ ls data data/a
data:
a  b

data/a:
0  1  2
$ cat data/a/1
two
$ curl -s https://api.github.com/repos/mgree/ffs | unpack --into repo
```

# SEE ALSO

ffs(1), pack(1), getfattr(1), setfattr(1), xattr(1)

# BUGS

See
[https://github.com/mgree/ffs/issues](https://github.com/mgree/ffs/issues).

# LICENSE

Copyright 2026 (c) Michael Greenberg. Licensed under the GPL, version 3 or (at your option) any later version.
