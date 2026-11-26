#!/usr/bin/env sh
set -eu

cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
