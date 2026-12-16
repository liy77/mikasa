#!/usr/bin/env bash
# Publish a clean, already-pushed main checkout to the dedicated Pages branch.
set -euo pipefail
root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
cd "$root"
if [ "$#" -ne 0 ]; then
  printf '%s\n' 'Usage: bash scripts/publish-pages.sh' >&2
  exit 2
fi
if [ -n "$(git status --porcelain --untracked-files=normal)" ]; then
  printf '%s\n' 'Commit the site changes first; the checkout must be clean.' >&2
  exit 1
fi
remote_main="$(git ls-remote --exit-code origin refs/heads/main)"
if [ "$(git rev-parse HEAD)" != "${remote_main%%$'\t'*}" ]; then
  printf '%s\n' 'Deploy from the exact commit already on origin/main.' >&2
  exit 1
fi
origin="$(git remote get-url --push origin)"
temp="$(mktemp -d)"
trap 'rm -rf -- "$temp"' EXIT
node site/build.mjs --out "$temp/public"
site_sha="$(git rev-parse HEAD)"
printf '%s\n' "$site_sha" > "$temp/public/version.txt"

pages_ref="$(git ls-remote "$origin" refs/heads/gh-pages)"
deploy="$temp/deploy"
if [ -n "$pages_ref" ]; then
  git clone --quiet --single-branch --branch gh-pages -- "$origin" "$deploy"
  # Preserve a Pages custom domain, if the repository owner configured one.
  if [ -f "$deploy/CNAME" ]; then cp "$deploy/CNAME" "$temp/public/CNAME"; fi
  # Remove only tracked content from the isolated deployment checkout.
  git -C "$deploy" rm -q -r --ignore-unmatch -- .
else
  git init --quiet --initial-branch=gh-pages "$deploy"
  git -C "$deploy" remote add origin "$origin"
fi
cp -R "$temp/public/." "$deploy/"
git -C "$deploy" add --all
if git -C "$deploy" diff --cached --quiet; then
  printf '%s\n' 'GitHub Pages already has this artifact.'
  exit 0
fi
for field in user.name user.email; do
  if field_value="$(git config --get "$field")"; then git -C "$deploy" config "$field" "$field_value"; fi
done
git -C "$deploy" commit -qm "Deploy Mikasa Pages from $site_sha"
expect="$(git -C "$deploy" rev-parse HEAD)"
git -C "$deploy" push origin HEAD:refs/heads/gh-pages
actual="$(git ls-remote --exit-code "$origin" refs/heads/gh-pages)"
test "${actual%%$'\t'*}" = "$expect"
printf 'Verified gh-pages %s\n' "$expect"
