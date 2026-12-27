#!/bin/sh
set -eu
# Build from the matching Blood source tree, like its own concurrency arena.
blood=$(realpath "$1")
src=$(realpath "$2")
out=$(realpath -m "$3")
here=$(dirname "$(realpath "$0")")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -R "$src/std" "$src/pkg" "$tmp/"
mkdir -p "$tmp/bench/src"
cp "$here/package.blood" "$tmp/bench/"
cp "$here/main.blood" "$tmp/bench/src/"
cd "$tmp"
echo 'Workspace { members: ["std", "pkg/**", "bench"] }' > workspace.blood
export BLOOD_STD_STORE=0
"$blood" load --stage-only .
"$blood" --frozen build --release --opt 3 --lto off bench.main -o "$out"
