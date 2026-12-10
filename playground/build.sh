#!/bin/sh
# Builds the playground into playground/dist: the page, kza.wasm and the examples.
# Needs Rust with the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown)
# and Node.js. Try it: python3 -m http.server --directory playground/dist
set -eu
cd "$(dirname "$0")"

cargo build --release --locked --target wasm32-unknown-unknown

rm -rf dist
mkdir -p dist
cp web/index.html web/style.css web/playground.js web/worker.js web/kza.js web/events.js web/dialog.js web/media.js web/sw.js dist/
cp target/wasm32-unknown-unknown/release/kza_playground.wasm dist/kza.wasm
cp ../editors/vscode/images/icon.png dist/icon.png
node tools/examples.mjs > dist/examples.js
echo "playground/dist: $(du -sh dist | cut -f1)"
