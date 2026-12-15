#!/bin/bash
# Explicit, opt-in local checks. The online checks use only the practice album.
set -euo pipefail
base="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
case "${1:-}" in
  --desktop) cd "$base"; exec cargo run --locked --example check_mac ;;
  --ui)
    cd "$base"
    mkdir -p .build
    out="$(mktemp -d "$base/.build/preview.XXXXXXXX")"
    cargo run --locked --bin groundrise -- --preview-ui "$out"
    printf '预览已保存到 %s\n' "$out"
    ;;
  --realtime|--voice)
    runner="${GROUNDRISE_BIN:-$HOME/.local/bin/groundrise}"
    if [[ ! -x "$runner" ]]; then runner="$base/dist/Groundrise.app/Contents/MacOS/Groundrise"; fi
    if [[ ! -x "$runner" ]]; then runner="$base/target/release/groundrise"; fi
    if [[ ! -x "$runner" ]]; then printf '%s\n' '请先编译或安装 Groundrise。' >&2; exit 1; fi
    if [[ "$1" == --voice ]]; then
      exec "$runner" --check-voice "${2:?请指定合成 WAV 文件路径}"
    fi
    exec "$runner" --check-practice
    ;;
  *) printf '%s\n' 'Scripts/validate-local.sh --ui | --desktop | --realtime | --voice file.wav' >&2; exit 2 ;;
esac
