# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- GitHub Actions CI workflow (`fmt`, `clippy`, Linux/macOS `test`, release `build`, and `rustsec` security audit) and Dependabot configuration.
- Expanded integration test coverage for layout edge cases, config parsing, state persistence/locking, and IPC client calls.
- `LICENSE`, `CONTRIBUTING.md`, and crate metadata in `Cargo.toml`.

### Changed
- Replaced `unsafe` `libc::flock` with safe `std::fs::File::lock` (`#![forbid(unsafe_code)]`).
- Improved fallback state directory resolution to prefer `$XDG_STATE_HOME` / `~/.local/state` over `/tmp`.

## [0.1.0] - 2026-11-14

### Added
- Initial release with `main-vertical`, `main-horizontal`, `even-horizontal`, `even-vertical`, and `tiled` layouts, `cycle`, `refresh`, `new-pane`, and `toggle-auto`.
