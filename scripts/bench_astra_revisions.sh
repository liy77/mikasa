#!/usr/bin/env bash
# Compare two prebuilt Astra binaries on the same machine.
# Usage: taskset -c 2 bash scripts/bench_astra_revisions.sh [--jit] BEFORE AFTER
set -euo pipefail
export LC_ALL=C
mode=aot
if [[ ${1:-} == --jit ]]; then mode=jit; shift; fi
[[ $(uname -sm) == "Linux x86_64" && $# == 2 ]] || {
    echo "usage on Linux x86-64: $0 [--jit] BEFORE AFTER" >&2
    exit 2
}
before=$(realpath -- "$1")
after=$(realpath -- "$2")
[[ -x $before && -x $after ]] || {
    echo "both Astra binaries must already be built and executable" >&2
    exit 2
}
fixtures=$(dirname -- "$(realpath -- "$0")")/benchmarks/native
dir=$(mktemp -d)
trap 'rm -f -- "$dir"/{runner,*.out}; rmdir -- "$dir"' EXIT
printf 'platform=%s affinity=%s\n' "$(uname -smr)" "$(grep Cpus_allowed_list /proc/self/status | cut -f2)"
printf 'before_sha256=%s\n' "$(sha256sum -- "$before" | cut -d' ' -f1)"
printf 'after_sha256=%s\n' "$(sha256sum -- "$after" | cut -d' ' -f1)"
rustc --edition=2021 -O "$fixtures/revisions.rs" -o "$dir/runner"
cd "$dir"
./runner "$mode" "$before" "$after" "$fixtures"
