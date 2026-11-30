# Releasing TallyDesklet

The project uses the MIT license and the public `saeedt20` maintainer identity.

## Build and validate

Use Rust 1.85 or newer and install the system dependencies in the
[build instructions](../README.md#build-and-test). For a release, use the
oldest supported Ubuntu/Mint base for the architecture you are packaging.

Update the version in `Cargo.toml`, regenerate `Cargo.lock` and add a matching
upstream version to `debian/changelog`. Update `CHANGELOG.md` and the
release summary and upgrade instructions in `docs/RELEASE_NOTES.md`.

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
./scripts/build-deb.sh
./scripts/gui-check.sh
./scripts/gui-check.sh --composited
./scripts/gui-check.sh --hidpi
(cd dist && sha256sum -c SHA256SUMS)
```

The rootless build creates `dist/tallydesklet_<version>_<architecture>.deb`
and `dist/SHA256SUMS`. Check `dpkg-deb --info`, `dpkg-deb --contents` and
`lintian` against the new package. For the standard Debian build, use
`dpkg-buildpackage -us -uc -b` with the dependencies in `debian/control`.
The standard build writes the package to the checkout’s parent directory.
Both build paths use Cargo's lockfile and the same staging routine.

Verify installation, upgrade and removal on a disposable target machine.
Run the GUI tests against an extracted package with
`./scripts/gui-check.sh --installed-root <directory>`. Check native login
startup, display changes and suspend/resume on the target desktop.

## Review before publishing

Review the staged diff and package contents. Keep credentials, user
preferences, usage history, live screenshots and generated packages out of
Git. The preview generator uses fixed example data. The Debian package includes
the text documentation and links to the full-resolution previews on GitHub.
Use the public GitHub noreply identity for commits. [Preview gallery](https://github.com/saeedt20/TallyDesklet/blob/main/docs/examples/README.md)

## Publish

After CI passes on the release commit, push an annotated tag matching
`Cargo.toml`. Set the version to match the release commit.

```sh
version=0.4.1
git tag -a "v$version" -m "TallyDesklet $version"
git push origin "v$version"
```

The tag triggers the release workflow, which builds the package, runs the
tests and attaches the `.deb` and `SHA256SUMS` to the GitHub release. If the
release already exists for that tag, the workflow updates its assets.
