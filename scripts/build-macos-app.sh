#!/usr/bin/env bash
# Build min-next-app on macOS.
#
#   scripts/build-macos-app.sh              # mock engine, debug binary
#   scripts/build-macos-app.sh --cef        # CEF engine, bundles the .app
#   scripts/build-macos-app.sh --release    # release profile
#   scripts/build-macos-app.sh --cef --run  # build + bundle + open the app
#
# The CEF build needs the runtime in $CEF_PATH (default ~/.local/share/cef);
# see docs/DEVELOPMENT.md. The bundle is written to target/bundle/Min Next.app.
set -euo pipefail

usage() {
    sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
}

engine=mock
profile=debug
run=0
verify=0

for arg in "$@"; do
    case "$arg" in
        --cef) engine=cef ;;
        --release) profile=release ;;
        --run) run=1 ;;
        --verify) verify=1 ;;
        -h|--help) usage; exit 0 ;;
        *)
            echo "unknown option: $arg" >&2
            usage >&2
            exit 2
            ;;
    esac
done

cd "$(dirname "$0")/.."

# cargo writes to $CARGO_TARGET_DIR when it is set (this machine shares one across
# projects), so resolve the artifact the same way cargo did.
target_dir="${CARGO_TARGET_DIR:-$PWD/target}"

if [ "$verify" -eq 1 ]; then
    ./scripts/verify-m0.sh
fi

cargo_args=(-p min-next-app)
if [ "$profile" = release ]; then
    cargo_args+=(--release)
fi

if [ "$engine" = cef ]; then
    export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
    if [ ! -d "$CEF_PATH" ]; then
        echo "CEF runtime not found at $CEF_PATH" >&2
        echo "run export-cef-dir from a cef-rs checkout first (see docs/DEVELOPMENT.md)" >&2
        exit 1
    fi
    cargo build "${cargo_args[@]}" --features cef
    bundle_args=(
        --binary "$target_dir/$profile/min-next-app"
        --helper-binary "$target_dir/$profile/min-next-helper"
    )
    if [ "$profile" = debug ]; then
        # A dev-profile app binary is ~8x the release one; the bundler refuses
        # it unless this flag says the size is expected.
        bundle_args+=(--debug)
    fi
    python3 scripts/bundle-macos-app.py "${bundle_args[@]}"
    app="target/bundle/Min Next.app"
    echo "built $app (CEF, $profile)"
    if [ "$run" -eq 1 ]; then
        open "$app"
    fi
else
    cargo build "${cargo_args[@]}"
    binary="$target_dir/$profile/min-next-app"
    echo "built $binary (mock, $profile)"
    if [ "$run" -eq 1 ]; then
        exec "$binary"
    fi
fi