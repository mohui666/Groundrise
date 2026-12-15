#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
app=dist/Groundrise.app
mkdir -p .build "$app/Contents/"{MacOS,Resources}
cp Info.plist "$app/Contents/"
Scripts/build-link.sh "$app"
swiftc -swift-version 5 -target arm64-apple-macosx15.0 -parse-as-library -O Sources/*.swift -o "$app/Contents/MacOS/Groundrise"
if [[ -f Scripts/Icon.swift ]]; then
    swift Scripts/Icon.swift
    iconutil -c icns .build/AppIcon.iconset -o "$app/Contents/Resources/AppIcon.icns"
fi
codesign --force --sign "${SIGN_IDENTITY:--}" --identifier io.mohui666.Groundrise "$app"
codesign --verify --strict "$app"
