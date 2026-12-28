# Mikasa documentation site

The public site lives at [liy77.github.io/mikasa/](https://liy77.github.io/mikasa/).
The Web document renderer compiles the whole site, including the guides.
Head metadata lives in HTML. Readable semantic HTML is emitted from the
MocidaUI tree before the browser loads the interactive modules.

- `views/Home.mui` is the product home. `views/Guide.mui` defines the guide
  layout. The importer reads the localized rich text and generated API data
  from `docs/`. Each route publishes a complete `*.page.mui` sibling.
- `document/` uses the MocidaUI document compiler. Its WebAssembly build
  uses Mikasa's own mui-syntax parser and checks every component at build time.
- `assets/` holds the shared visual system and Mikasa branding.
- `out/` and the adjacent Python generator are the legacy site. They are never
  copied to the current deploy.

## MocidaUI

Edit the signals, canvas and controls in `assets/mikasa.mui`. The build loads
`assets/interface.js` on the home page and guides. It binds document links and
guide search to MocidaUI, draws the wind on WebGPU (Canvas 2D fallback), and
respects reduced motion. The counter and navigation run locally in the browser.

`assets/mocida/` contains the web runtime distributed with the
[Mocida playground](https://github.com/liy77/mocida/tree/75667c0eb2bd8adf732cff8b44ddb61561cddff1).
To update it, rebuild the playground and copy the runtime JS files and
`mui_web.wasm` together. Keep its `LICENSE.md` and `Rune-MIT.txt` notices.

The dove is built in Blender with `model/dove.py`. Its mesh and animation
shader (`assets/flight.bin`, `assets/dove.js`) run in a depth-tested layer on
the MocidaUI Canvas. The WebP still and 36-frame atlas preserve the same motion
without WebGPU. The Blender project is optional for building the site.

## Check and preview

Requires Node.js 20+ and Python 3.10+ on PATH. Set PYTHON to select an interpreter.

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
`rust`, `javascript`, `typescript`, `shell`, `toml`, `json`, or `text`. The build adds syntax color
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

## Social cards

The Pages build uses the checked-in 1200 × 630 PNG files. To regenerate them,
build the site once, make `playwright-core` available to Node and set
`MIKASA_BROWSER_BIN` to a Chromium executable. Run
`node site/generate-social-previews.cjs site/dist` and rebuild to refresh the
image URLs. The artwork reuses the compiled Mikasa bird, the landing page's
flight lines and the local Geist and Geist Mono fonts. Both fonts use the
SIL Open Font License in `assets/geist-LICENSE.txt`.
