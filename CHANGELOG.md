# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Release workflow (`.github/workflows/release.yml`) building macOS/Linux (arm64/x86_64) archives with `SHA256SUMS` and GitHub build provenance attestations.
- OSS files (`SECURITY.md`, issue templates, PR template) and generated Homebrew formula release asset (`herdr-tilish.rb` for `aleksandara/homebrew-tap`).
- `MSRV (1.89)` and `version-sync` CI jobs, plus `--locked` on Clippy and job timeouts.
- `layout_matches` helper to skip redundant reshapes when a tab already matches the desired layout.
- MRU focus restoration when closing panes, plus `swap-prev` and `swap-next` actions.

### Fixed
- Guard and recover staging-tab panes during burst `pane.created` events and move failures; never close a non-empty staging tab.
- Guard `main_ratio` against `NaN`, stop focus suppression on non-reshaping events, bound backward clock-jump suppression windows, ignore `"error": null` / handle EOF in `HerdrClient`, and remove the `env::set_var` race in client tests.

## [0.1.0] - 2026-11-14

### Added
- Initial release with `main-vertical`, `main-horizontal`, `even-horizontal`, `even-vertical`, and `tiled` layouts, `cycle`, `refresh`, `new-pane`, and `toggle-auto`.
- GitHub Actions CI workflow (`fmt`, `clippy`, Linux/macOS `test`, release `build`, and `rustsec` security audit) and Dependabot configuration.
- Safe `std::fs::File::lock` (`#![forbid(unsafe_code)]`), XDG state directory fallback, `LICENSE`, `CONTRIBUTING.md`, and integration test suite.
