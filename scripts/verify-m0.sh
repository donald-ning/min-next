#!/usr/bin/env sh
set -eu

# Keep each source file reviewable: no Rust file above 750 lines.
over=""
for file in $(find crates -name '*.rs'); do
    lines=$(wc -l < "$file")
    if [ "$lines" -gt 750 ]; then
        over="$over$file: $lines lines\n"
    fi
done
if [ -n "$over" ]; then
    echo "source files over the 750-line limit:" >&2
    printf "$over" >&2
    exit 1
fi

# The bundler is part of the build; catch syntax errors without a CEF tree.
python3 -m py_compile scripts/bundle-macos-app.py
bash -n scripts/benchmark-macos.sh

cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
