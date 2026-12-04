#!/usr/bin/env bash
# Renders packaging/icons/podboost.svg into the hicolor PNGs and the Windows .ico.
# Needs rsvg-convert (librsvg2-bin) and ImageMagick. Run from anywhere.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
id="io.github._1985epma.PodBoost"
svg="$here/podboost.svg"

for size in 16 32 48 64 128 256 512; do
  dir="$here/hicolor/${size}x${size}/apps"
  mkdir -p "$dir"
  rsvg-convert -w "$size" -h "$size" "$svg" -o "$dir/$id.png"
done

ico_inputs=()
for size in 16 24 32 48 64 128 256; do
  if [[ $size == 24 ]]; then
    tmp="$(mktemp --suffix=.png)"
    rsvg-convert -w 24 -h 24 "$svg" -o "$tmp"
    ico_inputs+=("$tmp")
  else
    ico_inputs+=("$here/hicolor/${size}x${size}/apps/$id.png")
  fi
done
mkdir -p "$root/packaging/windows"
convert "${ico_inputs[@]}" "$root/packaging/windows/podboost.ico"
rm -f "${tmp:-}"
echo "Rendered icons from $svg"
