#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
failed=0

fail() {
  echo "config check failed: $1" >&2
  failed=1
}

while read -r port; do
  case "$port" in
    127.0.0.1:*) ;;
    *) fail "cluster/k3d.yaml publishes $port on every interface, bind it to 127.0.0.1" ;;
  esac
done < <(grep -E '^\s+- port:' cluster/k3d.yaml | awk '{print $3}')

grep -q 'hostIP: "\?127.0.0.1' cluster/k3d.yaml || fail "the Kubernetes API must listen on 127.0.0.1"

if grep -rn --include='*.yaml' -E '^\s*image: [^!]*:latest' deploy; then
  fail "images under deploy must use pinned tags"
fi

if grep -rn --include='*.yaml' -iE '(password|token|secret): +[A-Za-z0-9+/]{8,}' deploy | grep -v -E 'secretKeyRef|existingSecret|secretName|passwordKey|userKey'; then
  fail "a literal credential appears under deploy"
fi

exit $failed
