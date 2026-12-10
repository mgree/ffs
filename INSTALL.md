`ffs` depends on FUSE, and is currently tested on Linux.
`pack` and `unpack` are currently tested on Linux and macOS.

# Installing FUSE

Run `sudo apt-get install fuse` (or your distro's similar utterance) to install
[FUSE](https://github.com/libfuse/libfuse). `ffs` needs its `fusermount`
helper to mount filesystems.

# Installing `ffs`

The easiest way to install `ffs` is to grab a [release
binary](https://github.com/mgree/ffs/releases). There are two classes
of release: numbered releases and latest. Numbered releases are
arbitrary stable milestones; latest releases are automatically
generated builds from
[`main`](https://github.com/mgree/ffs/tree/main/).

To install the latest build and its manpage:

```shell-session
$ curl -fLO https://github.com/mgree/ffs/releases/download/latest/ffs
$ curl -fLO https://github.com/mgree/ffs/releases/download/latest/ffs.1
$ install -m 755 ffs ~/.local/bin/ffs
$ install -Dm 644 ffs.1 ~/.local/share/man/man1/ffs.1
```

## Source installations

You can also install it from source. `ffs` is written in Rust, so
you'll need to have a Rust compiler to hand; building it doesn't need
any FUSE libraries or headers. To build the latest version:

```shell-session
$ git clone https://github.com/mgree/ffs
$ cd ffs
$ cargo install --path ffs
$ install -Dm 644 man/ffs.1 ~/.local/share/man/man1/ffs.1
```

You can also run `cargo install ffs` to get the last numbered release
(0.1.2), which is much older; building it requires `pkg-config` and
`libfuse-dev`.

# Installing `pack` and `unpack`

`pack` and `unpack` don't use FUSE, so there's nothing else to install
first.

Release binaries are only available from the [latest
release](https://github.com/mgree/ffs/releases/tag/latest), since no
numbered release includes them yet:

| Platform              | Binaries                       |
| --------------------- | ------------------------------ |
| Linux (x86-64)        | `pack.linux`, `unpack.linux`   |
| macOS (Apple Silicon) | `pack.macos`, `unpack.macos`   |

The release also has their manpages, `pack.1` and `unpack.1`.

## Linux

Download the binaries and manpages, then install them in `~/.local`:

```shell-session
$ for f in pack.linux unpack.linux pack.1 unpack.1; do
>   curl -fLO https://github.com/mgree/ffs/releases/download/latest/$f
> done
$ install -m 755 pack.linux ~/.local/bin/pack
$ install -m 755 unpack.linux ~/.local/bin/unpack
$ install -Dm 644 -t ~/.local/share/man/man1 pack.1 unpack.1
```

## macOS

Download the binaries and manpages, then install them in `/usr/local`:

```shell-session
$ for f in pack.macos unpack.macos pack.1 unpack.1; do
>   curl -fLO https://github.com/mgree/ffs/releases/download/latest/$f
> done
$ sudo install -d /usr/local/bin /usr/local/share/man/man1
$ sudo install -m 755 pack.macos /usr/local/bin/pack
$ sudo install -m 755 unpack.macos /usr/local/bin/unpack
$ sudo install -m 644 pack.1 unpack.1 /usr/local/share/man/man1
```

The binaries are only built for Apple Silicon; on an Intel Mac, see
**Source installations** below. They also aren't signed: if you
download them with a browser instead of `curl`, macOS will refuse to
run them until you clear the quarantine attribute with `xattr -d
com.apple.quarantine pack unpack`.

## Source installations

Building `pack` and `unpack` only needs a Rust compiler. This is also
the way to go on Intel Macs and other platforms without a release
binary. From a clone of the repository:

```shell-session
$ cargo install --path pack
$ cargo install --path unpack
```

`cargo install` puts the binaries in `~/.cargo/bin`. To install the
manpages on Linux:

```shell-session
$ install -Dm 644 -t ~/.local/share/man/man1 man/pack.1 man/unpack.1
```

On macOS:

```shell-session
$ sudo install -d /usr/local/share/man/man1
$ sudo install -m 644 man/pack.1 man/unpack.1 /usr/local/share/man/man1
```

Don't run `cargo install pack` or `cargo install unpack`: those names
on crates.io belong to unrelated projects.

# Shell completions

The [`completions`](completions/) directory has bash, fish, and zsh
completions for all three tools. You can also generate them with
`--completions <SHELL>`, e.g., `unpack --completions zsh`.
