#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OUT_DIR="${ROOT}/crates/rubikviz-wasm/demo/pkg"

cargo build --release -p rubikviz-wasm --target wasm32-unknown-unknown
wasm-bindgen \
  --target web \
  --out-dir "${OUT_DIR}" \
  "${ROOT}/target/wasm32-unknown-unknown/release/rubikviz_wasm.wasm"

echo "Built WASM package into ${OUT_DIR}"
echo "Serve demo with: python3 -m http.server -d ${ROOT}/crates/rubikviz-wasm/demo 8080"
