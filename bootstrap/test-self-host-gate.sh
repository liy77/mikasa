#!/bin/sh
# Reject fake candidates; require the real runtimecc bootstrap to reach a fixed point.
set -eu
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
astra=${ASTRA:-astra}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
"$astra" build --native "$dir/exitcc.mika" --max-bytes 999999 -o "$tmp/exitcc"
"$astra" build --native "$dir/runtimecc.mika" --max-bytes 999999 -o "$tmp/stage1"

expect_rejection() {
    rc=0
    sh "$dir/check-self-host.sh" "$1" "$dir/exitcc.mika" >"$tmp/out" 2>"$tmp/err" || rc=$?
    if [ "$rc" -ne 1 ] || [ -s "$tmp/out" ] || ! grep -Fq "$2" "$tmp/err"; then
        cat "$tmp/out" "$tmp/err" >&2
        exit 1
    fi
}

printf 'not an ELF\n' > "$tmp/text"
expect_rejection "$tmp/text" 'stage1: invalid ELF'
head -c 1000000 /dev/zero > "$tmp/large"
expect_rejection "$tmp/large" 'stage1: size 1000000 is outside 1..999999 bytes'
expect_rejection "$tmp/exitcc" 'stage1 failed to compile compiler.mika (exit 2); stage2 is not verified'
sh "$dir/check-self-host.sh" "$tmp/stage1" "$dir/runtimecc.mika"

# Independently keep and exercise the self-produced compiler with the runtime
# differential suite instead of testing only the Astra-built seed again.
env -i PATH= "$tmp/stage1" < "$dir/runtimecc.mika" > "$tmp/stage2"
chmod u+x "$tmp/stage2"
for test_script in "$dir"/test-runtime*.sh; do
    ASTRA="$astra" RUNTIMECC="$tmp/stage2" sh "$test_script"
done
# Change source semantics, not merely whitespace: the self-built compiler must
# produce a different working compiler, with the new behavior on invalid input.
sed 's/runtimecc: invalid or unsupported source/runtimecc: mutated diagnostic witness/' "$dir/runtimecc.mika" > "$tmp/changed.mika"
env -i PATH= "$tmp/stage2" < "$tmp/changed.mika" > "$tmp/changed"
chmod u+x "$tmp/changed"
if cmp -s "$tmp/stage2" "$tmp/changed"; then exit 1; fi
rc=0
printf 'func main( {\n' | env -i PATH= "$tmp/changed" > "$tmp/out" 2> "$tmp/err" || rc=$?
[ "$rc" -eq 2 ] && [ ! -s "$tmp/out" ] || exit 1
grep -Fxq 'runtimecc: mutated diagnostic witness' "$tmp/err"
printf '%s\n' 'self-host gate: fixed point, self-produced compiler parity, and source mutation passed'
