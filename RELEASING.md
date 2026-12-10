# Releasing ffs

Pushing a version tag (e.g., `v0.2.0`) runs the `release` job in
[`build.yml`](.github/workflows/build.yml). After the usual builds and
tests pass, it:

1. checks that the tag matches the version in `Cargo.toml`;
2. takes the release notes from that version's section of
   `CHANGELOG.md` (headed `## VERSION - DATE`);
3. publishes any crates whose version isn't on crates.io yet, in order:
   `ffs-nodelike`, `ffs`, `ffs-pack`, `ffs-unpack`;
4. creates the GitHub release, with binaries for each platform,
   manpages, a tarball of the integration tests, and `SHA256SUMS`.

The job runs in the `release` environment, so it waits for approval
if the environment requires reviewers. Re-running it is safe: it
skips crates that are already published, and refreshes the files of
an existing release.

## Every release

1. Bump `version` in `[workspace.package]` *and* the version of
   `ffs-nodelike` in `[workspace.dependencies]` (both in `Cargo.toml`).
2. Rename `CHANGELOG.md`'s "Unreleased" section to `VERSION - DATE`,
   and update the version mentioned in `docs/index.md`.
3. Once that's merged and CI on `main` is green:
   ```shell-session
   $ git tag vVERSION
   $ git push origin vVERSION
   ```
4. Approve the `release` environment when the job asks.

## One-time setup

- **The `release` environment:** in the repository's settings, under
  Environments, create `release` and add yourself as a required
  reviewer. (Without that, GitHub creates the environment the first
  time the job runs, with no protection.)
- **Trusted publishing:** on crates.io, in each crate's settings, add
  a trusted publisher for GitHub: repository `mgree/ffs`, workflow
  `build.yml`, environment `release`. The job then gets a short-lived
  token from crates.io, so there's no API token to store.
- **New crates:** crates.io only allows trusted publishing for crates
  that already exist, so publish a new crate by hand the first time:
  ```shell-session
  $ cargo publish --workspace --dry-run
  $ cargo publish --workspace
  ```
  Do this from the commit you're about to tag, set up trusted
  publishing, then push the tag; the job will skip the crates that
  are already published.
