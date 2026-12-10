#!/bin/sh
# usage: collect-release-files.sh ARTIFACTS OUT
#
# Gathers the files for a GitHub release (the `latest` prerelease or a
# tagged release) from the downloaded build artifacts in ARTIFACTS: the
# binaries, named TOOL-OS-ARCH; the manpages; a tarball of the
# integration tests, for testing installed binaries; and SHA256SUMS.
set -eu
ARTIFACTS=$1
OUT=$2

mkdir -p "$OUT"
for p in linux-x86_64 linux-aarch64; do
    cp "$ARTIFACTS/ffs-$p/ffs" "$OUT/ffs-$p"
done
for p in linux-x86_64 linux-aarch64 macos-universal; do
    for b in pack unpack; do
        cp "$ARTIFACTS/packunpack-$p/$b" "$OUT/$b-$p"
    done
done
chmod +x "$OUT"/*

cp man/ffs.1 man/pack.1 man/unpack.1 "$OUT"/
tar -czf "$OUT/ffs-tests.tar.gz" run_tests.sh tests utils json toml yaml binary
(cd "$OUT" && sha256sum -- * >SHA256SUMS)
