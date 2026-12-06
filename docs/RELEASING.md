# Releasing Labelfoundry

## Continuous integration

`.github/workflows/ci.yml` runs on every push to `main` and every pull request:

1. `npm run check` (Svelte/TypeScript type check) and `npm run build`
2. `cargo fmt --all --check`
3. `cargo clippy --workspace --all-targets` with warnings as errors
4. `cargo test --workspace`

Dependabot (`.github/dependabot.yml`) opens monthly pull requests for GitHub Actions, Cargo
and npm updates, grouped per ecosystem.

## Versions

Labelfoundry follows [Semantic Versioning](https://semver.org/). The version lives in
`package.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` (plus the lock
files); `scripts/release.sh` keeps them in step. Tags are `v` + version, for example
`v1.2.0`. A tag with a suffix such as `v1.2.0-rc.1` becomes a pre-release.

The `brother-ql` crate has its own version and isn't bumped by app releases.

## Making a release

1. Make sure `main` is green in CI and the *Unreleased* section of `CHANGELOG.md` describes
   everything users will notice. Edit it if needed and push the change.

2. Prepare the release on an up-to-date, clean `main`:

   ```sh
   scripts/release.sh 1.2.0
   ```

   This sets the version in every file, turns *Unreleased* into `## [1.2.0] - <today>`
   (with a new empty *Unreleased* above it), commits "Release v1.2.0" and creates the
   annotated tag `v1.2.0`. Nothing is pushed yet. The script prints the release notes and
   how to undo.

3. Push the commit and the tag together:

   ```sh
   git push --atomic origin main v1.2.0
   ```

4. The tag starts `.github/workflows/release.yml`, which:
   - runs the full CI checks;
   - checks that the tag matches the version in every file (`release.sh --verify`);
   - builds the `.deb`, `.rpm` and AppImage on Ubuntu 24.04 and names them in lower case
     (`labelfoundry_1.2.0_amd64.deb`, `labelfoundry-1.2.0-1.x86_64.rpm`, …);
   - writes `SHA256SUMS`;
   - creates a **draft** GitHub release with the packages, using the changelog section as
     the release notes.

5. Open the draft under *Releases* on GitHub, check the notes and try at least one package
   (ideally print a label), then press *Publish release*.

## If something goes wrong

- **Release workflow failed:** the release commit is already on `main`, so fix the problem
  and release the next patch version (`scripts/release.sh 1.2.1`). Delete the tag that
  never got a release with `git push origin :refs/tags/v1.2.0 && git tag -d v1.2.0`.
- **Wrong notes or files in the draft:** edit or delete the draft on GitHub; drafts are not
  visible to users.
- **Published a broken release:** don't replace its files. Mark it as a pre-release or
  delete it, and release a fixed patch version.

## Package notes

- Packages are built on Ubuntu 24.04 (x86_64). The AppImage needs glibc 2.39 or newer;
  the `.deb` depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`.
- The `.deb` and `.rpm` install the udev rule
  `/usr/lib/udev/rules.d/70-labelfoundry-brother-ql.rules` and reload udev after
  installation (`packaging/linux/postinst.sh`).
- To try the packaging locally: `npm run tauri build`; packages appear under
  `target/release/bundle/`.
