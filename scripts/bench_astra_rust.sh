#!/usr/bin/env bash
# Linux x86-64, Bash 5+. Use an optimized host Astra build.
# Usage: bash scripts/bench_astra_rust.sh /path/to/astra [rustc]
# Build Astra with: cargo build --locked --release -p astra-vm --bin astra
# Example: taskset -c 2 bash scripts/bench_astra_rust.sh target/release/astra
# Compile includes process launch, parsing, codegen, and output; Rust also links.
# Run includes process launch and one checksum print, but not compilation.
# The fixed inputs keep i64 operations in bounds; Rust still checks overflow.
# Rust may inline/optimize calls; no optimizer is deliberately disabled.
set -euo pipefail
ulimit -c 0
export LC_ALL=C
if (( BASH_VERSINFO[0] < 5 )) || [[ $(uname -sm) != "Linux x86_64" ]]; then
    echo "benchmark requires Bash 5+ on Linux x86-64" >&2
    exit 2
fi
astra=$(realpath "${1:?pass an optimized Astra binary}")
rustc=${2:-rustc}
rustc=$(command -v -- "$rustc")
if [[ $rustc != /* ]]; then rustc="$PWD/$rustc"; fi
dir=$(mktemp -d)
trap 'rm -f -- "$dir"/*.mika "$dir"/*.rs "$dir"/*.native "$dir"/*.rust; rmdir "$dir"' EXIT
cd "$dir"

cat > recurrence.mika <<'MIKA'
func main() {
    mut x = 17
    for i in 0..12000000 { x = (x * 1664525 + 1013904223) % 2147483647 }
    println(x)
}
MIKA
cat > recurrence.rs <<'RS'
fn main() {
    let mut x = 17i64;
    for _ in 0..12_000_000 { x = (x * 1_664_525 + 1_013_904_223) % 2_147_483_647; }
    println!("{x}");
}
RS
cat > addsub.mika <<'MIKA'
func main() {
    mut x = 17
    mut acc = 0
    for i in 0..12000000 {
        if x > 1048576 { x -= 1048576 }
        else { x += 8191 }
        acc += x
    }
    println(acc)
}
MIKA
cat > addsub.rs <<'RS'
fn main() {
    let mut x = 17i64;
    let mut acc = 0i64;
    for _ in 0..12_000_000 {
        if x > 1_048_576 { x -= 1_048_576; }
        else { x += 8191; }
        acc += x;
    }
    println!("{acc}");
}
RS
cat > branch.mika <<'MIKA'
func main() {
    mut x = 17
    for i in 0..12000000 {
        if x % 4 < 2 { x = (x * 71 + i) % 1000003 }
        else { x = (x * 53 + i) % 1000033 }
    }
    println(x)
}
MIKA
cat > branch.rs <<'RS'
fn main() {
    let mut x = 17i64;
    for i in 0..12_000_000 {
        if x % 4 < 2 { x = (x * 71 + i) % 1_000_003; }
        else { x = (x * 53 + i) % 1_000_033; }
    }
    println!("{x}");
}
RS
cat > calls.mika <<'MIKA'
func int advance(x: int, i: int) {
    return (x * 31 + i) % 1000003
}
func int pair(x: int, i: int) {
    return advance(advance(x, i), i)
}
func main() {
    mut x = 17
    for i in 0..12000000 { x = pair(x, i) }
    println(x)
}
MIKA
cat > calls.rs <<'RS'
fn advance(x: i64, i: i64) -> i64 { (x * 31 + i) % 1_000_003 }
fn pair(x: i64, i: i64) -> i64 { advance(advance(x, i), i) }
fn main() {
    let mut x = 17i64;
    for i in 0..12_000_000 { x = pair(x, i); }
    println!("{x}");
}
RS
build() {
    if [[ $1 == native ]]; then
        "$astra" build "$work.mika" --native --target linux-x86_64 -o "${2:-$work.native}" >/dev/null
    else
        "$rustc" --edition=2021 -C opt-level=3 -C overflow-checks=yes -C panic=abort "$work.rs" -o "${2:-$work.rust}"
    fi
}
measure() {
    local start=${EPOCHREALTIME/./} end
    if [[ $1 == compile ]]; then
        build "$2" "$work-sample-$3.$2"
    else
        local answer
        answer=$(./"$work.$2")
        [[ $answer == "$expected" ]] || { echo "wrong result ($work $2): $answer" >&2; exit 1; }
    fi
    end=${EPOCHREALTIME/./}
    duration=$((end-start))
}
report() {
    local -a sorted
    mapfile -t sorted < <(printf '%s\n' "${@:3}" | sort -n)
    printf '%s %s n=%d median_us=%d p90_us=%d min_us=%d max_us=%d\n' \
        "$1" "$2" "${#sorted[@]}" "${sorted[5]}" "${sorted[9]}" "${sorted[0]}" "${sorted[10]}"
}
bench_phase() {
    local phase=$1 i tool
    local -a a=() b=() order
    for ((i=0; i<14; i++)); do
        order=(native rust)
        if (( i % 2 )); then order=(rust native); fi
        for tool in "${order[@]}"; do
            measure "$phase" "$tool" "$i"
            if (( i >= 3 )); then
                if [[ $tool == native ]]; then a+=("$duration"); else b+=("$duration"); fi
            fi
        done
    done
    report "$phase" astra "${a[@]}"
    report "$phase" rust "${b[@]}"
}
printf 'machine=%s astra=%s\n' "$(uname -m)" "$astra"
printf 'kernel=%s bash=%s affinity=%s\n' "$(uname -r)" "$BASH_VERSION" "$(grep Cpus_allowed_list /proc/self/status | cut -f2)"
"$rustc" -Vv
work=overflow
cat > overflow.mika <<'MIKA'
func int inc(x: int) { return x + 1 }
func main() { println(inc(9223372036854775807)) }
MIKA
cat > overflow.rs <<'RS'
fn inc(x: i64) -> i64 { x + 1 }
fn main() { println!("{}", inc(i64::MAX)); }
RS
for tool in native rust; do
    build "$tool"
    if (./"overflow.$tool" >/dev/null 2>&1; status=$?; exit "$status") 2>/dev/null; then
        echo "expected i64 overflow to fail ($tool)" >&2; exit 1
    fi
done
printf 'overflow probe: both executables rejected MAX + 1\n'
for work in recurrence addsub branch calls; do
    for tool in native rust; do build "$tool"; done
    expected=$(./"$work.rust")
    [[ $expected =~ ^[0-9]+$ ]] && [[ $(./"$work.native") == "$expected" ]] || {
        echo "workload outputs disagree: $work" >&2; exit 1;
    }
    printf '\nworkload=%s iterations=12000000 checksum=%s native_bytes=%s rust_bytes=%s\n' \
        "$work" "$expected" "$(wc -c < "$work.native")" "$(wc -c < "$work.rust")"
    bench_phase compile
    bench_phase run
done
work=scale
{
    for ((j=0; j<512; j++)); do printf 'func int f%d(x: int) { return x + %d }\n' "$j" "$j"; done
    printf 'func main() {\nmut acc = 0\n'
    for ((j=0; j<512; j++)); do printf 'acc = f%d(acc)\n' "$j"; done
    printf 'println(acc)\n}\n'
} > scale.mika
{
    for ((j=0; j<512; j++)); do printf 'fn f%d(x: i64) -> i64 { x + %d }\n' "$j" "$j"; done
    printf 'fn main() {\nlet mut acc = 0i64;\n'
    for ((j=0; j<512; j++)); do printf 'acc = f%d(acc);\n' "$j"; done
    printf 'println!("{acc}");\n}\n'
} > scale.rs
for tool in native rust; do
    build "$tool"
    [[ $(./"scale.$tool") == 130816 ]]
done
printf '\nworkload=scale functions=512 checksum=130816 compile-only\n'
bench_phase compile
