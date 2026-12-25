# Effect lab WebAssembly engine

The editor imports the shared implementation from std/native_effect.rs. No
JavaScript reimplementation of EffectResult, EffectPlan, EffectPair, RetryPolicy or Deadline exists.
The tiny WASM adapter exposes their scalar operations to the browser; clock
readings are supplied by performance.now() to the same clock arithmetic
that native calls use with Instant. The UI generates Mikasa examples rather
than compiling arbitrary user code. Pure scalar plans (including sync/trySync and allPure) run in WASM; deferred error/defect constructors use the same core. Native-only task, sleep, collection, timeout, retry and cleanup-plan examples supply copyable programs and explicitly show the native run command; they do not fabricate browser results.

Rebuild from repository root:

    rustup target add wasm32-unknown-unknown
    cargo build --locked --offline --release --target wasm32-unknown-unknown --manifest-path site/effect-playground/Cargo.toml
    cp site/effect-playground/target/wasm32-unknown-unknown/release/mikasa_effect_playground.wasm site/assets/effect-playground.wasm
    node --test site/effect-playground.test.mjs

If using a custom CARGO_TARGET_DIR, copy the binary from that directory.
The standalone crate has no dependencies; the committed WASM allows Pages
builds without a Rust toolchain or network access. Tests instantiate the
actual WASM, validate outcomes and preserve the native policy semantics.
