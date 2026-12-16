# Mikasa documentation site

The public site lives at [liy77.github.io/mikasa/](https://liy77.github.io/mikasa/).
Its source is plain HTML, CSS, and a small amount of optional JavaScript. Links
are relative to the project site, so the same pages also work in a preview.

- `index.html` is the product home; `docs/` is the guide and navigation.
- `assets/` holds the shared visual system and Mikasa branding.
- `out/` and the adjacent Python generator are the legacy site. They are never
  copied to the current deploy.

## Check and preview

Requires Node.js 20+; no packages or accounts are needed.

```sh
node --test site/build.test.mjs site/highlight.test.mjs site/theme.test.mjs
node site/build.mjs --check
node site/build.mjs --out site/dist
```

Choose a new output directory if `site/dist` already exists.
Run `node site/preview.mjs site/dist` to serve the output behind the
`/mikasa/` path to test the exact GitHub Pages URL structure.
The build checks internal assets, links, and anchors and adds the sitemap
and `.nojekyll` file.
Documentation snippets use `<pre><code data-lang="…">`; choose `mikasa`,
`rust`, `shell`, `toml`, `json`, or `text`. The build adds syntax color
without changing the source copied from each example. Without JavaScript,
the site still follows the system theme.

## Publish an update

1. Commit the sources and push `main`.
2. From that same clean checkout, run `bash scripts/publish-pages.sh` using
   a GitHub account with write access. This stages a clean artifact on the
   `gh-pages` branch, without force-pushing or modifying your worktree.
3. In the repository's Pages settings, use **Deploy from a branch**,
   **gh-pages**, **/ (root)**. This is configured once, not on each publish.
4. Open the site. The deployed source commit is available at [version.txt](https://liy77.github.io/mikasa/version.txt).

The deployment branch contains only the public artifact. Edit source on
`main`, not directly on `gh-pages`.
