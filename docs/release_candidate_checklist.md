# Bunzo Release Candidate Checklist

This checklist defines the formal validation pipeline for publishing a new release of the Bunzo programming language toolchain. Every release candidate (RC) must pass all items in this checklist before publishing.

---

## 1. Automated Testing & Validation

Run the E2E packaging pipeline to verify code formatting, unit tests, integration tests, package building, and layout validation:

```bash
cargo xtask release
```

- [ ] **Code Formatting**: `cargo fmt --check` passes without errors.
- [ ] **Linter Check**: `cargo clippy --all-targets` has 0 warnings or errors.
- [ ] **Unit & Integration Suite**: `cargo test` passes all tests (including standard library and REPL tests).
- [ ] **Regression Suite**: `cargo test --test regression_tests` successfully runs and passes all 24 stress and regression tests (frontend, C codegen, and interpreter).
- [ ] **Xtask Package Assembler**: `cargo xtask dist` successfully compiles the release binary and packages portable archives/installers.
- [ ] **Xtask Package Validator**: `cargo xtask validate` verifies checksums, version consistency, and archive layout.

---

## 2. Compiler & Diagnostics Validation

Verify the compiler frontend, interpreter, and C backend diagnostics:

- [ ] **Version Command**: `target/release/bzc --version` outputs the exact expected version (e.g., `0.8.0-alpha`).
- [ ] **Help Command**: `target/release/bzc --help` runs and displays valid command-line usage instructions.
- [ ] **New Project Command**: `target/release/bzc new my_test_project` successfully creates a project directory with `bunzo.toml` and a template source file.
- [ ] **Interpreter Execution**: `target/release/bzc run my_test_project/my_test_project.bz` executes and correctly interprets the code.
- [ ] **C Backend Validation**: `target/release/bzc build my_test_project/my_test_project.bz -o my_test_project/test.exe` compiles, generates C code, builds a native executable, and runs correctly.
- [ ] **Diagnostics Integrity**: Invalid syntax/semantic/type/import errors emit structured diagnostic codes (e.g. `BZ0001` through `BZ1028`) with correct line/column locations and without internal panics.
- [ ] **C Backend OOP Diagnostic**: Compiling OOP code (classes/structs/interfaces/enums) using `bzc build` fails gracefully with diagnostic `error[BZ1008]`.

---

## 3. Formatting & LSP Validation

- [ ] **Code Formatting**: `target/release/bzc fmt --check` runs on the codebase and detects any non-conforming styles.
- [ ] **Code Reformatting**: Running `target/release/bzc fmt <file.bz>` reformats the target file correctly.
- [ ] **LSP Launch**: `target/release/bzc lsp` runs and successfully starts the Language Server Protocol handler over stdin/stdout.
- [ ] **LSP Capabilities**: The LSP handles JSON-RPC initialization, document synchronization, diagnostics, and hover operations correctly.

---

## 4. Documentation & Examples Validation

- [ ] **User Manual**: `docs/user_manual.md` is up-to-date and contains correct code examples.
- [ ] **Release Engineering Guide**: `docs/release_engineering.md` has updated directory layouts and command references.
- [ ] **Examples Compilation**: All `.bz` files under `/examples/` are verified to be syntactically valid and compile/interpret successfully.
- [ ] **Changelog**: `CHANGELOG.md` has a new release entry with the correct version tag, release date, and detailed changelog items.

---

## 5. Staged Release Assets Audit

Verify that the `/release/` directory contains all 7 required release assets:

| Asset Path | Kind | Required Checks |
| :--- | :--- | :--- |
| `release/portable/bunzo-<version>-windows-x64.zip` | Portable Zip | Zipped layout matches exact specification; includes LLVM toolchain, stdlib, runtime, and examples. |
| `release/installer/bunzo-<version>-windows-x64-setup.exe` | Windows Installer | Non-empty setup executable; digital signature or metadata validated. |
| `release/metadata/release-metadata.json` | Metadata | JSON schema valid; version matches exactly. |
| `release/manifests/manifest.json` | Manifest | Multi-architecture manifest valid. |
| `release/checksums/bunzo-<version>-windows-x64.zip.sha256` | Checksum | Archive SHA256 checksum file is valid. |
| `release/checksums/bunzo-<version>-windows-x64-setup.exe.sha256` | Checksum | Installer SHA256 checksum file is valid. |

---

## 6. End-to-End Installer Verification

Deploy and test the installer on a clean target Windows environment:

- [ ] **Interactive Setup**: Running `bunzo-<version>-windows-x64-setup.exe` prompts a user-friendly wizard, license agreement, and destination folder selection.
- [ ] **Path Registration**: The installer registers the binary folder in the user's `PATH` environment variable.
- [ ] **Command Execution in New Shell**: Opening a fresh Command Prompt or PowerShell shell and running `bzc --version` succeeds.
- [ ] **Toolchain Verification**: Running `bzc build` compiles a test project to a native executable using the bundled LLVM toolchain without external compiler dependencies.
- [ ] **Clean Uninstallation**: Running the uninstaller from Windows "Apps & Features" cleanly removes all files, binaries, standard libraries, and environment variables.
