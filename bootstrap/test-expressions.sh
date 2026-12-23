#!/bin/sh
# Deterministic arithmetic corpus, compared through the public native compiler.
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
astra=${ASTRA:-astra}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$astra" build --native "$dir/exitcc.mika" --max-bytes 999999 -o "$tmp/stage1"
i=0
while [ "$i" -lt 48 ]; do
    a=$(( (i * 13 + 2) % 91 ))
    b=$(( (i * 17 + 5) % 69 ))
    c=$(( (i * 11 + 1) % 29 ))
    d=$(( (i * 19 + 3) % 71 ))
    value=$(( (a - b) * c - d ))
    expected=$(( i * 29 % 256 ))
    # Exercise sign, associativity and precedence while yielding a known byte.
    offset=$(( expected - value ))
    case $(( i % 3 )) in
        0) expr="(($a - $b) * $c - $d) + ($offset)" ;;
        1) expr="$offset + ($a - $b) * $c - $d" ;;
        2)
            k=$(( (a - b) * c + d + expected ))
            expr="-$d - ($a - $b) * $c + ($k)"
            ;;
    esac
    printf 'func main() { // case %s\n  native_exit(%s)\n}\n' "$i" "$expr" > "$tmp/guest.mika"
    "$tmp/stage1" < "$tmp/guest.mika" > "$tmp/guest"
    chmod u+x "$tmp/guest"
    rm -f "$tmp/reference"
    "$astra" build --native "$tmp/guest.mika" -o "$tmp/reference" >/dev/null
    got=0; "$tmp/guest" || got=$?
    ref=0; "$tmp/reference" || ref=$?
    if [ "$got" -ne "$expected" ] || [ "$ref" -ne "$expected" ]; then
        printf 'case %s (%s): bootstrap=%s astra=%s expected=%s\n' "$i" "$expr" "$got" "$ref" "$expected" >&2
        exit 1
    fi
    i=$((i + 1))
done
printf '%s\n' 'exitcc: 48 generated arithmetic programs match Astra and their expected statuses'
