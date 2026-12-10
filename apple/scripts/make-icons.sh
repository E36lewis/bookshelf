#!/usr/bin/env bash
set -euo pipefail
apple="$(cd "$(dirname "$0")/.." && pwd)"
svg="$apple/icon/AppIcon.svg"
catalog="$apple/Bookshelf/Assets.xcassets"
out="$catalog/AppIcon.appiconset"

render() {
  if command -v rsvg-convert >/dev/null; then
    rsvg-convert --width "$1" --height "$1" --output "$2" "$svg"
  elif command -v inkscape >/dev/null; then
    inkscape "$svg" --export-type=png --export-filename="$2" -w "$1" -h "$1" 2>/dev/null
  else
    echo "Needs rsvg-convert or inkscape to render $svg." >&2
    exit 1
  fi
}

rm -rf "$out"
mkdir -p "$out"
cat >"$catalog/Contents.json" <<'JSON'
{
  "info" : {
    "author" : "xcode",
    "version" : 1
  }
}
JSON

images=""
for points in 16 32 128 256 512; do
  for scale in 1 2; do
    pixels=$((points * scale))
    suffix=""
    if [ "$scale" = 2 ]; then suffix="@2x"; fi
    file="icon_${points}x${points}${suffix}.png"
    render "$pixels" "$out/$file"
    images+="${images:+,
}    {
      \"filename\" : \"$file\",
      \"idiom\" : \"mac\",
      \"scale\" : \"${scale}x\",
      \"size\" : \"${points}x${points}\"
    }"
  done
done

cat >"$out/Contents.json" <<JSON
{
  "images" : [
$images
  ],
  "info" : {
    "author" : "xcode",
    "version" : 1
  }
}
JSON

if command -v oxipng >/dev/null; then
  oxipng -q -o 4 --strip safe "$out"/*.png
fi
echo "Wrote $out"
