#!/usr/bin/env bash
set -euo pipefail

docker rm -f teserach-git >/dev/null 2>&1 || true
k3d cluster delete teserach
