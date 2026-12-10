---
title: "ffs: the file filesystem"
description: "mount semi-structured data (like JSON) as a Unix filesystem"
author: "[Michael Greenberg](http://mgree.github.io)"
---

The Unix shell is a powerful tool, and the Unix ecosystem provides an
incredible array of tools for working with strings. But the shell
really only knows how to work with one data *structure*: the
filesystem. Modern systems use all kinds of
[*semi-structured*](https://en.m.wikipedia.org/wiki/Semi-structured_data)
data, like JSON or YAML. These semi-structured formats are essentially
trees, and string processing is a bad match---editing JSON with sed is
not a very good idea!

![Demo of in-place editing, starting from an empty JSON object to building up a compound one; transcript is below](assets/images/inplace_demo.gif)

ffs---short for the **f**ile **f**ile**s**ystem---lets you mount
semi-structured data as a filesystem, letting you work with modern
formats using your familiar shell tools.

Currently, ffs supports [JSON](https://www.json.org/),
[YAML](https://yaml.org/), and [TOML](https://toml.io/en/), with more
to come.

You can read more about it in [the `ffs` manpage](ffs.1.html).

# Examples

<iframe width="560" height="315" src="https://www.youtube-nocookie.com/embed/B8dQCyPVU4I" title="YouTube video player" frameborder="0" allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture" allowfullscreen></iframe>

Run `ffs [file]` to mount `file.blah` at the mountpoint `file`. The
final, updated version of the file will be outputted on stdout.

```shell-session
$ cat object.json
{ "name": "Michael Greenberg", "eyes": 2, "fingernails": 10, "human": true }
$ ffs -o object_edited.json object.json &
[1] 60182
$ tree object
object
├── eyes
├── fingernails
├── human
└── name

0 directories, 4 files
$ echo Mikey Indiana >object/name
$ echo 1 >object/nose
$ mkdir object/pockets
$ cd object/pockets/
$ echo keys >pants
$ echo pen >shirt
$ cd ..
$ cd ..
$ umount object
$
[1]+  Done                    ffs -o object_edited.json object.json
$ cat object_edited.json
{"eyes":2,"fingernails":10,"human":true,"name":"Mikey Indiana","nose":1,"pockets":{"pants":"keys","shirt":"pen"}}
```

Notice a few things: the `nose` key of the resulting object has a
number as its value, not a string; the `pockets` directory got turned
into an object.

You can specify an explicit mountpoint by running `ffs -m MOUNT file`;
you can specify an output file with `-o OUTPUT`. You can edit a file
in place by running `ffs -i file` (as in the gif above)---when the
volume is unmounted, the resulting output will be written back to
`file`. Here's the transcript:

```shell-session
~/ffs/demo $ echo '{}' >demo.json
~/ffs/demo $ ffs -i demo.json &
[1] 56827
~/ffs/demo $ cd demo
~/ffs/demo/demo $ echo 47 >favorite_number
~/ffs/demo/demo $ mkdir likes
~/ffs/demo/demo $ echo true >likes/dogs
~/ffs/demo/demo $ echo false >likes/cats
~/ffs/demo/demo $ touch mistakes
~/ffs/demo/demo $ echo Michael Greenberg >name
~/ffs/demo/demo $ echo https://mgree.github.io >website
~/ffs/demo/demo $ cd ..
~/ffs/demo $ umount demo
~/ffs/demo $
[1]+  Done                    ffs -i demo.json
~/ffs/demo $ cat demo.json
{"favorite_number":47,"likes":{"cats":false,"dogs":true},"mistakes":null,"name":"Michael Greenberg","website":"https://mgree.github.io"}~/ffs/demo $
~/ffs/demo $
```

# pack and unpack

ffs uses FUSE to make a synthetic filesystem, so it only works on
Linux. The `pack` and `unpack` tools work differently: `unpack` turns
semi-structured data into an ordinary directory tree, and `pack` turns
the directory back into data. They use the same data model as ffs, but
they don't need FUSE: they work with real files, which you can edit
with any tool, on Linux or macOS.

```shell-session
$ cat data.json
{"a":[1,"two",null],"b":{"c":true}}
$ unpack data.json
$ ls data data/a
data:
a  b

data/a:
0  1  2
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

`pack` and `unpack` are currently in a prerelease/beta state. You can
read more about them in [the `pack` manpage](pack.1.html) and [the
`unpack` manpage](unpack.1.html).

# Getting ffs, pack, and unpack

ffs runs on Linux, and you need [FUSE](https://github.com/libfuse/libfuse)
to use it. `pack` and `unpack` don't need anything else. Each is a
single executable from the [newest
release](https://github.com/mgree/ffs/releases/latest):

 - ffs: [Linux (x86-64)]({{ site.github.release_url }}/ffs-linux-x86_64), [Linux (ARM)]({{ site.github.release_url }}/ffs-linux-aarch64)
 - pack: [Linux (x86-64)]({{ site.github.release_url }}/pack-linux-x86_64), [Linux (ARM)]({{ site.github.release_url }}/pack-linux-aarch64), [macOS]({{ site.github.release_url }}/pack-macos-universal)
 - unpack: [Linux (x86-64)]({{ site.github.release_url }}/unpack-linux-x86_64), [Linux (ARM)]({{ site.github.release_url }}/unpack-linux-aarch64), [macOS]({{ site.github.release_url }}/unpack-macos-universal)

You can also install them from crates.io:

```shell-session
$ cargo install ffs                   # Linux only
$ cargo install ffs-pack ffs-unpack   # installs `pack` and `unpack`
```

See the [installation
instructions](https://github.com/mgree/ffs/blob/main/INSTALL.md) for
details, including manpages. See the [release
page](https://github.com/mgree/ffs/releases) for particular releases
and the [latest development
builds](https://github.com/mgree/ffs/releases/tag/latest); the current
version is 0.2.0. You can also build all three from
[source](https://github.com/mgree/ffs).

# Learn more

Check out the paper ["Files-as-Filesystems for POSIX Shell Data
Processing"](https://dl.acm.org/doi/10.1145/3477113.3487265) from
[PLOS 2021](https://plos-workshop.org/2021/). The pre-recorded demo is
above; the pre-recorded talk is below.

<iframe width="560" height="315" src="https://www.youtube-nocookie.com/embed/VIphHPBj9ms" title="YouTube video player" frameborder="0" allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture" allowfullscreen></iframe>

# Related tools

Tools like [jq](https://stedolan.github.io/jq/) and
[gron](https://github.com/tomnomnom/gron) are meant to help you work
with JSON on the command line. They're great tools!

Why might ffs be the right choice for you?

  - ffs supports multiple formats.

  - ffs lets you edit using familiar shell tools.

  - ffs doesn't involve learning a new language.

Why might ffs *not* be the right choice for you?

  - You use Windows. (Sorry. 😥)

  - You use macOS, or you can't use FUSE. (Try `pack` and `unpack`!)

  - You only need to search, not edit.

  - Your files are very large.

# License

ffs is licensed under
[GPLv3](https://raw.githubusercontent.com/mgree/ffs/main/LICENSE) or (at
your option) any later version.
