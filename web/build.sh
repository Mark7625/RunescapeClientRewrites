#!/usr/bin/env bash
# Builds the web client into this directory, next to the page that loads it.
#
#   web/build.sh           release build (what you want)
#   web/build.sh --dev     debug build, which is far larger and slower but keeps panic messages
#
# Needs the wasm target and the wasm-bindgen CLI at the same version as the wasm-bindgen crate:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <the version in client/Cargo.lock>
set -euo pipefail

cd "$(dirname "$0")/.."
profile="release"
flag="--release"
if [[ "${1:-}" == "--dev" ]]; then
  profile="debug"
  flag=""
fi

echo "[web] building the client for wasm32 ($profile)"
cargo build --manifest-path client/Cargo.toml --target wasm32-unknown-unknown $flag

# The page wears the same icon as the desktop window rather than a second copy of it.
cp client/assets/icon.png web/favicon.png
cp client/assets/icon.ico web/favicon.ico

echo "[web] generating the javascript bindings"
wasm-bindgen --target web --no-typescript --out-dir web --out-name client \
  "client/target/wasm32-unknown-unknown/$profile/client.wasm"

echo "[web] done. Serve it with:"
echo "      cargo run --manifest-path bridge/Cargo.toml --release"
