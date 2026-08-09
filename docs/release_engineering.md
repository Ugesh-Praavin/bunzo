# Release Engineering – Packaging & Distribution

This document outlines the release, packaging, and distribution processes of the Bunzo compiler.

## Release Process Overview

Bunzo releases are fully automated via `cargo xtask` and GitHub Actions. All build assets are derived from a single source of truth version located in `compiler/Cargo.toml`.

To compile, test, package, and validate a release candidate locally, run:
```bash
cargo xtask release
```

---

## Command Reference

The `cargo xtask` runner exposes the following subcommands:

### 1. `cargo xtask clean`
Removes the `release/` directory and any temporary build assets.

### 2. `cargo xtask dist`
Compiles `bzc` in release mode, gathers all documentation, license, examples, standard libraries, and runtime components. On Windows, it also downloads a portable Clang toolchain, extracts it, and runs the Inno Setup compiler to produce `release/installer/bunzo-<version>-windows-x64-setup.exe`. ZIP archives are built deterministically by sorting file paths alphabetically and normalizing file modification timestamps to the MS-DOS epoch (`1980-01-01 00:00:00`).

### 3. `cargo xtask validate`
Performs release validation checks:
- Checks version consistency across `Cargo.toml`, metadata files, and user documentation.
- Recomputes the SHA256 of the finalized ZIP archive and verifies that it matches the `.sha256` checksum file, `release-metadata.json`, and `manifest.json`.
- Inspects the generated `.zip` or `.tar.gz` archive to verify that all necessary binaries, headers, standard libraries, and examples are present in the expected layout.

### 4. `cargo xtask release`
Runs `cargo fmt --check`, `cargo clippy`, `cargo test`, `cargo build --release`, followed by `cargo xtask dist` and `cargo xtask validate`. It prints a release report at completion.

### 5. `cargo xtask merge <dir1> <dir2> <out_dir>`
Merges platform-specific `manifest.json` files from `dir1` and `dir2` into a single multi-architecture manifest. Used by GitHub Actions.

---

## Release Artifacts Structure

All generated release assets are outputted to the `/release/` directory (which is ignored by Git):

```text
release/
├── portable/
│   └── bunzo-0.8.0-alpha-windows-x64.zip              # Portable zipped archive
├── installer/
│   └── bunzo-0.8.0-alpha-windows-x64-setup.exe        # Compiled Windows installer
├── metadata/
│   └── release-metadata.json                          # Short release metadata
├── checksums/
│   ├── bunzo-0.8.0-alpha-windows-x64.zip.sha256       # Portable archive checksum
│   └── bunzo-0.8.0-alpha-windows-x64-setup.exe.sha256 # Installer checksum
└── notes/
    └── release-notes.md                               # Release notes extracted from CHANGELOG
```

---

## Checksum Verification

Users can manually verify download integrity using the generated checksum:

### Windows (PowerShell)
```powershell
# Get the calculated hash
Get-FileHash .\portable\bunzo-v0.8.0-alpha-windows-x64.zip -Algorithm SHA256

# Or verify against the sha256 file contents
Get-Content .\checksums\bunzo-v0.8.0-alpha-windows-x64.zip.sha256
```

### Linux / macOS
```bash
sha256sum -c checksums/bunzo-v0.8.0-alpha-linux-x64.tar.gz.sha256
```

---

## GitHub Releases CI/CD Pipeline

When a version tag (e.g. `v0.8.0-alpha`) is pushed to GitHub:

1. **Build & Package**: Separate runner jobs build the project on Linux (`ubuntu-latest`) and Windows (`windows-latest`).
2. **Execution of `cargo xtask release`**: Each job runs the E2E release pipeline.
3. **Download & Consolidation**: A final orchestration job pulls both Linux and Windows artifacts.
4. **Manifest Merging**: It runs `cargo xtask merge` to generate a unified multi-architecture `manifest.json`.
5. **Draft Release**: The assets are uploaded to GitHub Releases as a **draft**. The release remains invisible to the public until a maintainer reviews the draft and publishes it manually.

---

## Versioning Policy

Bunzo uses **Semantic Versioning (SemVer)**:
- **Major**: Breaking changes in syntax, semantics, or standard library behaviors.
- **Minor**: Backward-compatible new features, built-in functions, or tool improvements.
- **Patch**: Bug fixes, minor linter adjustments, or performance enhancements.
- **Prerelease**: Suffixed with `-alpha` or `-beta` (e.g., `0.8.0-alpha`).

---

## Release Procedure Reference

### 1. Tagging Process
To trigger a new official release, a semantic version tag (prefixed with `v`) must be created and pushed:
```bash
# 1. Update version in compiler/Cargo.toml and installer.iss to "0.8.0-alpha"
# 2. Add release entry to CHANGELOG.md (e.g. ## [v0.8.0-alpha] - YYYY-MM-DD)
# 3. Commit the changes:
git commit -am "Prepare release v0.8.0-alpha"

# 4. Create local semantic tag:
git tag -a v0.8.0-alpha -m "Release v0.8.0-alpha"

# 5. Push tag to upstream repository:
git push origin v0.8.0-alpha
```

### 2. Creating Releases & Draft Review
The pushed version tag automatically triggers the **Release Package** GitHub Actions workflow:
1. The CI pipeline executes E2E validations (code formatting, clippy, unit & integration tests, release package building, and self-validations).
2. It automatically creates a new **Draft Release** on GitHub.
3. Assets (`.exe` installer, `.zip` portable package, `.sha256` checksums, `release-metadata.json`, and `release-notes.md`) are attached to the draft.
4. The draft release body is populated with release notes extracted from `CHANGELOG.md`.

### 3. Publishing
Maintainers must manually review the draft release on GitHub:
1. Verify the release title matches the version (e.g., `v0.8.0-alpha`).
2. Review the autogenerated release notes for formatting and correctness.
3. Ensure all 7 required release assets are attached.
4. Click **Publish Release** to make it public.

### 4. Rollback Procedure
If a defect is identified before publishing the draft:
1. Delete the draft release from the GitHub UI.
2. Delete the remote Git tag:
   ```bash
   git push origin :refs/tags/v0.8.0-alpha
   ```
3. Delete the local Git tag:
   ```bash
   git tag -d v0.8.0-alpha
   ```
4. Address the issues, update code, commit, and re-create a new version tag (e.g., `v0.8.0-alpha.2` or patch version `v0.8.1` depending on release staging).
