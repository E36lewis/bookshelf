#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

CS_GEN_REV=e10ce410eb3a10cc19c7928b93ea8d84e038c034
TOOLS=target/tools

cargo build -q -p bookshelf-ffi
case "$(uname -s)" in
  Darwin) lib=target/debug/libbookshelf_ffi.dylib ;;
  *) lib=target/debug/libbookshelf_ffi.so ;;
esac

swift_tmp=$(mktemp -d)
cargo run -q -p uniffi-bindgen -- generate --library "$lib" --language swift \
  --out-dir "$swift_tmp" --no-format
cp "$swift_tmp/bookshelf_ffi.swift" apple/BookshelfKit/Sources/BookshelfFFI/
cp "$swift_tmp/bookshelf_ffiFFI.h" apple/BookshelfKit/Headers/
cp "$swift_tmp/bookshelf_ffiFFI.modulemap" apple/BookshelfKit/Headers/module.modulemap
rm -rf "$swift_tmp"

if [ ! -x "$TOOLS/bin/uniffi-bindgen-cs" ]; then
  cargo install -q --locked --git https://github.com/NordSecurity/uniffi-bindgen-cs \
    --rev "$CS_GEN_REV" --root "$TOOLS" uniffi-bindgen-cs
fi
"$TOOLS/bin/uniffi-bindgen-cs" --library "$lib" --out-dir windows/Bookshelf.Core/Generated --no-format

echo "Bindings regenerated."
