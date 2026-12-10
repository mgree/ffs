`ffs` depends on FUSE, and is currently tested on Linux.
`pack` and `unpack` are currently tested on Linux and macOS.

There are three ways to install them: release binaries, `cargo
install` from crates.io, or building from a clone of the repository.

# Release binaries

Each [release](https://github.com/mgree/ffs/releases) has a single
executable for each tool and platform, the manpages, and
`SHA256SUMS`:

| Platform                        | Binaries                                                          |
| ------------------------------- | ----------------------------------------------------------------- |
| Linux (x86-64)                  | `ffs-linux-x86_64`, `pack-linux-x86_64`, `unpack-linux-x86_64`    |
| Linux (64-bit ARM)              | `ffs-linux-aarch64`, `pack-linux-aarch64`, `unpack-linux-aarch64` |
| macOS (Apple Silicon and Intel) | `pack-macos-universal`, `unpack-macos-universal`                  |

There are two classes of release: numbered releases and latest.
Numbered releases are stable milestones; the [latest
release](https://github.com/mgree/ffs/releases/tag/latest) is
automatically generated from
[`main`](https://github.com/mgree/ffs/tree/main/). The commands below
install the newest numbered release; for the newest build from `main`,
replace `releases/latest/download` with `releases/download/latest`.

## Linux

`ffs` needs [FUSE](https://github.com/libfuse/libfuse) to mount
filesystems: run `sudo apt-get install fuse` (or your distro's similar
utterance) to get its `fusermount` helper. `pack` and `unpack` don't
need anything else.

Download the binaries for your machine and the manpages, then install
them in `~/.local`:

```shell-session
$ ARCH=$(uname -m)    # x86_64 or aarch64
$ for f in ffs pack unpack; do
>   curl -fLo $f https://github.com/mgree/ffs/releases/latest/download/$f-linux-$ARCH
>   curl -fLO https://github.com/mgree/ffs/releases/latest/download/$f.1
> done
$ install -m 755 ffs pack unpack ~/.local/bin
$ install -Dm 644 -t ~/.local/share/man/man1 ffs.1 pack.1 unpack.1
```

If `~/.local/bin` is on your `PATH`, `man` will find the manpages
there too.

## macOS

`ffs` doesn't support macOS, but `pack` and `unpack` do. Download the
binaries and manpages, then install them in `/usr/local`, which is on
macOS's default `PATH` and manpage path:

```shell-session
$ for f in pack unpack; do
>   curl -fLo $f https://github.com/mgree/ffs/releases/latest/download/$f-macos-universal
>   curl -fLO https://github.com/mgree/ffs/releases/latest/download/$f.1
> done
$ sudo install -d /usr/local/bin /usr/local/share/man/man1
$ sudo install -m 755 pack unpack /usr/local/bin
$ sudo install -m 644 pack.1 unpack.1 /usr/local/share/man/man1
```

The binaries are universal, so they run on both Apple Silicon and
Intel Macs. They aren't signed: if you download them with a browser
instead of `curl`, macOS will refuse to run them until you clear the
quarantine attribute with `xattr -d com.apple.quarantine pack unpack`.

# From crates.io

All three tools are written in Rust; with a Rust compiler (1.88 or
newer), you can install them from [crates.io](https://crates.io):

```shell-session
$ cargo install ffs                   # Linux only
$ cargo install ffs-pack ffs-unpack   # installs `pack` and `unpack`
```

Building them doesn't need any FUSE libraries or headers, though
running `ffs` needs FUSE (see above). Note the crate names: `pack`
and `unpack` on crates.io are unrelated projects.

`cargo install` puts the binaries in `~/.cargo/bin`, but doesn't
install manpages; you can download them from a release (see above).

# From source

To build the newest version from a clone of the repository:

```shell-session
$ git clone https://github.com/mgree/ffs
$ cd ffs
$ cargo install --path ffs            # Linux only
$ cargo install --path pack
$ cargo install --path unpack
```

To install the manpages on Linux:

```shell-session
$ install -Dm 644 -t ~/.local/share/man/man1 man/ffs.1 man/pack.1 man/unpack.1
```

On macOS:

```shell-session
$ sudo install -d /usr/local/share/man/man1
$ sudo install -m 644 man/pack.1 man/unpack.1 /usr/local/share/man/man1
```

# Shell completions

The [`completions`](completions/) directory has bash, fish, and zsh
completions for all three tools. You can also generate them with
`--completions <SHELL>`, e.g., `unpack --completions zsh`.
