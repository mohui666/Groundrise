#!/bin/bash
# macOS packaging glue. All executables and settings transactions are Rust.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=15.0
export COPYFILE_DISABLE=1
if [[ -z "${RUSTFLAGS:-}" && -z "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then
  export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=."
fi
mkdir -p .build dist
stage="$(mktemp -d "$PWD/.build/package.XXXXXXXX")"
bundle="$stage/Groundrise.app"
c="$bundle/Contents"
mkdir -p "$c"/{MacOS,Helpers,Resources/{album,brand}}
target="${CARGO_TARGET_DIR:-target}"
if [[ "${UNIVERSAL:-0}" == 1 ]]; then
  for arch in aarch64 x86_64; do
    cargo build --locked --bins --release --target "$arch-apple-darwin"
  done
  for name in groundrise groundrise-link; do
    lipo -create "$target"/{aarch64,x86_64}-apple-darwin/release/"$name" -output "$stage/$name"
  done
  bin="$stage"
else
  cargo build --locked --release --bins
  bin="$target/release"
fi
install -m 755 "$bin/groundrise" "$c/MacOS/Groundrise"
install -m 755 "$bin/groundrise-link" "$c/Helpers/GroundriseLink"
cp Info.plist "$c/"
cp assets/album/*.png "$c/Resources/album/"
cp assets/brand/*.png "$c/Resources/brand/"
cp assets/brand/AppIcon.icns "$c/Resources/"
codesign --sign "${SIGN_IDENTITY:--}" --force --identifier io.mohui666.Groundrise.Link "$c/Helpers/GroundriseLink"
codesign --sign "${SIGN_IDENTITY:--}" --force --identifier io.mohui666.Groundrise "$bundle"
codesign --verify --strict --deep "$bundle"
if [[ -e dist/Groundrise.app ]]; then
  mv dist/Groundrise.app "$stage/previous.bundle"
fi
mv "$bundle" dist/Groundrise.app
printf '%s\n' "$PWD/dist/Groundrise.app"
