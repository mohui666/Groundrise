#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
base=.build/link
mkdir -p "$base" "$1/Contents/Helpers"
out="$base/GroundriseLink"
signature="$(shasum -a 256 Scripts/build-link.sh Link/*.swift Link/QuietKeychain.c Sources/Protocol.swift)"
if [[ ! -x "$out" || ! -f "$base/hash" || "$(cat "$base/hash")" != "$signature" ]] || ! codesign --verify --strict "$out" 2>/dev/null; then
    clang -target arm64-apple-macosx15.0 -c Link/QuietKeychain.c -o "$base/quiet.o"
    swiftc -parse-as-library -swift-version 5 -target arm64-apple-macosx15.0 -O Sources/Protocol.swift Link/*.swift "$base/quiet.o" -o "$base/new"
    codesign --sign "${SIGN_IDENTITY:--}" --force --identifier io.mohui666.Groundrise.Link "$base/new"
    mv "$base/new" "$out"
    printf '%s' "$signature" > "$base/hash"
fi
cp -p "$out" "$1/Contents/Helpers/GroundriseLink"

# A local upgrade may retain its previously authorized, signed networking
# helper. Never fetch one or import a different executable on a fresh build.
prior=".build/authorized/GroundriseLink"
installed="$HOME/Applications/Groundrise.app/Contents/Helpers"
paired="$1/Contents/Helpers/GroundrisePaired"
if [[ -x "$prior" ]] && ! cmp -s "$prior" "$out" &&
    { cmp -s "$prior" "$installed/GroundriseLink" || cmp -s "$prior" "$installed/GroundrisePaired"; } &&
    codesign --verify --strict -R='identifier "io.mohui666.Groundrise.Link"' "$prior" 2>/dev/null; then
    cp -p "$prior" "$paired"
elif [[ -f "$paired" ]]; then
    unlink "$paired"
fi
