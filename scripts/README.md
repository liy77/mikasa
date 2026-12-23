# Repository scripts

- **Install the SDK:** [`install-sdk.sh`](install-sdk.sh). Start with the
  [root installation guide](../INSTALL.md). The older `install.sh`,
  `install.bat` and `install.py` are legacy and not required.
- **Install agent skills:** [`install-skills.mjs`](install-skills.mjs). See
  the [skills guide](../skills/README.md).
- **Regenerate references:** `generate-cli-reference.mjs` reads help from
  the built `mikasa` and `astra` binaries; `stdlib-reference.mjs` reads
  declarations from source. Both support `--check`.
- **Publish the website:** [`publish-pages.sh`](publish-pages.sh). Follow
  the [site workflow](../site/README.md) from the already-pushed commit.
- **Benchmarks and validation:** `benchmarks/`, `bench-*`, `bench_*`
  and `check-*`. Use the command in the relevant documentation page so
  the chosen backend, inputs and measurement method match.
