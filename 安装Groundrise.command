#!/bin/zsh
set -eu
cd "${0:A:h}"
if [[ ! -d Groundrise.app && ! -d dist/Groundrise.app ]]; then
  Scripts/build.sh
fi
Scripts/install.sh
exec "$HOME/.local/bin/groundrise" settings
