#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/../.." && pwd)"
svg="$repo/packaging/com.bookshelf.Bookshelf.svg"
ico="$repo/windows/Bookshelf/Assets/Bookshelf.ico"

mkdir -p "$repo/target"
work="$(mktemp -d "$repo/target/make-icon.XXXXXX")"
trap 'rm -rf "$work"' EXIT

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

sizes="256 64 48 40 32 24 20 16"
for size in $sizes; do render "$size" "$work/$size.png"; done
if command -v oxipng >/dev/null; then
  oxipng -q -o 4 --strip safe "$work"/*.png
fi

mkdir -p "$(dirname "$ico")"
python3 - "$ico" "$work" $sizes <<'PY'
import struct
import sys

ico, work, sizes = sys.argv[1], sys.argv[2], [int(s) for s in sys.argv[3:]]
images = []
for size in sizes:
    with open(f"{work}/{size}.png", "rb") as f:
        png = f.read()
    if png[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", png[16:24]) != (size, size):
        sys.exit(f"{size}.png isn't a {size} x {size} PNG")
    images.append((size, png))

header = struct.pack("<HHH", 0, 1, len(images))
offset = len(header) + 16 * len(images)
entries, data = b"", b""
for size, png in images:
    entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(png), offset + len(data))
    data += png
with open(ico, "wb") as f:
    f.write(header + entries + data)
PY
echo "Wrote $ico ($(wc -c <"$ico") bytes)"
