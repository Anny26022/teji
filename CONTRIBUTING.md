# Contributing

`rustup` installs the Rust version pinned in `rust-toolchain.toml` on the first build. Before you send a change, run what CI runs:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests run against local mock servers. They never call Dhan. Never put a real token, client ID or account reply in a test, an issue or a pull request.

`docs/CLI_REFERENCE.md` is generated. After you change help text, run `cargo build && python3 scripts/gen-cli-reference.py`.

To try a change by hand, run `python3 scripts/demo.py`. It starts teji against a made-up Dhan, where no order is real.

## How it fits together

Read [Architecture](docs/architecture.md) first. It shows where everything is, how a request reaches Dhan, and how the live feeds work. `mock_responses/` holds the Kite-shaped replies that the inherited tests use.

## Order safety

Changes to orders must keep these rules:

- Nothing is sent without `teji trading on` and a confirmation.
- An order whose result is unknown is looked up, and never sent again.
- A dry run shows exactly what would be sent.

## Releasing

1. Set the version in `Cargo.toml`, run `cargo build`, and add a section for it to `CHANGELOG.md`.
2. After that is on `main`, tag it: `git tag v0.1.0 && git push origin v0.1.0`.

GitHub then builds the five downloads, tries each installer and publishes the release. It stops if the tag, `Cargo.toml` and the changelog disagree.
