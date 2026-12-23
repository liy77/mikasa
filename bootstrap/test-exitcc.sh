#!/bin/sh
# Run from any directory: ASTRA=/absolute/path/to/astra sh bootstrap/test-exitcc.sh
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
astra=${ASTRA:-astra}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$astra" build --native "$dir/exitcc.mika" -o "$tmp/stage1"
[ "$(wc -c < "$tmp/stage1")" -lt 1000000 ]
check() {
    printf '%s' "$1" > "$tmp/source.mika"
    "$tmp/stage1" < "$tmp/source.mika" > "$tmp/guest"
    "$tmp/stage1" < "$tmp/source.mika" > "$tmp/again"
    cmp "$tmp/guest" "$tmp/again"
    chmod +x "$tmp/guest"
    rc=0; "$tmp/guest" || rc=$?
    [ "$rc" = "$2" ]
    rm -f "$tmp/reference"
    "$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
    rr=0; "$tmp/reference" || rr=$?
    [ "$rc" = "$rr" ]
    [ "$(wc -c < "$tmp/guest")" -lt 1000000 ]
    readelf -lW "$tmp/guest" > "$tmp/segments"
    if grep -E 'INTERP|DYNAMIC' "$tmp/segments"; then return 1; fi
    LC_ALL=C readelf -h "$tmp/guest" | grep -E 'Type: +DYN ' >/dev/null
    grep -E 'GNU_STACK.* RW ' "$tmp/segments" >/dev/null
}
for n in 0 1 42 127 128 200 254 255; do
    check "func main() { native_exit($n) }" "$n"
done
check 'func main() { native_exit(1 - 201 + 242) }' 42
check 'func main() { native_exit(255 + 255 - 255) }' 255
check 'func main () {
 native_exit ( 22+3 - 4 )
 }' 21
check 'func main(){native_exit(2+(5-3)*20)}' 42
check 'func main(){native_exit(3*-4+54)}' 42
check 'func main(){native_exit(-(1-43))}' 42
check 'func main(){native_exit(2147483647-2147483605)}' 42
check '// comment
func main() {
 native_exit(8*5 // line comment
 +2)
} // eof comment' 42
check 'func main(){
    mut left = 20
    mut right = left*2
    right = right+2
    native_exit(right)
}' 42
check 'func main(){
    mut a = -2147483647
    mut a1 = 2147483647
    a = a+a1
    native_exit(a+42)
}' 42
check 'func int base() { return 20 }
func int value() { return base()*2 }
func main() { native_exit(value()+2) }' 42
check 'func int first() { return 22 }
func int second() { return first()+first()-2 }
func main() {
  mut first = 9
  native_exit(second()+first-first)
}' 42
reject() {
    rc=0; "$tmp/stage1" < "$tmp/source.mika" > "$tmp/guest" 2>"$tmp/error" || rc=$?
    [ "$rc" = 2 ] && [ ! -s "$tmp/guest" ] && [ -s "$tmp/error" ] || exit 1
}
for bad in '' 'funcmain(){native_exit(3)}' 'func main(){native_exit()}' 'func main(){native_exit(256)}' 'func main(){native_exit(255+1)}' 'func main(){native_exit(2-3)}' 'func main(){native_exit(1*)}' 'func main(){native_exit(1+)}' 'func main(){native_exit(2)}extra' 'func main(){native_exit(1)' 'func main(){native_exit(no_such_name)}' 'func main(){ x = 1 native_exit(x) }' 'func main(){ mut x = x native_exit(x) }' 'func main(){ mut x = 1 mut x = 2 native_exit(x) }' 'func mainX(){native_exit(1)}' 'func main(){native_exitX(1)}' 'func main(){native_exit(2147483647*2)}' 'func main(){native_exit(2147483648)}' 'func main(){native_exit((2+3)}' ; do
    printf '%s' "$bad" > "$tmp/source.mika"; reject
done
printf 'func main(){native_exit(1)}\000' > "$tmp/source.mika"; reject
src='func main(){native_exit(8)}'
printf "%$((65536-${#src}))s%s" '' "$src" > "$tmp/source.mika"
"$tmp/stage1" < "$tmp/source.mika" > "$tmp/guest"
chmod +x "$tmp/guest"; rc=0; "$tmp/guest" || rc=$?; [ "$rc" = 8 ]
printf ' ' >> "$tmp/source.mika"; reject
(
    printf 'func main(){native_exit('
    i=0; while [ "$i" -lt 32 ]; do printf '('; i=$((i+1)); done
    printf '1'
    i=0; while [ "$i" -lt 32 ]; do printf ')'; i=$((i+1)); done
    printf ')}'
) > "$tmp/source.mika"
reject
grep -q 'nesting' "$tmp/error"
{
    printf 'func main(){\n'
    i=0; while [ "$i" -lt 256 ]; do printf 'mut x%s = 42\n' "$i"; i=$((i+1)); done
} > "$tmp/bindings"
cat "$tmp/bindings" > "$tmp/source.mika"
printf 'native_exit(x255) }\n' >> "$tmp/source.mika"
"$tmp/stage1" < "$tmp/source.mika" > "$tmp/guest"
chmod +x "$tmp/guest"; rc=0; "$tmp/guest" || rc=$?; [ "$rc" = 42 ]
cat "$tmp/bindings" > "$tmp/source.mika"
printf 'mut x256 = 42\nnative_exit(x256) }\n' >> "$tmp/source.mika"
reject
for bad in 'func int x() { return x() } func main(){native_exit(x())}' 'func int x() { return z() } func int z(){return 1} func main(){native_exit(x())}' 'func int x() { return 1 } func main(){native_exit(x(9))}' 'func int x() { return y } func main(){mut y = 2 native_exit(x())}' 'func int x() { return 1 } func int x() { return 2 } func main(){native_exit(x())}' 'func int x() { return 1 } func main(){native_exit(x)}'; do
    printf '%s' "$bad" > "$tmp/source.mika"; reject
done
{
    printf 'func int f0(){return 0}\n'
    i=1
    while [ "$i" -le 13 ]; do
        prev=$((i-1))
        printf 'func int f%s(){return f%s()+f%s()}\n' "$i" "$prev" "$prev"
        i=$((i+1))
    done
    printf 'func main(){native_exit(f13())}\n'
} > "$tmp/source.mika"
reject
grep -q 'budget exceeded' "$tmp/error"
echo "exitcc: 20 stage-0 differential programs, 30 rejection cases and the exact source-size boundary passed"
