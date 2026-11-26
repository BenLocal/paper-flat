#!/usr/bin/env bash
# Build the image-processing crate to wasm and generate the mini program bindings into
# miniprogram/pkg. Needs the wasm32v1-none target and the wx-wasm-bindgen command:
#
#   rustup target add wasm32v1-none
#   cargo install --git https://github.com/BenLocal/wx-wasm-bindgen
#
# Set WX_WASM_BINDGEN to use another wx-wasm-bindgen binary.
set -euo pipefail
cd "$(dirname "$0")"

bindgen="${WX_WASM_BINDGEN:-wx-wasm-bindgen}"
if ! command -v "$bindgen" >/dev/null; then
    echo "error: $bindgen not found, install it with:" >&2
    echo "  cargo install --git https://github.com/BenLocal/wx-wasm-bindgen" >&2
    exit 1
fi

# wasm32v1-none only uses WebAssembly MVP features, which WXWebAssembly on iOS requires.
cargo build --release --target wasm32v1-none --manifest-path crate/Cargo.toml
"$bindgen" --target web --out-dir miniprogram/pkg crate/target/wasm32v1-none/release/paper_flat.wasm
