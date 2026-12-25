# Real Node-API fixture

This example is a **real compiled native addon** for Node.js and Bun. It uses
the official Node-API C headers (API version 3) and exports:

- `add(a, b)`: exact checked signed 32-bit addition.
- `increment(delta)`: updates state belonging to the loaded module.
- `current()` and `reset()`: read/reset that state.
- `abiVersion`: the addon target API version.

Invalid types, range and arity throw JS errors. A rejected increment does not
modify its state. The addon uses callback data and an environment cleanup hook,
not a global counter or mock. The host's Node-API implementations provide every
`napi_*` function. It does not create a Node-API runtime in the Mikasa process.

## Build and verify

Use an installed Node or Bun runtime, the official Node-API headers and a C
compiler. On Windows, use a Visual Studio Developer Command Prompt and the
matching Node x64/ARM64 SDK's `node.lib`. The test discovers common installed
SDK paths or accepts explicit paths; it never downloads an SDK or installs
dependencies. On Windows a standard loader hook binds the delay-loaded
`node.exe` import library to the actual Node/Bun process image.

```sh
node scripts/check-node-api-addon.mjs --required --out path/to/addon
```

Additional arguments: `--include PATH` for headers, `--node-lib FILE` for the
Windows import library, `--cc PATH` for a native compiler, `--runtime PATH`
(repeat for each runtime). Without `--required`, absent build prerequisites are
reported explicitly as skips. An explicit `--out` retains the compiled addon;
otherwise a unique temporary build directory is removed after verification.

The equivalent direct test is:

```sh
node examples/interop/node_api_fixture_smoke.cjs /path/to/mikasa_fixture.node
bun examples/interop/node_api_fixture_smoke.cjs /path/to/mikasa_fixture.node
```

The `.node` file is target-specific and must be compiled for the runtime's
OS and architecture. Native addons execute trusted machine code with the
runtime's permissions. Only load addons you trust; this example is not an
OS sandbox and does not implement Node-API itself in Astra.
