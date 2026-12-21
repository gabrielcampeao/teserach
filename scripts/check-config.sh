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
grep -qE '^subnet: [0-9.]+/[0-9]+$' cluster/k3d.yaml || fail "cluster/k3d.yaml needs a fixed subnet, see bug 0015"

if grep -rn --include='*.yaml' -E '^\s*image: [^!]*:latest' deploy; then
  fail "images under deploy must use pinned tags"
fi

CREDENTIAL='^\s*-?\s*["'"'"']?(?:(?i:[a-z0-9_]*(?:password|passwd|token|api_?key|secret_?key|client_?secret|private_?key))|secret|SECRET|[A-Za-z0-9_]+_(?:SECRET|secret))["'"'"']?\s*:\s*(?!["'"'"']?\{\{|\$\(|["'"'"']{2}|[|>])["'"'"']?[^\s"'"'"']{8,}'

credentials_in() {
  grep -rnP --include='*.yaml' "$CREDENTIAL" "$1"
}

leaks=$(credentials_in scripts/testdata/check-config/leaks | wc -l)
[ "$leaks" -eq 6 ] || fail "the credential check found $leaks of 6 planted credentials"
if credentials_in scripts/testdata/check-config/clean; then
  fail "the credential check flags references that hold no secret"
fi

if credentials_in deploy; then
  fail "a literal credential appears under deploy"
fi

exit $failed
