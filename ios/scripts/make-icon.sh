#!/usr/bin/env bash
# Renders docs/assets/logo.svg into the 1024x1024 app icon (ios/Delune/Assets.xcassets/AppIcon.appiconset/AppIcon.png).
#
# iOS masks icons itself, so the logo's rounded corners are squared off first, and the result is flattened
# (App Store Connect rejects icons with an alpha channel). Needs rsvg-convert (`brew install librsvg`);
# falls back to Quick Look (qlmanage) when it's missing. sips does the flattening. macOS only.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
svg="$root/docs/assets/logo.svg"
out="$root/ios/Delune/Assets.xcassets/AppIcon.appiconset/AppIcon.png"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Square corners: drop the rx on the background rect.
sed -E 's/ rx="[0-9.]+"//' "$svg" > "$work/icon.svg"

if command -v rsvg-convert >/dev/null 2>&1; then
  rsvg-convert -w 1024 -h 1024 -b '#0f1226' "$work/icon.svg" -o "$work/render.png"
else
  echo "rsvg-convert not found; rendering with Quick Look" >&2
  qlmanage -t -s 1024 -o "$work" "$work/icon.svg" >/dev/null
  mv "$work/icon.svg.png" "$work/render.png"
fi

# Flatten: a JPEG round trip at full quality has no alpha channel.
sips -s format jpeg -s formatOptions 100 "$work/render.png" --out "$work/flat.jpg" >/dev/null
sips -s format png -z 1024 1024 "$work/flat.jpg" --out "$out" >/dev/null
echo "Wrote $out"
