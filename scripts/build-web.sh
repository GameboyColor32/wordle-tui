#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --profile web --target wasm32-unknown-unknown -p wordle-web
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-dir web/pkg "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/web/wordle_web.wasm"
for file in web/pkg/wordle_web_bg.wasm web/pkg/wordle_web.js; do
    gzip -9nc "$file" > "$file.gz"
done
