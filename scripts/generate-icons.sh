#!/usr/bin/env sh
set -eu

# Regenerate light/dark PNG variants and ICNS files from their SVG masters,
# then refresh the Xcode asset catalog (AppAssets.xcassets) the macOS bundle
# compiles. Requires rsvg-convert (brew install librsvg) and macOS iconutil.

root=$(cd "$(dirname "$0")/.." && pwd)
icons="$root/assets/icons"

command -v rsvg-convert >/dev/null || {
    echo "rsvg-convert not found (brew install librsvg)" >&2
    exit 1
}
command -v iconutil >/dev/null || {
    echo "iconutil not found (macOS only)" >&2
    exit 1
}

for theme in light dark; do
    svg="$icons/min-next-$theme.svg"
    for size in 16 32 64 128 256 512 1024; do
        rsvg-convert -w "$size" -h "$size" "$svg" -o "$icons/min-next-$theme-$size.png"
    done
    iconset=$(mktemp -d)/min-next-$theme.iconset
    mkdir -p "$iconset"
    cp "$icons/min-next-$theme-16.png" "$iconset/icon_16x16.png"
    cp "$icons/min-next-$theme-32.png" "$iconset/icon_16x16@2x.png"
    cp "$icons/min-next-$theme-32.png" "$iconset/icon_32x32.png"
    cp "$icons/min-next-$theme-64.png" "$iconset/icon_32x32@2x.png"
    cp "$icons/min-next-$theme-128.png" "$iconset/icon_128x128.png"
    cp "$icons/min-next-$theme-256.png" "$iconset/icon_128x128@2x.png"
    cp "$icons/min-next-$theme-256.png" "$iconset/icon_256x256.png"
    cp "$icons/min-next-$theme-512.png" "$iconset/icon_256x256@2x.png"
    cp "$icons/min-next-$theme-512.png" "$iconset/icon_512x512.png"
    cp "$icons/min-next-$theme-1024.png" "$iconset/icon_512x512@2x.png"
    iconutil -c icns "$iconset" -o "$icons/min-next-$theme.icns"
    rm -rf "$(dirname "$iconset")"
done
# AppAssets.xcassets holds copies of these PNGs: the classic ten-slot AppIcon for
# Finder, and the MinNextIcon* image sets that carry the light/dark Dock pairs.
catalog="$icons/AppAssets.xcassets"
for set in AppIcon MinNextIcon16 MinNextIcon128 MinNextIcon; do
    for png in "$catalog/$set.imageset"/*.png "$catalog/$set.appiconset"/*.png; do
        [ -f "$png" ] || continue
        cp "$icons/$(basename "$png")" "$png"
    done
done

echo "icons written to $icons"
