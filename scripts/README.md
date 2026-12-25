# Repository scripts

- **Install the SDK:** [`install-sdk.sh`](install-sdk.sh). Start with the
  [root installation guide](../INSTALL.md). The older `install.sh`,
  `install.bat` and `install.py` are legacy and not required.
- **Install agent skills:** [`install-skills.mjs`](install-skills.mjs). See
  the [skills guide](../skills/README.md).
- **Regenerate references:** `generate-cli-reference.mjs` reads help from
  the built `mikasa` and `astra` binaries. `capture-cli-examples.py` runs the
  executable witness catalogue in disposable projects and records outputs,
  exit codes, and artifact sizes/hashes; `render-cli-captures.py` renders the
  real outputs as terminal images. See [the fixture guide](../examples/cli-reference/README.md). `stdlib-reference.mjs --check`
  validates the bilingual library catalogue against the registered modules,
  public raw-service declarations, guide links and examples. Running it
  without flags also validates; it never rewrites the manual descriptions.
- **Publish the website:** push changes to `main`. See the
  [GitHub Pages workflow](../site/README.md) for deployment and verification.
- **Benchmarks and validation:** `benchmarks/`, `bench-*`, `bench_*`
  and `check-*`. Use the command in the relevant documentation page so
  the chosen backend, inputs and measurement method match.
