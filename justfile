
default:
    @just --list

build:
    cargo build

build-release:
    cargo build --release

[no-exit-message]
run *ARGS:
    cargo run -- {{ARGS}}

run-release *ARGS:
    cargo run --release -- {{ARGS}}

test:
    cargo test --workspace

test-mocks:
    cargo test --workspace --test client_mocks

perf-replay:
    cargo test --workspace --offline --locked --release --lib tui::app::perf::tick_replay -- --exact --ignored --nocapture --test-threads=1

test-verbose:
    cargo test --workspace -- --nocapture

check:
    cargo check

fmt:
    cargo fmt

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --workspace --all-targets -- -D warnings

clean:
    cargo clean

watch:
    cargo watch -x build

watch-run *ARGS:
    cargo watch -x "run -- {{ARGS}}"

install:
    cargo install --path .

uninstall:
    cargo uninstall teji
