# Mikasa documentation site

The public site lives at [liy77.github.io/mikasa/](https://liy77.github.io/mikasa/).
MocidaUI enhances the static HTML and CSS with interactive controls.
The navigation and articles remain readable without JavaScript. Links
are relative to the project site, so the same pages also work in a preview.

- `index.html` is the product home; `docs/` is the guide and navigation.
- `assets/` holds the shared visual system and Mikasa branding.
- `out/` and the adjacent Python generator are the legacy site. They are never
  copied to the current deploy.

## MocidaUI

Edit the signals, canvas and controls in `assets/mikasa.mui`. The build loads
`assets/interface.js` on the home page and guides. It binds document links and
guide search to MocidaUI, draws the wind on WebGPU (Canvas 2D fallback), and
respects reduced motion. The counter and navigation run locally in the browser.

`assets/mocida/` contains the web runtime distributed with the
[Mocida playground](https://github.com/liy77/mocida/tree/fc784b89bb115b3d84a89ed317b8d0c35190ec3d).
To update it, rebuild the playground and copy the runtime JS files and
`mui_web.wasm` together. Keep its `LICENSE.md` and `Rune-MIT.txt` notices.

## Check and preview

Requires Node.js 20+; no packages or accounts are needed.

```sh
node --test site/*.test.mjs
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

1. In the repository's **Settings → Pages**, set the source to **GitHub Actions**.
   This is a one-time setting. The `github-pages` environment must allow `main`.
2. Commit the site sources and push `main`. The
   [Deploy GitHub Pages workflow](../.github/workflows/pages.yml) tests the site,
   builds the public artifact and deploys it without a separate branch.
3. Check the deployment in the Actions tab, then check the public
   [version.txt](https://liy77.github.io/mikasa/version.txt) for the deployed
   commit. To redeploy from `main` without another commit, use **Run workflow**.

The project site stays at [liy77.github.io/mikasa/](https://liy77.github.io/mikasa/).
Edit source under `site/`; the generated artifact is not checked into Git.
