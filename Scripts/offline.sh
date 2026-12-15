#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p .build
files=()
for src in Sources/*.swift; do
    case "$src" in
    Sources/Main.swift|Sources/Check.swift|Sources/Interface.swift|Sources/Control.swift|Sources/Session.swift) continue ;;
    esac
    files+=("$src")
done
swiftc -parse-as-library -swift-version 5 -target arm64-apple-macosx15.0 "${files[@]}" Tests/Offline.swift -o .build/Offline
.build/Offline
