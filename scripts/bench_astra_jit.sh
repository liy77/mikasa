#!/usr/bin/env bash
# Usage: bash scripts/bench_astra_jit.sh /path/to/jit-enabled/astra
# Time Linux x86-64 native AOT and JIT with identical output. Build the
# release Astra binary first; use taskset on Linux when applicable.
set -euo pipefail
export LC_ALL=C
astra=$(realpath "${1:?pass a release Astra binary built with --features jit}")
if [[ $(uname -sm) != "Linux x86_64" ]]; then
    echo "This comparison needs the Linux x86-64 native backend." >&2
    exit 2
fi
printf 'platform=%s affinity=%s\n' "$(uname -smr)" "$(grep Cpus_allowed_list /proc/self/status | cut -f2)"
printf 'astra_sha256=%s\n' "$(sha256sum -- "$astra" | cut -d' ' -f1)"
dir=$(mktemp -d)
trap 'rm -f -- "$dir"/main.mika "$dir"/main.native "$dir"/timing.txt; rmdir "$dir"' EXIT

cat > "$dir/main.mika" <<'MIKA'
func main() {
    mut x = 17
    for i in 0..12000000 { x = (x * 1664525 + 1013904223) % 2147483647 }
    println(x)
}
MIKA
"$astra" native "$dir/main.mika" --target linux-x86_64 -o "$dir/main.native" >/dev/null
expected=$("$dir/main.native")
[[ $expected == 1766709249 ]] || { echo "unexpected AOT checksum: $expected" >&2; exit 1; }
timing_pattern='^astra jit: compile_us=([0-9]+) run_us=([0-9]+) repeats=([0-9]+)$'

report() {
    local label=$1
    shift
    local -a ordered
    mapfile -t ordered < <(printf '%s\n' "$@" | sort -n)
    printf '%s n=%d median_us=%d p90_us=%d\n' \
        "$label" "${#ordered[@]}" "${ordered[5]}" "${ordered[9]}"
}

# The total process measurement includes startup, compilation, all runs
# and piping one checksum per run. Internal timings are shown separately.
for repetitions in 1 8; do
    jit_wall=()
    aot_wall=()
    jit_compile=()
    jit_guest=()
    expected_output=$expected
    for ((i=1; i<repetitions; i++)); do
        expected_output+=$'\n'$expected
    done
    for ((sample=0; sample<13; sample++)); do
        order=(jit aot)
        if ((sample % 2)); then order=(aot jit); fi
        for mode in "${order[@]}"; do
            start=${EPOCHREALTIME/./}
            if [[ $mode == jit ]]; then
                actual=$("$astra" jit "$dir/main.mika" --repeat "$repetitions" --timings 2>"$dir/timing.txt") || {
                    cat "$dir/timing.txt" >&2
                    exit 1
                }
            else
                actual=$(for ((j=0; j<repetitions; j++)); do "$dir/main.native" || exit 1; done)
            fi
            finish=${EPOCHREALTIME/./}
            [[ $actual == "$expected_output" ]] || { echo "wrong output from $mode" >&2; exit 1; }
            if [[ $mode == jit ]]; then
                timing=$(<"$dir/timing.txt")
                if [[ ! $timing =~ $timing_pattern || ${BASH_REMATCH[3]} != "$repetitions" ]]; then
                    echo "unexpected JIT timing report: $timing" >&2
                    exit 1
                fi
            fi
            if ((sample >= 2)); then
                if [[ $mode == jit ]]; then
                    jit_wall+=("$((finish-start))")
                    jit_compile+=("${BASH_REMATCH[1]}")
                    jit_guest+=("${BASH_REMATCH[2]}")
                    printf 'jit sample=%d repetitions=%d %s\n' "$((sample-1))" "$repetitions" "$timing"
                else
                    aot_wall+=("$((finish-start))")
                fi
            fi
        done
    done
    printf 'repetitions=%d checksum=%s\n' "$repetitions" "$expected"
    report 'jit process_total' "${jit_wall[@]}"
    report 'jit prepare' "${jit_compile[@]}"
    report 'jit calls_total' "${jit_guest[@]}"
    report 'aot process_total' "${aot_wall[@]}"
done
