#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p "$HOME/Applications" "$HOME/.local/bin"
codesign --verify --strict dist/Groundrise.app
ditto dist/Groundrise.app "$HOME/Applications/Groundrise.app"
install -m 755 Scripts/groundrise "$HOME/.local/bin/groundrise"
codesign --verify --strict "$HOME/Applications/Groundrise.app"
"$HOME/.local/bin/groundrise" status
