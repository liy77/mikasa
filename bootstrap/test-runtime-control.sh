#!/bin/sh
# Exercise stacked locals with a loop followed by branching in the same frame.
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
cat > "$tmp/guest.mika" <<'SRC'
func int checksum(n: int) {
    mut i = 0
    mut sum = 0
    while i < n {
        i = i + 1
        sum = sum + i
    }
    if sum >= 10 { return sum - 1 } else { return sum }
}
func main() { native_exit(checksum(native_argc())) }
SRC
env -i PATH= "$tmp/compiler" < "$tmp/guest.mika" > "$tmp/guest"
chmod u+x "$tmp/guest"
"$astra" build --native "$tmp/guest.mika" -o "$tmp/reference"
set --
for expected in 0 1 3 6 9 14 20; do
    got=0; env -i PATH= "$tmp/guest" "$@" || got=$?
    ref=0; "$tmp/reference" "$@" || ref=$?
    [ "$got" -eq "$ref" ] && [ "$got" -eq "$expected" ] || exit 1
    set -- "$@" arg
done
readelf -lW "$tmp/guest" > "$tmp/segments"
grep -Eq '^ +GNU_STACK .* RW +0x' "$tmp/segments"
if grep -Eq '^ +(INTERP|DYNAMIC) |^ +LOAD .* R?W *E ' "$tmp/segments"; then exit 1; fi
printf 'runtimecc: loop and branch compose across seven inputs, checked static ELF (%s bytes)\n' "$(wc -c < "$tmp/guest")"
