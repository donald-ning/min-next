#!/usr/bin/env bash
# Package a built .app as a compressed DMG for distribution.
#
#   scripts/package-dmg.sh                          # target/bundle/Min Next.app
#   scripts/package-dmg.sh --app path/to/App.app
#   scripts/package-dmg.sh --out target/dmg/foo.dmg
#
# Build the bundle first (scripts/build-macos-app.sh --cef --release).
# The image contains the app plus an /Applications symlink; it is not signed
# or notarized, so Gatekeeper will warn on other machines.
set -euo pipefail

cd "$(dirname "$0")/.."

app="target/bundle/Min Next.app"
out=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --app)
            app="$2"
            shift 2
            ;;
        --out)
            out="$2"
            shift 2
            ;;
        -h|--help)
            sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            exit 2
            ;;
    esac
done

if [ ! -d "$app" ]; then
    echo "app bundle not found: $app" >&2
    echo "run scripts/build-macos-app.sh --cef --release first" >&2
    exit 1
fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
out="${out:-target/dmg/Min-Next-$version-macos-$arch.dmg}"

staging=$(mktemp -d "${TMPDIR:-/tmp}/min-next-dmg.XXXXXX")
trap 'rm -rf "$staging"' EXIT

ditto "$app" "$staging/$(basename "$app")"
ln -s /Applications "$staging/Applications"

mkdir -p "$(dirname "$out")"
rm -f "$out"
hdiutil create \
    -volname "Min Next" \
    -srcfolder "$staging" \
    -format UDZO \
    -ov \
    "$out" >/dev/null
hdiutil verify "$out" >/dev/null

ls -lh "$out"
shasum -a 256 "$out"