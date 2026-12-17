# Run `just` to list the recipes. Install just with `cargo install just`
# or `brew install just`.

# List the recipes.
default:
    @just --list --unsorted

# Install the tools the other recipes need. Safe to run again.
setup:
    cargo --version
    rustup toolchain install nightly --profile minimal
    cargo install --locked cargo-llvm-cov cargo-deny cargo-insta cargo-fuzz

# Run every CI check except the minimum-Rust-version build and fuzzing.
check: fmt-check lint coverage conformance schema core-deps deny

# Format the code.
fmt:
    cargo fmt --all

# Fail if the code isn't formatted.
fmt-check:
    cargo fmt --all --check

# Run Clippy, treating warnings as errors.
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Run tests.
test:
    cargo test --workspace --locked

# Run the conformance cases in `conformance/`.
conformance:
    cargo test -p workload --test conformance --locked

# Check the model's and the resolved program's JSON for each conformance input and schema fixture against `schemas/`.
schema:
    cargo test -p workload --test schema --locked

# Run the unit and CLI tests, not the conformance cases, and fail if coverage is below 100%.
coverage:
    cargo llvm-cov --workspace --locked --lib --test cli \
        --fail-under-lines 100 --fail-under-regions 100 --fail-under-functions 100

# Fail if crates/workload has any normal or build dependency.
core-deps:
    #!/bin/sh
    set -eu
    deps=$(cargo tree -p workload -e normal,build --depth 1 --prefix none | tail -n +2)
    if [ -n "$deps" ]; then
        echo "crates/workload must have no dependencies, found:"
        echo "$deps"
        exit 1
    fi
    echo "crates/workload has no dependencies."

# Check dependencies for advisories, licenses, and sources.
deny:
    cargo deny check

# Run each fuzz target for the given number of seconds, seeded with the conformance inputs.
fuzz seconds="60":
    #!/bin/sh
    set -eu
    host=$(rustc +nightly -vV | sed -n 's/^host: //p')
    for target in $(cargo +nightly fuzz list); do
        mkdir -p "fuzz/corpus/$target"
        cargo +nightly fuzz run --target "$host" "$target" "fuzz/corpus/$target" conformance \
            -- -max_total_time={{seconds}}
    done

# Review changed snapshots and accept or reject each one.
review:
    cargo insta review
