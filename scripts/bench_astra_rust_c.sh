#!/usr/bin/env bash
# Linux x86-64, a Rust toolchain, and a C23 compiler with <stdckdint.h>.
# Example: taskset -c 2 bash scripts/bench_astra_rust_c.sh target/release/astra
set -euo pipefail
ulimit -c 0
export LC_ALL=C
usage() {
    echo 'Usage on Linux x86-64: bench_astra_rust_c.sh [--smoke] [--case NAME] ASTRA [RUSTC] [CC]' >&2
    echo '                       bench_astra_rust_c.sh --c-control [CC]' >&2
    echo '                       bench_astra_rust_c.sh --compare-bounded ASTRA [RUSTC] [CC]' >&2
    exit 2
}
[[ $(uname -sm) == "Linux x86_64" ]] || usage

# Keep rustup-style symlink names intact; the basename matters for dispatch.
tool_path() {
    local bin
    bin=$(command -v -- "$1") || { echo "missing tool: $1" >&2; return 2; }
    if [[ $bin != /* ]]; then bin="$PWD/$bin"; fi
    [[ -f $bin && -x $bin ]] || { echo "not executable: $bin" >&2; return 2; }
    printf '%s\n' "$bin"
}
mode=measure
if [[ ${1:-} == --c-control ]]; then
    (( $# <= 2 )) || usage
    mode=control
    rustc=$(tool_path rustc)
    cc=$(tool_path "${2:-cc}")
    args=("$cc")
else
    if [[ ${1:-} == --smoke ]]; then mode=smoke; shift; fi
    if [[ ${1:-} == --compare-bounded ]]; then
        [[ $mode == measure ]] || usage
        mode=compare-bounded
        shift
    fi
    selected=all
    if [[ ${1:-} == --case ]]; then
        [[ $mode != compare-bounded ]] || usage
        (( $# >= 3 )) || usage
        selected=$2
        shift 2
    fi
    (( $# >= 1 && $# <= 3 )) || usage
    astra=$(tool_path "$1")
    rustc=$(tool_path "${2:-rustc}")
    cc=$(tool_path "${3:-cc}")
    args=("$astra" "$rustc" "$cc" "$selected")
fi
fixtures=$(dirname -- "$(realpath -- "$0")")/benchmarks/native
scratch=$(realpath -- "$(mktemp -d)")
trap 'rm -f -- "$scratch"/{runner,*.rs,*.mika,*.c,*.h,*.out}; rmdir -- "$scratch"' EXIT
cp -- "$fixtures"/*.{mika,c,rs,h} "$scratch/"
printf 'platform=%s affinity=%s\n' "$(uname -smr)" "$(grep Cpus_allowed_list /proc/self/status | cut -f2)"
if [[ $mode != control ]]; then
    printf 'astra_sha256=%s\n' "$(sha256sum -- "$astra" | cut -d' ' -f1)"
fi
"$rustc" -Vv
"$cc" --version | sed -n '1p'
# Runner setup, probe compilation, script startup and fixture generation aren't timed.
"$rustc" --edition=2021 -O "$scratch/runner.rs" -o "$scratch/runner"
cd "$scratch"
./runner "$mode" "${args[@]}"
