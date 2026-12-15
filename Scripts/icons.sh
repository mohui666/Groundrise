#!/bin/bash
# Regenerate every icon and the three moving layers from one Rust drawing.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
mkdir -p target assets/brand
stage="$(mktemp -d "$PWD/target/identity.XXXXXXXX")"
cargo run --locked --example identity -- "$stage"
if [[ "$(uname -s)" = Darwin ]]; then
  iconutil -c icns "$stage/AppIcon.iconset" -o "$stage/AppIcon.icns"
  cp "$stage/AppIcon.icns" assets/brand/
fi
cp "$stage"/{sky,sun,reflection,groundrise}.png "$stage/groundrise.ico" assets/brand/
printf '%s\n' "$stage"
