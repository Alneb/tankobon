#!/bin/sh
# Every gate, in CI's order: the web first (the binary embeds its build), then Rust.
set -eu
cd "$(dirname "$0")/.."
(cd web && npm run check && npm run build)
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
echo "all gates green"
