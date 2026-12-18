# Contributing to Ztorage

Thanks for helping! This guide keeps contributions quick to review.

## Ground rules

- Be kind. Everyone must follow the [Code of Conduct](CODE_OF_CONDUCT.md).
- For anything bigger than a small fix, **open an issue first** so we can agree on the approach before you invest time.
- Keep changes focused: one pull request, one topic.
- Do not add dependencies for things a few lines of code or the standard library can do. The app is deliberately small.

## Development setup

You need [Rust](https://rustup.rs/) (stable). On Linux also `libdbus-1-dev pkg-config libxkbcommon-dev libwayland-dev libx11-dev`.

```sh
cargo run
```

Judge memory and speed with a **release** build (`cargo run --release`); the debug build is much heavier.

## Before you open a pull request

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

- Add or update a test for new Rust logic. `crates/core/src/lib.rs` has examples that run against a local folder, so they need no cloud account.
- If you change colors, edit `apps/desktop/src/theme.rs`. `cargo test` fails if a pair drops below WCAG 2.2 AA (4.5:1 for text, 3:1 for UI).
- UI must stay keyboard accessible and have accessible names for icon-only buttons.
- Update `CHANGELOG.md` under **Unreleased**.

## Commit messages and PRs

Use short, imperative commit subjects, for example `Fix rename on S3 folders`. Describe *why* in the pull request, and include a screenshot for UI changes.

## Testing a provider

Never commit real credentials, screenshots or logs that show them. When reporting bugs, redact bucket names and keys.

## License

By contributing you agree that your contributions are licensed under the [MIT License](LICENSE).
