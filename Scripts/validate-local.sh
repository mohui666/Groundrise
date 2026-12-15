#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
dir=.build/validation
mkdir -p "$dir"
app="$dir/Validation.app"
mkdir -p "$app/Contents/MacOS"
cp Info.plist "$app/Contents/"
Scripts/build-link.sh "$app"
swiftc -parse-as-library -swift-version 5 -target arm64-apple-macosx15.0 Tests/WindowFixture.swift -o "$dir/WindowFixture"
swiftc -parse-as-library -swift-version 5 -target arm64-apple-macosx15.0 -D GR_VALIDATION Sources/*.swift Tests/Validation.swift -o "$app/Contents/MacOS/Groundrise"
codesign --force --sign - "$app"
"$app/Contents/MacOS/Groundrise" --self-test "$@"
