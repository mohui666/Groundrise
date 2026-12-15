#!/bin/zsh
set -eu
cd "${0:A:h}"
if [[ -x "$HOME/.local/bin/groundrise" ]]; then
  exec "$HOME/.local/bin/groundrise" practice
fi
for app in Groundrise.app dist/Groundrise.app; do
  if [[ -d "$app" ]]; then exec "$app/Contents/MacOS/Groundrise" practice; fi
done
printf '%s\n' '请先运行 Scripts/build.sh 和 Scripts/install.sh。'
