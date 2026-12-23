#!/usr/bin/env bash
# Offline integration test: real Git refs/checkout, isolated HOME, deterministic builder.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/install-sdk.sh
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
export HOME=$root/home GIT_CONFIG_NOSYSTEM=1
repo=$root/repo bin="$root/bin with spaces"
mkdir -p "$HOME" "$root/tools"
git init -q -b main "$repo"
git -C "$repo" -c user.name=test -c user.email=test@example.invalid commit --allow-empty -qm initial
commit=$(git -C "$repo" rev-parse HEAD)
git -C "$repo" tag v-test
git config --global url."file://$repo".insteadOf https://github.com/liy77/mikasa.git
cat > "$root/tools/rustc" <<'RUST'
#!/bin/sh
echo 'host: test-host'
RUST
cat > "$root/tools/cargo" <<'CARGO'
#!/usr/bin/env bash
set -eu
[[ $1 == build && $2 == --release && $3 == --locked && $4 == --target && $5 == test-host && $6 == --target-dir ]]
dir="$7/test-host/release"
mkdir -p "$dir"; shift 7
while (($#)); do
  [[ $1 == -p && $3 == --bin ]]
  if [[ $4 != "${SKIP:-}" ]]; then printf '%s\n' "$4" > "$dir/$4${EXT:-}"; fi
  shift 4
done
exit "${CARGO_EXIT:-0}"
CARGO
chmod +x "$root/tools/"*
export PATH="$root/tools:$PATH"
bash "$script" --help | grep -q -- '--bin-dir'
bash "$script" --bin-dir "$bin" --version v-test --with-lsp > "$root/log"
grep -q "$commit" "$root/log"
for name in mikasa astra mikasa-lsp; do [[ -x "$bin/$name" && $(cat "$bin/$name") == "$name" ]]; done
printf original > "$bin/mikasa"
for failure in cargo artifact tag badflag missing; do
  case $failure in
    cargo) opts=(--version "$commit"); export CARGO_EXIT=7 ;;
    artifact) opts=(); unset CARGO_EXIT; export SKIP=astra ;;
    tag) opts=(--version missing-tag); unset SKIP ;;
    badflag) opts=(--bogus) ;;
    missing) opts=(--version) ;;
  esac
  if bash "$script" --bin-dir "$bin" "${opts[@]}" >"$root/log" 2>&1; then echo "unexpected success: $failure"; exit 1; fi
  [[ $(cat "$bin/mikasa") == original ]]
done
[[ -z $(find "$bin" -name '.mikasa-install.*') ]]
bash "$script" --version "$commit" >"$root/log"
[[ -x $HOME/.local/bin/mikasa && ! -e $HOME/.local/bin/mikasa-lsp ]]
cat > "$root/tools/uname" <<'UNAME'
#!/bin/sh
echo MINGW64_NT-10.0
UNAME
chmod +x "$root/tools/uname"
git_bin=$(command -v git)
cat > "$root/tools/git" <<WRAP
#!/bin/sh
PATH='${PATH#*:}' exec "$git_bin" "\$@"
WRAP
chmod +x "$root/tools/git"
EXT=.exe bash "$script" --bin-dir "$bin" >"$root/log"
[[ -x "$bin/mikasa.exe" && -x "$bin/astra.exe" ]]
echo 'SDK installer tests passed'
