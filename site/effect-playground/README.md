# Effect lab WebAssembly engine

The editor imports the shared implementation from std/native_effect.rs. No
JavaScript reimplementation of EffectResult, EffectPlan, EffectPair, RetryPolicy or Deadline exists.
The tiny WASM adapter exposes their scalar operations to the browser; clock
readings are supplied by performance.now() to the same clock arithmetic
that native calls use with Instant. The UI generates Mikasa examples rather
than compiling arbitrary user code. Pure scalar plans (including sync/try_sync and all_pure) run in WASM; deferred error/defect constructors use the same core. Sleep and timeout run actual Web timers; promise and try_promise settle real browser Promises. Browser settlement is mapped to the same WASM Effect constructors. The collection, all, and ensuring demos share std/native_effect_collections.rs with the Rust backend, with run restricted to pure plans. Retry and retry_within schedule real abortable delays using the browser clock and WASM policy decisions. The example temperatures are local inputs. Real abortable timers power the bounded worker pool, first-success races and retry timeline. The native race methods leave handles with the caller. The demos explicitly cancel unfinished work.

The method catalog supplies one selectable example for every public @effect method (126 methods, two cleanup shortcuts and two additional scenarios). The test audits declarations in std/native_effect.mika and confirms each example calls its selected method. Browser state icons and sound are presentation only: fatal means a real nonzero defect, timeout means an observed browser timer race, and cancellation produces no fake EffectResult. Audio assets are existing CC0 UI SFX; see site/assets/effect-sounds-LICENSE.txt.

Rebuild from repository root:

    rustup target add wasm32-unknown-unknown
    cargo build --locked --offline --release --target wasm32-unknown-unknown --manifest-path site/effect-playground/Cargo.toml
    cp site/effect-playground/target/wasm32-unknown-unknown/release/mikasa_effect_playground.wasm site/assets/effect-playground.wasm
    node --test site/effect-playground.test.mjs

If using a custom CARGO_TARGET_DIR, copy the binary from that directory.
The standalone crate has no dependencies; the committed WASM allows Pages
builds without a Rust toolchain or network access. Tests instantiate the
actual WASM, validate outcomes and preserve the native policy semantics.

The Effect TS tab loads the bundled effect@4.2.2 only on demand. Run npm ci, npm test and npm run build inside examples/native/effect_ts to check coverage and regenerate site/assets/effect-interop.js. The bundle is separate from the native WASM engine. Its 42 examples collectively reference all runtime exports of the Effect namespace. The browser uses local code and assets. The running capsule completes one centered, linear revolution in 920 ms unless reduced motion is enabled.
