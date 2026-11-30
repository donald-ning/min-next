#!/usr/bin/env sh
set -eu

# The bundler is part of the build; catch syntax errors without a CEF tree.
python3 -m py_compile scripts/bundle-macos-app.py
bash -n scripts/benchmark-macos.sh

cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
