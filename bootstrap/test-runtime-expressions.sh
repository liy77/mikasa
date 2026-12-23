#!/bin/sh
# Differentially execute the same native guest with several argument counts.
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
astra=${ASTRA:-astra}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

if [ -n "${RUNTIMECC:-}" ]; then
    cp -- "$RUNTIMECC" "$tmp/compiler"
    chmod u+x "$tmp/compiler"
else
    "$astra" build --native "$dir/runtimecc.mika" --max-bytes 999999 -o "$tmp/compiler"
fi
i=0
while [ "$i" -lt 24 ]; do
    a=$(( (i * 13 + 2) % 13 ))
    b=$(( (i * 17 + 5) % 7 ))
    k=$(( 100 + (i * 19 + 1) % 20 ))
    if [ "$((i % 2))" -eq 0 ]; then
        main_expr='score(native_argc())'
    else
        main_expr='score(native_argc()) - score(0) + 75'
    fi
    cat > "$tmp/guest.mika" <<SRC
func int score(n: int) { return $k + $a * (n - 2) - (n + $b) * (n - $b) }
func main() { native_exit($main_expr) }
SRC
    env -i PATH= "$tmp/compiler" < "$tmp/guest.mika" > "$tmp/guest"
    chmod u+x "$tmp/guest"
    rm -f "$tmp/reference"
    "$astra" build --native "$tmp/guest.mika" -o "$tmp/reference" >/dev/null
    set --
    for n in 0 1 2 3 4 5 6; do
        expected=$(( k + a * (n - 2) - n * n + b * b ))
        if [ "$((i % 2))" -ne 0 ]; then
            expected=$(( expected - (k - a * 2 + b * b) + 75 ))
        fi
        got=0; env -i PATH= "$tmp/guest" "$@" || got=$?
        ref=0; "$tmp/reference" "$@" || ref=$?
        if [ "$got" -ne "$expected" ] || [ "$ref" -ne "$expected" ]; then
            printf 'runtime corpus %s argc=%s: runtimecc=%s astra=%s expected=%s\n' "$i" "$n" "$got" "$ref" "$expected" >&2
            exit 1
        fi
        set -- "$@" next
    done
    i=$((i + 1))
done
printf '%s\n' 'runtimecc: 24 arithmetic guests × 7 argument counts match Astra (168 executions)'
