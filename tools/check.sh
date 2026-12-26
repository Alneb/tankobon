#!/bin/sh
# Every gate. Parts that do not depend on each other run side by side; the Rust ones wait for the web build, which the
# binary embeds. Clippy has a target folder of its own, or it and the tests would wait on one lock. Each part's
# output is printed whole when it ends; a failed part fails the script after the others have finished.
set -eu
cd "$(dirname "$0")/.."
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
failed=0

# part NAME COMMAND...: runs it in the background, timed.
part() {
  name=$1; shift
  ( s=$(date +%s); if "$@" > "$logs/$name" 2>&1; then r=ok; else r=FAILED; fi; echo "$r $(($(date +%s) - s))s" > "$logs/$name.end" ) &
}
# finish NAME...: waits for all parts started and reports these.
finish() {
  wait
  for name in "$@"; do
    end=$(cat "$logs/$name.end" 2>/dev/null || echo "FAILED (no result)")
    echo "== $name: $end"
    cat "$logs/$name"
    case $end in ok*) ;; *) failed=1 ;; esac
  done
}

part web-check npm --prefix web run check
part web-build npm --prefix web run build
part web-test sh -c "node --test web/tests/*.test.js"
part fmt cargo fmt --all --check
finish web-check web-build web-test fmt
[ "$failed" = 0 ] || { echo "GATES FAILED"; exit 1; }
part clippy cargo clippy --workspace --all-targets --jobs 8 --target-dir target/clippy -- -D warnings
part test cargo test --workspace --jobs 8
finish clippy test
[ "$failed" = 0 ] || { echo "GATES FAILED"; exit 1; }
echo "all gates green"
