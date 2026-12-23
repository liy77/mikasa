#!/bin/sh
# Linux x86-64. Only run compiler candidates and Mikasa sources you trust.
# Candidate protocol: Mikasa source on stdin, native ELF on stdout, errors on stderr.
set -eu
export LC_ALL=C

fail() {
    printf 'self-host: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 2 ] || fail 'usage: sh bootstrap/check-self-host.sh STAGE1 COMPILER.mika'
[ "$(uname -s):$(uname -m)" = Linux:x86_64 ] || fail 'requires Linux x86-64'
for tool in readelf timeout env cmp grep mktemp; do
    command -v "$tool" >/dev/null || fail "missing tool: $tool"
done
[ -f "$1" ] && [ -r "$1" ] || fail 'stage 1 missing or unreadable'
[ -f "$2" ] && [ -r "$2" ] || fail 'compiler source missing or unreadable'

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
cp -- "$1" "$tmp/stage1"
cp -- "$2" "$tmp/compiler.mika"
cd "$tmp"

check_elf() {
    bytes=$(wc -c < "$1")
    [ "$bytes" -gt 0 ] && [ "$bytes" -lt 1000000 ] || fail "$1: size $bytes is outside 1..999999 bytes"
    readelf -hW "$1" > header && readelf -lW "$1" > phdr &&
        readelf -dW "$1" > dynamic || fail "$1: invalid ELF"
    grep -E 'Class: +ELF64$' header >/dev/null &&
        grep -E 'Machine: +Advanced Micro Devices X86-64$' header >/dev/null &&
        grep -E 'Type: +(DYN|EXEC) ' header >/dev/null || fail "$1: not x86-64 executable ELF"
    if grep -Eq '^ +INTERP ' phdr || grep -Fq '(NEEDED)' dynamic; then
        fail "$1: has a dynamic interpreter or shared dependency"
    fi
    grep -E '^ +GNU_STACK .* RW +0x' phdr >/dev/null || fail "$1: missing non-executable stack declaration"
    if grep -Eq '^ +LOAD .* R?W *E ' phdr; then fail "$1: writable executable segment"; fi
    chmod u+x "$1"
}

run_clean() {
    timeout -k 2s 15s env -i PATH= LC_ALL=C "./$1"
}

build() {
    rc=0
    run_clean "$1" < "$2" > "$3" 2> diagnostic || rc=$?
    if [ "$rc" -ne 0 ]; then
        cat diagnostic >&2
        fail "$1 failed to compile $2 (exit $rc); $3 is not verified"
    fi
    check_elf "$3"
}

check_elf stage1
build stage1 compiler.mika stage2
build stage2 compiler.mika stage3
cmp -s stage2 stage3 || fail 'stage 2 and stage 3 are not byte-identical'

for expected in 19 42; do
    printf 'func main() { native_exit(%s + 1) }\n' "$((expected - 1))" > guest.mika
    for stage in stage1 stage2 stage3; do
        build "$stage" guest.mika "guest-$stage"
        rc=0
        run_clean "guest-$stage" > guest.stdout 2> guest.stderr || rc=$?
        [ "$rc" -eq "$expected" ] && [ ! -s guest.stdout ] && [ ! -s guest.stderr ] ||
            fail "$stage: smoke program returned $rc, expected $expected with no output"
    done
    cmp -s guest-stage2 guest-stage3 || fail "stage 2 and stage 3 disagree on smoke program $expected"
done

printf 'func main() { native_exit( }\n' > invalid.mika
for stage in stage1 stage2 stage3; do
    rc=0
    run_clean "$stage" < invalid.mika > rejected 2> diagnostic || rc=$?
    [ "$rc" -eq 2 ] && [ ! -s rejected ] && [ -s diagnostic ] ||
        fail "$stage: malformed source did not exit 2 with only an error diagnostic"
done

printf 'self-host: stage 2 and stage 3 match (%s bytes); smoke and rejection tests passed\n' "$(wc -c < stage3)"
printf '%s\n' 'self-host: fixed point for this compiler source and target only; not full-language parity'
