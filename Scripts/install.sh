#!/bin/bash
# Install a clean bundle. An old, explicitly paired helper is local-only.
set -euo pipefail
cd "$(dirname "$0")/.."
bundle=dist/Groundrise.app
if [[ ! -d "$bundle" ]]; then bundle=Groundrise.app; fi
codesign --verify --strict --deep -R='identifier "io.mohui666.Groundrise"' "$bundle"
mkdir -p "$HOME/Applications" "$HOME/.local/bin"
dest="$HOME/Applications/Groundrise.app"
stage="$(mktemp -d "$HOME/Applications/.groundrise.XXXXXXXX")"
new="$stage/Groundrise.app"
ditto "$bundle" "$new"
if [[ -e "$dest" ]]; then
  codesign --verify --strict --deep -R='identifier "io.mohui666.Groundrise"' "$dest"
  # The update never reads or exports any key. Only reuse a signed helper
  # from the existing application. Never add this copy to a release.
  if [[ "${KEEP_PAIRED:-1}" == 1 ]]; then
    for prev in GroundrisePaired GroundriseLink; do
      prior="$dest/Contents/Helpers/$prev"
      if [[ -x "$prior" && ! -L "$prior" ]] &&
        codesign --verify --strict -R='identifier "io.mohui666.Groundrise.Link"' "$prior" 2>/dev/null; then
        if ! cmp -s "$prior" "$new/Contents/Helpers/GroundriseLink"; then
          cp -p "$prior" "$new/Contents/Helpers/GroundrisePaired"
          codesign --force --sign "${SIGN_IDENTITY:--}" --identifier io.mohui666.Groundrise "$new"
        fi
        break
      fi
    done
  fi
fi
codesign --verify --strict --deep "$new"
if [[ -e "$dest" ]]; then mv "$dest" "$stage/previous.bundle"; fi
if ! mv "$new" "$dest"; then
  if [[ -d "$stage/previous.bundle" ]]; then mv "$stage/previous.bundle" "$dest"; fi
  exit 1
fi
cli="$HOME/.local/bin/groundrise"
if [[ -e "$cli" || -L "$cli" ]]; then mv "$cli" "$stage/previous-cli"; fi
install -m 755 Scripts/groundrise "$cli"
codesign --verify --strict --deep "$dest"
printf 'Groundrise → %s\n' "$dest"
if [[ -e "$stage/previous.bundle" ]];then printf '上一版已留在 %s\n' "$stage";fi
