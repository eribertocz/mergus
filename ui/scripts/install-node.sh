#!/usr/bin/env bash
# Installs the Node of `ui/.node-version` on a Linux runner of GitHub Actions, for the steps that
# follow. It is the binary that the npm registry holds, whose integrity npm checks, so a build
# depends on one registry (MG-REQ-1437).
set -euo pipefail

version="$(cat "$(dirname "$0")/../.node-version")"
case "$(uname -m)" in
  x86_64) platform=linux-x64 ;;
  aarch64) platform=linux-arm64 ;;
  *)
    echo "no Node for $(uname -m)" >&2
    exit 1
    ;;
esac
folder="$RUNNER_TEMP/node"
npm install --prefix "$folder" --ignore-scripts --no-audit --no-fund --no-save \
  --registry https://registry.npmjs.org/ "node-$platform@$version"
bin="$folder/node_modules/node-$platform/bin"
"$bin/node" --version | grep -Fx "v$version"
echo "$bin" >> "$GITHUB_PATH"
