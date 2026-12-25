#!/bin/sh
# Runtime entry point only: no installer logic or Cargo subprocesses.
set -eu
cd -- "$(dirname -- "$0")"
export MIKASA_PATH="$PWD/payload"
if [ -z "${MUI_DEV_BIN:-}" ] && [ -x "$PWD/renderer/mui-dev" ]; then
    export MUI_DEV_BIN="$PWD/renderer/mui-dev"
fi
exec "$MIKASA_PATH/bin/astra" native-services "$PWD/installer.mika" --timeout-seconds 3600
