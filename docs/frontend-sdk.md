# Paired frontend SDK (opt-in)

A full Mikasa compiler process includes the parser, runtime, GPU, network,
WASM and other libraries. Loading those components is unnecessary for `jq`,
`grep`/`rg`, `awk`, `fd` and `du`. The paired SDK's lightweight `mikasa`
executable runs the same `mikasa-tools` crate used by the full compiler and
Astra; it never launches the core for an explicit host tool. Other invocations
forward the original arguments, working directory, environment and streams
to a pinned compiler executable in the same directory. Unix uses process
replacement (`exec`); Windows waits and preserves the child exit status.

Build a complete opt-in package from a checkout with initialized submodules:

```sh
python3 scripts/build-frontend-sdk.py --out dist/mikasa-frontend-sdk \
    --archive dist/mikasa-frontend-sdk.tar.gz --with-lsp
./dist/mikasa-frontend-sdk/bin/mikasa --version
./dist/mikasa-frontend-sdk/bin/mikasa grep -F WARN messages.txt
./dist/mikasa-frontend-sdk/bin/mikasa run examples/mikasa/astra-hello.mika
```

On Windows use `--archive dist/mikasa-frontend-sdk.zip` and the `.exe` in the
package. The script builds the real release compiler, Astra and frontend,
checks copied executable SHA-256s and stages the complete package before
publishing the output directory. `sdk.json` records the revision, target,
version-pinned core filename and all executable hashes. Keep `bin/` together;
do not rename or move the pinned core independently. The package can be
extracted and its `bin` directory added to PATH just like the regular SDK.

This is an opt-in deployment route while paired release and updater integration
are evaluated. The existing standalone `cargo build --release --bin mikasa`
artifact, single-file release downloads, and legacy installer remain unchanged.
In the paired SDK, `mikasa update` explicitly refuses to overwrite only the
pinned core; install a complete newly built/extracted package instead. This
prevents a frontend/core version mismatch. No external process is launched
for direct host tools, even when the compiler executable is absent.
