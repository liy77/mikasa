#!/bin/sh
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
astra=${ASTRA:-astra}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
if [ -n "${RUNTIMECC:-}" ]; then
    cp -- "$RUNTIMECC" "$tmp/runtimecc"
    chmod u+x "$tmp/runtimecc"
else
    "$astra" build --native "$dir/runtimecc.mika" --max-bytes 999999 -o "$tmp/runtimecc"
fi
cat >"$tmp/source.mika" <<'SRC'
func int exchange(status: int) {
    mut n = native_read(0,3)
    native_byte_set(1048575,65)
    native_write(1048575,1)
    native_write(0,n)
    eprintln("first { last")
    return native_byte_get(1048575) + status - 65
}
#[needs(io,fs,process)]
func main() { native_exit(exchange(42)) }
SRC
cp "$tmp/source.mika" "$tmp/guest.mika"
env -i PATH= "$tmp/runtimecc" < "$tmp/guest.mika" > "$tmp/guest"
chmod u+x "$tmp/guest"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference"
printf 'B\000C' > "$tmp/input"
for binary in guest reference; do
    rc=0; env -i PATH= "$tmp/$binary" <"$tmp/input" >"$tmp/$binary.out" 2>"$tmp/$binary.err" || rc=$?
    [ "$rc" = 42 ]
done
cmp "$tmp/guest.out" "$tmp/reference.out"
cmp "$tmp/guest.err" "$tmp/reference.err"
printf 'AB\000C' > "$tmp/expected"
cmp "$tmp/guest.out" "$tmp/expected"
printf '%s\n' 'first { last' > "$tmp/expected"
cmp "$tmp/guest.err" "$tmp/expected"
readelf -lW "$tmp/guest" > "$tmp/segments"
grep -Eq '^ +LOAD .* 0x000000 0x100000 RW ' "$tmp/segments"
if grep -Eq '^ +LOAD .* R?W *E |^ +INTERP ' "$tmp/segments"; then exit 1; fi

for statement in 'native_write(-1,0)' 'native_write(1048575,2)' 'native_write(0,-1)' 'native_byte_set(0,256)' 'native_byte_set(1048576,0)' 'mut x = native_byte_get(-1)' 'mut x = native_read(1048576,1)'; do
    printf 'func int probe(code:int) { %s return code } func main() { native_exit(probe(42)) }\n' "$statement" > "$tmp/guest.mika"
    env -i PATH= "$tmp/runtimecc" < "$tmp/guest.mika" > "$tmp/guest"
    chmod u+x "$tmp/guest"
    rc=0; env -i PATH= "$tmp/guest" >"$tmp/out" 2>"$tmp/err" || rc=$?
    [ "$rc" = 2 ] && [ ! -s "$tmp/out" ] && [ -s "$tmp/err" ] || exit 1
done
printf '%s\n' 'func int probe(code:int) { native_write(1048576,0) return code } func main() { native_exit(probe(42)) }' |
    env -i PATH= "$tmp/runtimecc" > "$tmp/guest"
chmod u+x "$tmp/guest"
rc=0; env -i PATH= "$tmp/guest" >"$tmp/out" 2>"$tmp/err" || rc=$?
[ "$rc" = 42 ] && [ ! -s "$tmp/out" ] && [ ! -s "$tmp/err" ]
printf '%s\n' 'runtimecc: binary stdin/stdout and stderr match Astra; checked RW bank, seven fault cases, zero length at boundary'
