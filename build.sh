#!/usr/bin/env bash
# Build the image-processing crate to wasm and generate the mini program bindings into
# miniprogram/pkg. Needs the wasm32-unknown-unknown target, binaryen (wasm-opt) and the
# wx-wasm-bindgen command:
#
#   rustup target add wasm32-unknown-unknown
#   brew install binaryen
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

# WXWebAssembly on iOS only accepts WebAssembly MVP modules. Build our code (and wasm-bindgen,
# so its bindings don't use externref) with MVP features only; wx-wasm-bindgen then lowers
# what the prebuilt std still uses with wasm-opt.
RUSTFLAGS="-C target-cpu=mvp -C target-feature=+mutable-globals" \
    cargo build --release --target wasm32-unknown-unknown --manifest-path crate/Cargo.toml
"$bindgen" --target web --out-dir miniprogram/pkg crate/target/wasm32-unknown-unknown/release/paper_flat.wasm
