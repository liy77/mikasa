#!/usr/bin/env bash
# Downloadable bootstrap: no checkout of this script's repository is required.
set -euo pipefail

usage() {
  cat <<'HELP'
Usage: bash install-sdk.sh [--version TAG|FULL_COMMIT] [--bin-dir DIR] [--with-lsp]
Build and install mikasa and astra from the official Git repository.
Default: current main, installed to $HOME/.local/bin. No sudo or PATH edits.
--version requires an existing tag or full 40-character commit with the SDK.
--with-lsp also builds and installs mikasa-lsp. JIT is not enabled.
Requires Bash, Git, working stable Rust/Cargo and native build tools.
HELP
}
die() { printf 'Mikasa: %s\n' "$*" >&2; exit 1; }
version= bin_dir= with_lsp=0
while (($#)); do
  case $1 in
    --help|-h) usage; exit 0 ;;
    --bin-dir|--version)
      option=$1
      [[ $# -ge 2 && -n $2 && $2 != -* ]] || die "missing value for $option"
      if [[ $option == --version ]]; then version=$2; else bin_dir=$2; fi
      shift 2 ;;
    --with-lsp) with_lsp=1; shift ;;
    *) die "unknown argument: $1 (see --help)" ;;
  esac
done
bin_dir=${bin_dir:-${HOME:?Set HOME or pass --bin-dir}/.local/bin}
for tool in git cargo rustc; do command -v "$tool" >/dev/null || die "$tool is required but not on PATH"; done

ref=refs/heads/main
if [[ -n $version ]]; then
  if [[ $version =~ ^[[:xdigit:]]{40}$ ]]; then ref=$version
  else git check-ref-format "refs/tags/$version" || die "invalid tag: $version"; ref=refs/tags/$version; fi
fi
case "$(uname -s)" in
  Linux|Darwin) ext= ;;
  MINGW*|MSYS*) ext=.exe ;;
  *) die 'unsupported shell/OS; use Linux, macOS, or Git Bash on Windows' ;;
esac
names=(mikasa astra)
args=(-p mikasa --bin mikasa -p astra-vm --bin astra)
if ((with_lsp)); then names+=(mikasa-lsp); args+=(-p mikasa-lsp --bin mikasa-lsp); fi
mkdir -p -- "$bin_dir"
bin_dir=$(cd -- "$bin_dir" && pwd -P)
for name in "${names[@]}"; do
  dest="$bin_dir/$name$ext"
  [[ ! -L $dest && ( ! -e $dest || -f $dest ) ]] || die "refusing non-regular destination: $dest"
done

stage=$(mktemp -d "$bin_dir/.mikasa-install.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
src=$stage/source
git init -q "$src"
git -C "$src" remote add origin https://github.com/liy77/mikasa.git
git -C "$src" fetch --quiet --depth 1 origin "$ref"
git -C "$src" checkout --quiet --detach FETCH_HEAD
git -C "$src" submodule update --init --recursive
revision=$(git -C "$src" rev-parse HEAD)
printf 'Building Mikasa from %s\n' "$revision"
(
  cd "$src"
  # Explicit host target: ignore any accidental cross-target Cargo default.
  host=$(rustc -vV | sed -n 's/^host: //p')
  [[ -n $host ]] || die 'cannot determine host target from rustc -vV'
  cargo build --release --locked --target "$host" --target-dir "$stage/build" "${args[@]}"
  for name in "${names[@]}"; do
    artifact="$stage/build/$host/release/$name$ext"
    [[ -s $artifact ]] || die "missing build output: $name$ext"
    cp -- "$artifact" "$stage/$name$ext"
    chmod 755 "$stage/$name$ext"
  done
)
# No installed file changes until *all* build outputs have been staged.
for name in "${names[@]}"; do mv -f -- "$stage/$name$ext" "$bin_dir/$name$ext"; done
printf 'Installed from %s into %s\n' "$revision" "$bin_dir"
printf 'Verify: %q --version\n' "$bin_dir/mikasa$ext"
case ":${PATH:-}:" in *":$bin_dir:"*) ;; *) printf 'To use in this shell: export PATH=%q:"$PATH"\n' "$bin_dir" ;; esac
