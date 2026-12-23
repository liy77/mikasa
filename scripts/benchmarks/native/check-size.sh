#!/bin/sh
# Verifies the decimal 1 MB budget on representative executables, not all inputs.
set -eu
ASTRA=${1:-astra}
ROOT=$(CDPATH='' cd -- "$(dirname -- "$0")/../../.." && pwd)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
awk 'BEGIN {
  print "func main() { println(f0(1)) }"
  for (i=0; i<1200; i++) {
    expr = (i==1199) ? "n" : "f" (i+1) "(n)"
    printf "func int f%d(n: int) { if n < 0 { return 0 }; return %s }\n", i, expr
  }
}' > "$WORK/many.mika"
for src in "$ROOT/examples/mikasa/astra-hello.mika" "$ROOT/scripts/benchmarks/native/branch.mika" "$WORK/many.mika"; do
  for target in linux-x86_64 windows-x86_64; do
    product=$WORK/$(basename "$src")-$target
    "$ASTRA" native "$src" --target "$target" -o "$product"
    n=$(wc -c < "$product")
    printf '%s %s %d bytes\n' "$(basename "$src")" "$target" "$n"
    test "$n" -lt 1000000
    if [ "$target" = linux-x86_64 ] && [ "$(uname -sm)" = "Linux x86_64" ]; then
      "$product" > "$WORK/stdout"
      case "$(basename "$src")" in
        many.mika) test "$(cat "$WORK/stdout")" = 1 ;;
        branch.mika) test "$(cat "$WORK/stdout")" = 743708 ;;
        astra-hello.mika) printf 'Astra VM\nsoma 1..5 = 10\n' | cmp - "$WORK/stdout" ;;
      esac
    fi
  done
done
