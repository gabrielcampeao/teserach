#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if k3d cluster list teserach >/dev/null 2>&1; then
  k3d cluster start teserach || echo "k3d reported a start problem, checking the nodes directly" >&2
else
  k3d cluster create --config "$root/cluster/k3d.yaml"
fi

"$root/scripts/git-mirror.sh" start
kubectl config use-context k3d-teserach >/dev/null
kubectl wait --for=condition=Ready nodes --all --timeout=180s
kubectl get nodes -o wide
