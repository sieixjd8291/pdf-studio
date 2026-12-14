#!/bin/sh
set -eu

export PATH="$HOME/.cargo/bin:$PATH"

REBUILD=0
BUILD_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --rebuild) REBUILD=1 ;;
    --build-only) BUILD_ONLY=1 ;;
  esac
done

if ! command -v rustup >/dev/null 2>&1; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none
fi

rustup show active-toolchain >/dev/null 2>&1 || rustup show
rustup target add wasm32-unknown-unknown

if [ "$REBUILD" -eq 1 ] || [ ! -f dist/index.html ]; then
  cargo run --locked -p pdf-studio-xtask -- build-web
fi

if [ "$REBUILD" -eq 1 ] || [ ! -f target/debug/pdf-studio-server ]; then
  cargo build --locked -p pdf-studio-server
fi

if [ "$BUILD_ONLY" -eq 1 ]; then
  exit 0
fi

exec ./target/debug/pdf-studio-server
