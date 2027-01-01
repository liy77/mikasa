#!/usr/bin/env bash
# Builds every example through LLVM, runs it, and keeps its output in OUT.
# Fails when a program does not build, or stops early without being listed below.
set -u
cd "$(dirname "$0")/.."
export out=${1:-target/llvm-examples}
target=${CARGO_TARGET_DIR:-target}

cargo build -q --release -p mikasa-managed || exit 1
cargo rustc -q --profile compact-sdk-cgu1 -p mikasa-managed --lib \
  --no-default-features --features services --crate-type staticlib || exit 1

case $(uname -s) in
  MINGW* | MSYS*) library=mikasa_managed.lib bin=mikasa-managed.exe ;;
  *) library=libmikasa_managed.a bin=mikasa-managed ;;
esac
export MIKASA_RT_LIB="$PWD/$target/compact-sdk-cgu1/$library"
[[ $target = /* ]] && MIKASA_RT_LIB="$target/compact-sdk-cgu1/$library"
export bin="$target/release/$bin"
# The examples that import Rust are this repository's own code.
export MIKASA_TRUST_RUST=1

# These stop early by design: they need arguments, a server, a window, a C
# library named by an absolute path, or they fail a contract on purpose.
expected='astra-utilities|contracts-score-bug|gallery/pick|native/(ai|ai_chat|grep|zlib_filter|http_streaming|ws_multi_server)\.|native/c_(abi|ffi|ffi_extended|link|link_repr)\.|native/uikit_'

rm -rf "$out"
mkdir -p "$out/run"

# macOS has no `timeout`.
limit() { perl -e 'alarm shift; exec @ARGV' "$@"; }
one() {
  local f=$1 n s
  n=$(echo "$f" | tr / _)
  if ! limit 600 "$bin" build-llvm "$f" "$out/$n.exe" >"$out/$n.log" 2>&1; then
    echo "BUILD $f :: $(grep -m1 -E 'undefined|error|available|requires|examples' "$out/$n.log" | cut -c1-200)"
    return
  fi
  # Examples write files next to where they run.
  (mkdir -p "$out/cwd" && cd "$out/cwd" && limit 20 "../$n.exe" </dev/null >"../run/$n" 2>&1)
  s=$?
  if [ $s = 0 ]; then echo "OK $f"; else echo "RUN $f :: exit $s $(tail -1 "$out/run/$n" | cut -c1-150)"; fi
  rm -f "$out/$n.exe" "$out/$n.lib"
}
export -f one limit

find examples -name '*.mika' | LC_ALL=C sort |
  xargs grep -lE '^[[:space:]]*(pub )?(async )?func .*main[[:space:]]*\(' |
  xargs -P 4 -I{} bash -c 'one {}' | tee "$out/results.txt"

echo "built and ran: $(grep -c '^OK' "$out/results.txt")"
echo "not built:     $(grep -c '^BUILD' "$out/results.txt")"
echo "failed to run: $(grep -c '^RUN' "$out/results.txt")"
! grep '^BUILD' "$out/results.txt" && ! grep '^RUN' "$out/results.txt" | grep -Ev "$expected"
