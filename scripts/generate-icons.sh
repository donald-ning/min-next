#!/usr/bin/env sh
set -eu

# Regenerate assets/icons/min-next-{16,32,64,128,256,512,1024}.png and
# min-next.icns from the SVG master. Requires rsvg-convert (brew install
# librsvg) and macOS iconutil.

root=$(cd "$(dirname "$0")/.." && pwd)
icons="$root/assets/icons"
svg="$icons/min-next.svg"

command -v rsvg-convert >/dev/null || {
    echo "rsvg-convert not found (brew install librsvg)" >&2
    exit 1
}
command -v iconutil >/dev/null || {
    echo "iconutil not found (macOS only)" >&2
    exit 1
}

for size in 16 32 64 128 256 512 1024; do
    rsvg-convert -w "$size" -h "$size" "$svg" -o "$icons/min-next-$size.png"
done

iconset=$(mktemp -d)/min-next.iconset
mkdir -p "$iconset"
trap 'rm -rf "$(dirname "$iconset")"' EXIT

cp "$icons/min-next-16.png" "$iconset/icon_16x16.png"
cp "$icons/min-next-32.png" "$iconset/icon_16x16@2x.png"
cp "$icons/min-next-32.png" "$iconset/icon_32x32.png"
cp "$icons/min-next-64.png" "$iconset/icon_32x32@2x.png"
cp "$icons/min-next-128.png" "$iconset/icon_128x128.png"
cp "$icons/min-next-256.png" "$iconset/icon_128x128@2x.png"
cp "$icons/min-next-256.png" "$iconset/icon_256x256.png"
cp "$icons/min-next-512.png" "$iconset/icon_256x256@2x.png"
cp "$icons/min-next-512.png" "$iconset/icon_512x512.png"
cp "$icons/min-next-1024.png" "$iconset/icon_512x512@2x.png"

iconutil -c icns "$iconset" -o "$icons/min-next.icns"
echo "icons written to $icons"