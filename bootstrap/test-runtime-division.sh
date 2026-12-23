#!/bin/sh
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
check() {
    printf 'func int value(n: int) { return %s }\nfunc main() { native_exit(value(native_argc())) }\n' "$1" > "$tmp/guest.mika"
    env -i PATH= "$tmp/compiler" < "$tmp/guest.mika" > "$tmp/guest"
    chmod u+x "$tmp/guest"
    rm -f "$tmp/reference"
    "$astra" build --native "$tmp/guest.mika" -o "$tmp/reference"
    shift
    count=0
    for expected do
        got=0; ref=0
        case $count in
            0) "$tmp/guest" || got=$?; "$tmp/reference" 2>/dev/null || ref=$? ;;
            1) "$tmp/guest" x || got=$?; "$tmp/reference" x 2>/dev/null || ref=$? ;;
            2) "$tmp/guest" x y || got=$?; "$tmp/reference" x y 2>/dev/null || ref=$? ;;
        esac
        if [ "$got" -ne "$expected" ] || { [ "$expected" -eq 2 ] && [ "$ref" -le 0 ]; } || { [ "$expected" -ne 2 ] && [ "$ref" -ne "$expected" ]; }; then
            printf 'argc=%s runtimecc=%s astra=%s expected=%s\n' "$count" "$got" "$ref" "$expected" >&2
            exit 1
        fi
        count=$((count+1))
    done
}
check '20 + (n - 7) / 3' 18 18 19
check '20 + (n - 7) % 3' 19 20 18
check '20 + (n - 7) / -3' 22 22 21
check '20 + (n - 7) % -3' 19 20 18
check '10 + 3 * 20 / 7 % 3 + n' 12 13 14
check '24 / n' 2 24 12
check '20 + 27 % n' 2 20 21
check '((-2147483647 - 1) * 65536 * 65536) / (n - 1) % 5 + 20' 2 2 17
check '((-2147483647 - 1) * 65536 * 65536) % (n - 1) + 20' 2 2 20
printf '%s\n' 'runtimecc: 27 signed division/remainder cases, including six checked traps'
