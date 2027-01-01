# ffs - Changelog

## Unreleased

* Upgrade to fuser 0.23.
* Fix data loss: overwriting part of a file (or calling `fallocate` on
  it) truncated the rest.
* Fix I/O errors when reading large files.
* Free the memory used by deleted and replaced files, instead of keeping
  their contents until unmounting.
* Report an error instead of crashing when a file is made too big to fit
  in memory.
* Interrupting `ffs` (Ctrl-C, `SIGTERM`, or `SIGHUP`) unmounts and saves,
  instead of losing changes and leaving a broken mount. Interrupt it
  twice to exit even if the filesystem is still in use.
* Read JSON much faster, by buffering the input.
* Report an error instead of panicking when input can't be parsed or
  output can't be written, with exit status 1.
* Fix `ffs` and `unpack` treating pipes, like `<(cmd)`, as empty files.
* Fix strings like `0o17` turning into numbers when saved as YAML.
* Report an error for YAML values that don't match their tags, like
  `!!int foo`, instead of replacing them.
* `pack` and `ffs` no longer save text like `Nan` and `infinity` as floats
  in TOML. (`inf` and `nan` are still floats.)
* When `ffs` and `unpack` can't read the input, they remove the directory
  they created for it, so you can fix the input and try again.
* `ffs` and `pack` replace the output file only once the new contents are
  complete, instead of overwriting it in place, so a failed save doesn't
  lose the old contents. Other hard links to the file keep the old
  contents; `--no-swap` overwrites the file in place, as before.
* Save faster and use less memory: `ffs` and `pack` write output as they
  go, instead of building a copy of all of the data first, and
  `ffs` converts between formats without loading everything.
* `ffs` uses less memory for big inputs, and each reload leaves much less
  behind.
* Support fields with empty names, which are now files called `_`. See
  `--munge`.
* Fix data loss when renaming a field (say, `.` to `_.`) gave it the same
  name as another one.
* `pack` reports an error instead of panicking when names aren't UTF-8.
* YAML output ends with a newline.
* Always put quotes around binary files' contents (in base64) in YAML.
* Send `ffs` a `SIGUSR1` to reload its input file and a `SIGUSR2` to save
  without unmounting.
* Debug logs no longer include everything written to files, just its length.
* Breaking changes to `ffs-nodelike`: save with `Nodelike::write_tree` and
  the new `Tree` trait, which replace `to_writer`, `from_list_dir`,
  `from_named_dir`, and `from_bytes`. `Config::try_decode_base64` is gone;
  nothing could turn it on.
* Remove `Nodelike::node_boxed` and `Format::from_reader` from
  `ffs-nodelike`. Match on the `Format` and use the values' types instead.
  
## 0.2.0 - 2026-12-10

* Published on crates.io as `ffs`, `ffs-pack`, and `ffs-unpack` (which
  install `pack` and `unpack`), along with the shared `ffs-nodelike`
  library.
* New `pack` and `unpack` tools (beta): `unpack` turns semi-structured
  data into files, and `pack` turns files back into data. They don't
  need FUSE, and build on Linux and macOS.
* Lazy loading is now the default: ffs loads data as it's accessed,
  instead of building the whole filesystem on startup. `--eager`
  restores the old behavior.
* Empty input files are read as empty data instead of failing to
  parse. `--strict` turns this off (empty JSON files aren't valid JSON).
* Support `RENAME_NOREPLACE` and `RENAME_EXCHANGE` (e.g., `mv
  --exchange`). Other rename flags are rejected with `EINVAL`.
* `--pretty` overrides `--no-output` and `--quiet`, rather than
  conflicting with them.
* Fix `--debug`, which printed nothing for `ffs` and `unpack`. Fix
  `unpack` and shared code hiding their own warnings and errors.
* Only color log output when STDERR is a terminal.
* Fix broken TOML output.
* Fix `--munge` help text, which disagreed with the actual default.
* Fix `pack` treating every empty directory as a list.
* Order list entries by their numeric index, with no size limit:
  `pack` no longer panics on huge indices, and `ffs --unpadded` saves
  `10` after `2`, not before.
* `ffs` now only supports Linux. `--keep-macos-xattr` moves to `pack`.
* Upgrade to fuser 0.19 and clap 4; move to the Rust 2024 edition.
  Building now needs Rust 1.88 or newer.
* License clarified as GPL-3.0-or-later.
* Reorganize as a Cargo workspace: `ffs`, `pack`, `unpack`, and a
  shared `nodelike` library.
* Prerelease builds (the `latest` release) of `ffs` for x86-64 and ARM
  Linux, and of `pack`/`unpack` for x86-64 and ARM Linux and macOS
  (universal binaries, for Apple Silicon and Intel), along with all
  three manpages. Release files are named `TOOL-OS-ARCH`, e.g.,
  `pack-linux-aarch64`. Releases also include `SHA256SUMS` and a
  tarball of the integration tests.
* Building `ffs` no longer needs `libfuse-dev` or `pkg-config`; running
  it still needs FUSE.
* New manpages for `pack` and `unpack`. Shell completions and the `ffs`
  manpage brought up to date. CI now checks that generated files stay
  current, along with formatting and clippy.
* Workload benchmarks, which time operations inside the mount.
* Improvements/bugfixes in regression tests: poll for mounts, unmounts,
  and exits instead of sleeping; better tool detection and failure
  reporting.

## 0.1.2 - 2021-09-26

* Handle failed mounts better, with an appropriate message and error
  code.
* Revise exit codes: 0 means success, 1 means FS error, 2 means CLI
  error.
* `--time` flag for emitting timing information on STDERR.
* Basic startup/shutdown benchmarking, with microbenchmarks.
* Upgrade to fuser 0.9.1. Concomitant bugfixes turn off AutoUnmount.
* Improvements/bugfixes in regression tests.

## 0.1.1 - 2021-07-15

* Extended attribute `user.type` manages metadata.
* Ignore macOS extended attribute files `._*`.
* `--pretty` flag for JSON and TOML.
* Wrote INSTALL.md.
* Improved manpage.
* `--new` flag for starting from an empty filesystem.
* `--munge` flag for controlling renaming; revised renaming
  policy. Restore files whose names are munged.

## 0.1.0 - 2021-06-26

Initial release.
