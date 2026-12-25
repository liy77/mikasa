#!/usr/bin/env bash
# Usage: taskset -c 8 bash examples/native/bench-base64.sh /path/to/mika-base64
# The installed base64 is the validation oracle and comparison baseline.
# Check its printed version: it may be GNU coreutils or another implementation.
set -euo pipefail
export LC_ALL=C
native=$(realpath "${1:?pass the compiled mika-base64 ELF}")
reference=$(command -v base64)
dir=$(mktemp -d)
trap 'rm -f "$dir/input" "$dir/encoded" "$dir/out"; rmdir "$dir"' EXIT
dd if=/dev/urandom of="$dir/input" bs=1M count=16 status=none
"$reference" -w0 "$dir/input" >"$dir/encoded"
env -i "$native" "$dir/input" >"$dir/out"
cmp "$dir/out" "$dir/encoded"
env -i "$native" -d "$dir/encoded" >"$dir/out"
cmp "$dir/out" "$dir/input"
printf 'verified %s raw bytes against %s, machine=%s\n' "$(wc -c <"$dir/input")" "$("$reference" --version | head -n1)" "$(uname -m)"
for phase in encode decode; do
    a=() b=()
    for ((i=0; i<8; i++)); do
        order=(astra reference)
        if (( i%2 )); then order=(reference astra); fi
        for impl in "${order[@]}"; do
            start=${EPOCHREALTIME/./}
            if [[ $impl == astra && $phase == encode ]]; then
                env -i "$native" "$dir/input" >/dev/null
            elif [[ $impl == astra ]]; then
                env -i "$native" -d "$dir/encoded" >/dev/null
            elif [[ $phase == encode ]]; then
                "$reference" -w0 "$dir/input" >/dev/null
            else
                "$reference" -d "$dir/encoded" >/dev/null
            fi
            elapsed=$((${EPOCHREALTIME/./}-start))
            if (( i >= 1 )); then
                if [[ $impl == astra ]]; then a+=("$elapsed"); else b+=("$elapsed"); fi
            fi
        done
    done
    for impl in astra reference; do
        if [[ $impl == astra ]]; then samples=("${a[@]}"); else samples=("${b[@]}"); fi
        mapfile -t sorted < <(printf '%s\n' "${samples[@]}" | sort -n)
        printf '%s %s n=%d median_us=%d min_us=%d max_us=%d\n' \
            "$phase" "$impl" "${#sorted[@]}" "${sorted[3]}" "${sorted[0]}" "${sorted[6]}"
    done
done
