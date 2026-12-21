#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

chart="${1:-deploy/chart}"
fixed=$(helm template teserach "$chart" | awk '
  /^---/ { kind = ""; name = "" }
  /^kind:/ { kind = $2 }
  /^  name:/ && name == "" { name = $2 }
  /^  replicas:/ && kind == "Deployment" { print name }')

if grep -qx teserach-api <<<"$fixed"; then
  echo "teserach-api sets replicas, so every sync would undo the autoscaler" >&2
  exit 1
fi
