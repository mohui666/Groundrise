#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
Scripts/build.sh
dist/Groundrise.app/Contents/MacOS/Groundrise --self-test "$@"
