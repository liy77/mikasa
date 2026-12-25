# Image playground engine

The website editor uses `std/native_image.rs` directly in WebAssembly instead
of implementing approximate image filters with browser CSS. The tiny exported
adapter stages checked byte arrays and invokes the same bounded image registry
as the native and Rust Mikasa backends. The browser owns file selection and
downloads; it does not attempt to access an arbitrary host filesystem path.

Rebuild after any native image changes:

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --release --target wasm32-unknown-unknown --manifest-path site/image-playground/Cargo.toml
cp site/image-playground/target/wasm32-unknown-unknown/release/mikasa_image_playground.wasm site/assets/image-playground.wasm
node --test site/image-playground.test.mjs
```

The compiled WebAssembly is committed like the existing MocidaUI browser
runtime so the static Pages build does not need Rust or network access. The
standalone Cargo lockfile pins the codec dependencies. Tests verify the actual
WASM output pixels, signatures and decoded dimensions, and prevent the editor
from drifting away from the public Image class method list. The app runs only
on the image guide; uploads stay local in the browser.
