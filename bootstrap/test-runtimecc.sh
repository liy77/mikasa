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
[ "$(wc -c < "$tmp/runtimecc")" -lt 1000000 ]
cat > "$tmp/source.mika" <<'SRC'
func int score(x: int) { return 9 * (x - 2) + 42 }
func main() { native_exit(score(native_argc())) }
SRC
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/again"
cmp "$tmp/guest" "$tmp/again"
chmod +x "$tmp/guest"
[ "$(wc -c < "$tmp/guest")" -lt 1000000 ]
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference"
for expected in 24 33 42 51; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$expected" ] || exit 1
    set -- "$@" next
done
readelf -lW "$tmp/guest" > "$tmp/segments"
if grep -E 'INTERP|DYNAMIC|GNU_STACK.*RWE' "$tmp/segments"; then exit 1; fi
# This ELF intentionally has no sections, so disassemble the raw code range.
objdump -D -b binary -m i386:x86-64 --start-address=475 "$tmp/guest" > "$tmp/dis"
for instruction in call ret imul sub syscall; do grep -qw "$instruction" "$tmp/dis"; done
for operator in '<' '<=' '>' '>=' '==' '!='; do
    case "$operator" in
        '<') expected='77 77 22 22' ;;
        '<=') expected='77 77 77 22' ;;
        '>') expected='22 22 22 77' ;;
        '>=') expected='22 22 77 77' ;;
        '==') expected='22 22 77 22' ;;
        '!=') expected='77 77 22 77' ;;
    esac
    cat > "$tmp/source.mika" <<SRC
func int branch(x: int) {
    if x - 2 $operator 0 { return 77 } else { return 22 }
}
func main() { native_exit(branch(native_argc())) }
SRC
    rm -f "$tmp/reference"
    "$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
    "$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
    objdump -D -b binary -m i386:x86-64 --start-address=475 "$tmp/guest" > "$tmp/dis"
    grep -Eq '0f 8[45c-f] ' "$tmp/dis"
    set --
    for value in $expected; do
        g=0; "$tmp/guest" "$@" || g=$?
        r=0; "$tmp/reference" "$@" || r=$?
        [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
        set -- "$@" next
    done
done
cat > "$tmp/source.mika" <<'SRC'
func int branch(x: int) {
    if x == 0 { return 42 } else { return 2147483647 * 2147483647 * 3 }
}
func main() { native_exit(branch(native_argc())) }
SRC
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
rc=0; "$tmp/guest" || rc=$?; [ "$rc" = 42 ]
rc=0; "$tmp/guest" a || rc=$?; [ "$rc" = 2 ]
cat > "$tmp/source.mika" <<'SRC'
func int sum(n: int) {
    mut i = 0
    mut total = i
    while i < n {
        i = i + 1
        total = total + i
    }
    return total
}
func main() { native_exit(sum(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
objdump -D -b binary -m i386:x86-64 --start-address=475 "$tmp/guest" > "$tmp/dis"
grep -qw leave "$tmp/dis"
grep -Eq 'e9 [0-9a-f]{2} ff ff ff.*jmp' "$tmp/dis"
set --
for value in 0 1 3 6; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int square(x: int) {
    mut tmp = x*x
    return tmp
}
func int score(x: int) {
    mut tmp = square(x+1)
    return tmp + square(x) + x
}
func main() { native_exit(score(native_argc()) + square(2)) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/again"
cmp "$tmp/guest" "$tmp/again"
[ "$(wc -c < "$tmp/guest")" -lt 1000000 ]
objdump -D -b binary -m i386:x86-64 --start-address=475 "$tmp/guest" > "$tmp/dis"
[ "$(grep -w call "$tmp/dis" | grep -vc "0x189$")" = 4 ]
[ "$(grep -w call "$tmp/dis" | grep -v "0x189$" | awk '{print $NF}' | sort -u | wc -l)" = 2 ]
set --
for value in 5 10 19 32; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int baseline() { return 4 }
func int weight(a: int, b: int, c: int) { return a*9 + b*2 - c }
func int nest(a: int, b: int) { return weight(a,b,baseline()) + a + b }
func main() { native_exit(nest(native_argc(),3)) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 5 15 25 35; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int baseline_unused(x: int) { return x+1 }
func touch(x: int) {
    if x == 0 { return }
    mut k = x
    k = k + 1
}
func int combine(x: int) {
    touch(x)
    baseline_unused(x)
    if x < 0 { return 90 }
    mut k = 0
    while k < x {
        mut step = 1
        if k > 1 { step = 2 }
        k = k + step
    }
    return k
}
func main() { native_exit(combine(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 0 1 2 4; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int even(x: int) {
    if x == 0 { return 1 }
    return odd(x-1)
}
func int odd(x: int) {
    if x == 0 { return 0 }
    return even(x-1)
}
func main() { native_exit(even(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 1 0 1 0; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
printf '%s' 'func int f(a: int){return f(a)} func main(){native_exit(f(3))}' | "$tmp/runtimecc" > "$tmp/guest"
rc=0; "$tmp/guest" || rc=$?; [ "$rc" = 2 ]
cat > "$tmp/source.mika" <<'SRC'
func bool guarded(enabled: bool, x: int) {
    return enabled && x*9223372036854775807 > 0
}
func int result(n: int) {
    mut positive = !(n == 0)
    positive = positive || guarded(false,2)
    if positive && (guarded(true,1) || guarded(true,2)) { return 42 }
    return 23
}
func main() { native_exit(result(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 23 42 42 42; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int total(n: int) {
    mut sum = 0
    for i in 0..n {
        if i > 1 { break }
        sum += i+1
        loop {
            sum -= 1
            break
        }
    }
    return sum
}
func main() { native_exit(total(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 0 0 1 1; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
cat > "$tmp/source.mika" <<'SRC'
func int bucket(x: int) {
    mut v = x; v += 1;
    if v == 1 { return 10; }
    else if v == 2 { return 20; }
    else if v == 3 { return 30; }
    else { return 40; }
}
func main() { native_exit(bucket(native_argc())) }
SRC
rm -f "$tmp/reference"
"$astra" build --native "$tmp/source.mika" -o "$tmp/reference" >/dev/null
"$tmp/runtimecc" < "$tmp/source.mika" > "$tmp/guest"
set --
for value in 10 20 30 40; do
    g=0; "$tmp/guest" "$@" || g=$?
    r=0; "$tmp/reference" "$@" || r=$?
    [ "$g" = "$r" ] && [ "$g" = "$value" ] || exit 1
    set -- "$@" next
done
for src in  'func int f(a: int){return a*2147483647*2147483647} func main(){native_exit(f(native_argc()))}'  'func int f(a: int){return a+255} func main(){native_exit(f(native_argc()))}'; do
    printf '%s' "$src" | "$tmp/runtimecc" > "$tmp/guest"
    rc=0; "$tmp/guest" a b c || rc=$?
    [ "$rc" = 2 ]
done
for bad in  'func int f(a: int){return b} func main(){native_exit(f(3))}'  'func int f(a: int){return a} func main(){native_exit(f())}'  'func int f(a: int){return a} func main(){native_exit(f(1,2))}'  'func int f(a: int){return a} func main(){native_exit(f(3))} trailing' \
 'func int native_argc(a: int){return a} func main(){native_exit(native_argc(3))}' \
 'func int f(native_exit: int){return native_exit} func main(){native_exit(f(3))}' \
 'func int f(a: int){if a = = 0 {return 1} else {return 2}} func main(){native_exit(f(3))}' \
 'func int f(a: int){if a < 0 {return 1}} func main(){native_exit(f(3))}' \
 'func int f(a: int){mut x = x return x} func main(){native_exit(f(3))}' \
 'func int f(a: int){mut a = 1 return a} func main(){native_exit(f(3))}' \
 'func int f(a: int){mut x = 1 mut x = 2 return x} func main(){native_exit(f(3))}' \
 'func int f(a: int){while a < 3 {a = a+1} return a} func main(){native_exit(f(3))}' \
 'func int f(a: int){mut x = 0 while x < a {mut y = 1 x = x+y} return y} func main(){native_exit(f(3))}' \
 'func int f(a: int){return a} func int f(a:int){return a} func main(){native_exit(f(3))}' \
 'func int f(a: int){mut x = 1 return x} func int g(a:int){return x} func main(){native_exit(g(3))}' \
 'func int f(a: int){return a} func int g(a:int){return f(a, a)} func main(){native_exit(g(3))}' \
 'func int f(a: int, a: int){return a} func main(){native_exit(f(3,4))}' \
 'func int f(a:int,b:int,c:int,d:int,e:int,f:int,g:int,h:int,i:int){return a} func main(){native_exit(f(3))}' \
 'func int f(a: int,b: int){return a} func main(){native_exit(f(3,))}' \
 'func int f(){return 3} func main(){native_exit(f(3))}' \
 'func f(){return} func main(){native_exit(f())}' \
 'func f(){return 3} func int g(){f() return 3} func main(){native_exit(g())}' \
 'func bool f(){return 1} func main(){native_exit(1)}' \
 'func int f(){return true+1} func main(){native_exit(1)}' \
 'func bool f(b: bool){return b} func int g(){if f(1){return 1} return 2} func main(){native_exit(g())}' \
 'func int f(){mut x = true x = 2 return 1} func main(){native_exit(f())}' \
 'func bool f(){return 1 && false} func main(){native_exit(1)}' \
 'func int f(){return 9223372036854775808} func main(){native_exit(1)}' \
 'func int f(){break return 1} func main(){native_exit(1)}' \
 'func int f(){for i in 0..2 { i += 1 } return 1} func main(){native_exit(1)}' \
 'func int f(){for i in 0..2 {} return i} func main(){native_exit(1)}' \
 'func int f(){mut x = false x += 1 return 1} func main(){native_exit(1)}'; do
    rc=0; printf '%s' "$bad" | "$tmp/runtimecc" > "$tmp/guest" 2> "$tmp/error" || rc=$?
    [ "$rc" = 2 ] && [ ! -s "$tmp/guest" ] && [ -s "$tmp/error" ] || exit 1
done
echo 'runtimecc: four argument counts, 24 branch outcomes, four loop outcomes, four multi-helper, four multi-arity, four scoped/void outcomes, four recursive outcomes, four bool outcomes, four range/loop outcomes and four else-if outcomes matched Astra; deterministic ELF, real calls, four runtime traps (including an untaken trap) and 32 compile rejections passed'
