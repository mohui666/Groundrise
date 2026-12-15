#!/bin/bash
# Install a clean bundle. An old, explicitly paired helper is local-only.
set -euo pipefail
cd "$(dirname "$0")/.."
bundle=dist/Groundrise.app
if [[ ! -d "$bundle" ]]; then bundle=Groundrise.app; fi
codesign --verify --strict --deep -R='identifier "io.mohui666.Groundrise"' "$bundle"
mkdir -p "$HOME/Applications" "$HOME/.local/bin"
dest="$HOME/Applications/Groundrise.app"
if [[ -e "$dest" ]]; then
  codesign --verify --strict --deep -R='identifier "io.mohui666.Groundrise"' "$dest"
fi
stage="$(mktemp -d "$HOME/Applications/.groundrise.XXXXXXXX")"
new="$stage/Groundrise.app"
# Only remove our unused candidate. Leave any previous install and CLI intact.
trap 'if [[ -d "$new" ]]; then /bin/rm -rf "$new"; fi; /bin/rmdir "$stage" 2>/dev/null || :' EXIT
ditto "$bundle" "$new"
if [[ -e "$dest" ]]; then
  # The update never reads or exports any key. Only reuse a signed helper
  # from the existing application. Never add this copy to a release.
  # Never replace a publisher's stable signature with an ad hoc signature.
  if [[ "${KEEP_PAIRED:-1}" == 1 ]] &&
    codesign -dv --verbose=2 "$bundle" 2>&1 | grep -Fx 'Signature=adhoc' >/dev/null; then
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
if [[ -d "$dest" ]] && diff -qr "$dest" "$new" >/dev/null; then
  printf '安装内容相同，保留现有 App 和签名。\n'
else
  if [[ -e "$dest" ]]; then
    # A live process would keep the previous signature until its next launch.
    if /bin/ps -ww -U "$UID" -o comm= | /usr/bin/grep -Fx "$dest/Contents/MacOS/Groundrise" >/dev/null; then
      printf '请在 Groundrise 按 ⌘Q 退出，再重新安装。当前安装未更改。\n' >&2
      exit 1
    fi
    mv "$dest" "$stage/previous.bundle"
  fi
  if ! mv "$new" "$dest"; then
    if [[ -d "$stage/previous.bundle" ]]; then mv "$stage/previous.bundle" "$dest"; fi
    exit 1
  fi
fi
cli="$HOME/.local/bin/groundrise"
if [[ ! -x "$cli" || -L "$cli" ]] || ! cmp -s Scripts/groundrise "$cli"; then
  install -m 755 Scripts/groundrise "$stage/next-cli"
  if [[ -e "$cli" || -L "$cli" ]]; then mv "$cli" "$stage/previous-cli"; fi
  if ! mv "$stage/next-cli" "$cli"; then
    if [[ -e "$stage/previous-cli" || -L "$stage/previous-cli" ]]; then mv "$stage/previous-cli" "$cli"; fi
    exit 1
  fi
fi
codesign --verify --strict --deep "$dest"
printf 'Groundrise → %s\n' "$dest"
if [[ -e "$stage/previous.bundle" ]]; then
  printf '上一版已留在 %s\n' "$stage"
  printf '升级后请在设置的「权限」页核对授权。系统开关已打开仍未生效时，退出 App 并运行 ~/.local/bin/groundrise repair-permissions。\n'
fi
