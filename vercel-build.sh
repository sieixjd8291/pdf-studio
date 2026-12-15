#!/bin/sh
set -eu

if [ "${PDF_STUDIO_PREBUILT_DIST:-}" = "1" ] && [ -f "$PWD/dist/index.html" ]; then
    echo "[vercel-build] Reusing prebuilt dist/ from CI."
    exit 0
fi

cache_dir="$PWD/node_modules/.cache/rust-build"
export CARGO_HOME="$cache_dir/cargo"
export RUSTUP_HOME="$cache_dir/rustup"
# Keep old ThinLTO artifacts out of the new WebAssembly release build.
export CARGO_TARGET_DIR="$cache_dir/target-v2"
export CARGO_INCREMENTAL=0 CARGO_NET_RETRY=3
export PATH="$CARGO_HOME/bin:$HOME/.cargo/bin:$PATH"

# Match the pinned channel in rust-toolchain.toml so rustup never downloads a second toolchain.
toolchain="stable"
if [ -f "$PWD/rust-toolchain.toml" ]; then
    pinned=$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$PWD/rust-toolchain.toml" | head -n 1)
    if [ -n "$pinned" ]; then
        toolchain="$pinned"
    fi
fi

if ! command -v cargo >/dev/null 2>&1; then
    mkdir -p "$CARGO_HOME" "$RUSTUP_HOME"
    installer="$CARGO_HOME/rustup-init.sh"
    trap 'rm -f "$installer"' EXIT
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$installer"
    sh "$installer" -y --default-toolchain "$toolchain" --target wasm32-unknown-unknown --profile minimal
    rm -f "$installer"
    trap - EXIT
elif command -v rustup >/dev/null 2>&1 && ! rustup show active-toolchain >/dev/null 2>&1; then
    mkdir -p "$RUSTUP_HOME"
    rustup toolchain install "$toolchain" --target wasm32-unknown-unknown --profile minimal --no-self-update
    rustup default "$toolchain"
fi

if [ -f "$PWD/Cargo.lock" ]; then
    exec cargo run --locked -p pdf-studio-xtask -- build-web
else
    exec cargo run -p pdf-studio-xtask -- build-web
fi
