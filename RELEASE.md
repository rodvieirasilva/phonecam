# PhoneCam Release Process

This document defines the end-to-end release procedure for **PhoneCam** (see also [docs/release-process.md](docs/release-process.md)).

## 1. Versioning Strategy
- PhoneCam follows **Semantic Versioning** (`MAJOR.MINOR.PATCH`).
- Version metadata is sourced from `Cargo.toml` (`CARGO_PKG_VERSION`) and enriched at build time by `build.rs` with the short Git SHA (`PHONECAM_GIT_SHA`), UTC ISO-8601 build timestamp (`PHONECAM_BUILD_TIMESTAMP`), and release tag URL (`https://github.com/rodvieirasilva/phonecam/releases/tag/vX.Y.Z`).
- Bump versions in sync across: `Cargo.toml`, `Cargo.lock`, `pkgbuild/PKGBUILD`, and `README.md`.

## 2. Pre-Release Quality Gates
Every check below must pass cleanly before tagging:
```bash
# Formatting, strict Clippy, ShellCheck, actionlint, and Gitleaks secret scan
mise run check

# Dependency vulnerability audit
mise run audit

# Full unit, integration, and GTK4 UI suite (with Xvfb on headless hosts)
mise run test

# Cross-compile optimized ARM64 (aarch64) binary
mise run build:arm64

# End-to-end verification suites
mise run test:tui
mise run test:ocr
mise run test:perf
mise run test:reconnect
mise run test:browser
mise run test:e2e
```

## 3. Tagging & Automated Publishing
```bash
git add -A
git commit -m "chore(release): bump version to vX.Y.Z"
git push origin master
git tag -a vX.Y.Z -m "Release vX.Y.Z"
git push origin vX.Y.Z
```
Pushing `v*` triggers `.github/workflows/release.yml`, which builds `x86_64` and `aarch64` tarballs with SHA-256 checksums and publishes the GitHub Release.

## 4. Post-Release Verification
1. Download the published `.tar.gz` and `.sha256` from GitHub Releases and verify `sha256sum -c`.
2. Run `./phonecam version --json` and verify `version`, `git_sha`, `build_timestamp`, and `release_url`.
3. Test `phonecam install --user --dry-run` and clean install/uninstall.

## 5. Rollback Procedure
If a critical regression is discovered after publishing `vX.Y.Z`:
1. Mark the GitHub Release as **pre-release** or delete the broken assets via `gh release edit vX.Y.Z --prerelease` / `gh release delete vX.Y.Z`.
2. Cut a hotfix patch tag (`vX.Y.(Z+1)`) reverting the offending commit rather than force-moving an already-consumed public tag.
3. Update `pkgbuild/PKGBUILD` and re-run `makepkg -fsi` to restore a known-good package.
