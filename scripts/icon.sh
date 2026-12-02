#!/bin/sh
# Make packaging/icon.icns from packaging/icon.svg. Needs rsvg-convert
# (`brew install librsvg`); run it after changing the drawing.
set -eu
cd "$(dirname "$0")/.."
set_dir=$(mktemp -d)/icon.iconset
mkdir -p "$set_dir"
for size in 16 32 128 256 512; do
    rsvg-convert -w "$size" -h "$size" packaging/icon.svg -o "$set_dir/icon_${size}x${size}.png"
    rsvg-convert -w $((size * 2)) -h $((size * 2)) packaging/icon.svg -o "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o packaging/icon.icns
rm -rf "$(dirname "$set_dir")"
echo "packaging/icon.icns"
