# Changelog

All notable changes to the Bunzo VS Code extension will be documented in this file.

## 0.8.0

Initial publication of the official Bunzo extension to the Visual Studio Marketplace.

### Added
- **Syntax Highlighting**: Complete syntax coloring for Bunzo keywords, operators, classes, types, and literals.
- **Language Server Protocol (LSP)**: Integrated client communicating with the compiler's LSP daemon.
- **Formatter**: Formatting support using the compiler's built-in formatting engine (`bzc fmt`).
- **Diagnostics**: Real-time syntax and semantic check highlights.
- **Hover Information**: Tooltips showing documentation for language keywords and built-in functions.
- **Go To Definition**: Navigation to variable, function, struct, and class declarations.
- **Compiler integration**: Settings to configure the compiler path (`bunzo.compilerPath`) and select LSP engine (`bunzo.useCompilerLsp`).
