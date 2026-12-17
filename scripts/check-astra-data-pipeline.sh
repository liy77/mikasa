#!/usr/bin/env bash
# Exercise real files through Astra host jq and a freestanding Mikasa grep.
# Usage (Linux x86-64): bash scripts/check-astra-data-pipeline.sh target/release/astra [ROWS]
set -euo pipefail
export LC_ALL=C
[[ $(uname -sm) == 'Linux x86_64' ]] || { echo 'Linux x86-64 required' >&2; exit 2; }
astra=$(realpath -- "${1:?pass a compiled Astra binary}")
rows=${2:-240000}
[[ $rows =~ ^[1-9][0-9]{0,5}$ ]] || { echo 'ROWS must be 1..999999' >&2; exit 2; }
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
d=$(mktemp -d)
trap 'rm -f -- "$d"/{filter,filter.mika,inputs.lock,events.jsonl,messages.txt,selected.txt,stdin.txt,expected.txt}; rmdir -- "$d"' EXIT
cp -- "$root/examples/native/grep.mika" "$d/filter.mika"

# Time compilation separately. A fresh scratch tree keeps this fixture
# independent of the current repository's project configuration.
PATH="" "$astra" lock "$d/filter.mika" --target linux-x86_64 -o "$d/inputs.lock" >/dev/null
start=${EPOCHREALTIME/./}
PATH="" "$astra" native "$d/filter.mika" --target linux-x86_64 \
    --locked --lockfile "$d/inputs.lock" -o "$d/filter" >/dev/null
stop=${EPOCHREALTIME/./}
compile_us=$((stop - start))
if command -v readelf >/dev/null; then
    if readelf -l "$d/filter" | grep -q INTERP; then
        echo 'native filter unexpectedly has a dynamic interpreter' >&2
        exit 1
    fi
fi

# Deterministic log records; awk belongs to this test fixture, not either
# utility being tested. Every fourth record is an expected literal match.
: > "$d/expected.txt"
awk -v n="$rows" -v expected="$d/expected.txt" '
    BEGIN {
        for (i = 1; i <= n; i++) {
            level = (i % 4 == 0) ? "WARN" : "INFO"
            message = sprintf("%s event-%08d source=unit-07 subsystem=ingest operation=decode", level, i)
            printf "{\"message\":\"%s\",\"level\":\"%s\",\"index\":%d,\"tags\":[\"demo\",\"stream\"]}\n", message, level, i
            if (level == "WARN") print message > expected
        }
        close(expected)
    }
' > "$d/events.jsonl"

start=${EPOCHREALTIME/./}
PATH="" "$astra" jq -r '.message' "$d/events.jsonl" > "$d/messages.txt"
mid=${EPOCHREALTIME/./}
status=0
PATH="" "$d/filter" WARN "$d/messages.txt" > "$d/selected.txt" || status=$?
stop=${EPOCHREALTIME/./}
expected_status=0
if (( rows < 4 )); then expected_status=1; fi
[[ $status == "$expected_status" ]] || { echo "unexpected native filter status: $status" >&2; exit 1; }
cmp "$d/expected.txt" "$d/selected.txt"
status=0
PATH="" "$d/filter" WARN < "$d/messages.txt" > "$d/stdin.txt" || status=$?
[[ $status == "$expected_status" ]] || { echo "unexpected stdin filter status: $status" >&2; exit 1; }
cmp "$d/expected.txt" "$d/stdin.txt"
PATH="" "$astra" jq -r 'select(.level == "WARN") | .message' "$d/events.jsonl" |
    cmp "$d/expected.txt" -

actual_file=$(PATH="" "$astra" fd selected "$d")
[[ $actual_file == "$d/selected.txt" ]]
json_size=$(wc -c < "$d/events.jsonl")
read -r reported _ < <(PATH="" "$astra" du "$d/events.jsonl")
[[ $reported == "$json_size" ]]
printf 'rows=%d json_bytes=%d matched=%d native_compile_us=%d jq_us=%d grep_file_us=%d\n' \
    "$rows" "$json_size" "$((rows / 4))" "$compile_us" "$((mid - start))" "$((stop - mid))"
