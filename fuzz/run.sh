#!/usr/bin/env bash
# Run every fuzz target for N seconds (default 30): ./dev fuzz 300
# Crashes land in fuzz/artifacts/<target>/; reproduce with
#   cargo +nightly fuzz run --fuzz-dir fuzz <target> fuzz/artifacts/<target>/<file>
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
secs="${1:-30}"
shift || true
targets=("${@:-control_decode segment manifest_update signalcli_parse video_play clean_media files_again}")
export PATH="$root/.tools/bin:$PATH"
command -v cargo-fuzz >/dev/null || { echo "cargo-fuzz missing: cargo install cargo-fuzz --locked --root $root/.tools"; exit 1; }
cd "$root"
cargo +nightly run -q --manifest-path fuzz/Cargo.toml --bin make_seeds
failed=()
for t in ${targets[*]}; do
  echo "── $t (${secs}s)"
  if ! cargo +nightly fuzz run --fuzz-dir fuzz "$t" -- -max_total_time="$secs" -rss_limit_mb=4096 -print_final_stats=1 2>&1 \
      | grep -E "^(#[0-9]+ +DONE|stat::number_of_executed_units|stat::peak_rss|==[0-9]+==|SUMMARY|.*panicked at|Test unit written)" ; then :; fi
  [ "${PIPESTATUS[0]}" -eq 0 ] || failed+=("$t")
done
[ ${#failed[@]} -eq 0 ] && echo "✓ no crashes" || { echo "✗ crashes in: ${failed[*]} (see fuzz/artifacts/)"; exit 1; }
