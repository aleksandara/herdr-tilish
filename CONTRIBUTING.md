# Contributing to herdr-tilish

Thanks for your interest in contributing!

## Development Requirements

- Rust 1.89 or newer (`rustfmt` and `clippy` components installed)

## Before Opening a Pull Request

Run the same checks that CI enforces:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --all-targets --all-features --locked
cargo test --doc --locked
cargo build --release --locked
```

Please add or update tests in `tests/` for any new behavior or bug fixes.
