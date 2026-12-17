#!/usr/bin/env bash
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/astra-zlib-bench.XXXXXX")
trap 'rm -rf "$work"' EXIT

"${ASTRA:-astra}" build --native --target linux-x86_64 "$repo/examples/native/zlib_filter.mika" -o "$work/mika-zlib" >&2
"${CC:-cc}" -std=c11 -O3 -Wall -Wextra -Werror "$repo/scripts/benchmarks/zlib_reference.c" -lz -o "$work/zlib-reference"
node "$repo/scripts/benchmarks/zlib_native.mjs" "$work/mika-zlib" "$work/zlib-reference" "${1:-21}"
