#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

published=$(scripts/git-mirror.sh published)
TAG=${1:-${published:0:12}}
IMAGE="teserach-registry:5000/teserach-api:$TAG"
UNSIGNED=teserach-api:000000000000

printf 'FROM scratch\nLABEL purpose=policy-probe\n' \
  | docker build --quiet --build-arg SOURCE_DATE_EPOCH=0 -t "localhost:5050/$UNSIGNED" - >/dev/null
docker push --quiet "localhost:5050/$UNSIGNED" >/dev/null
failed=0

pod() {
  local image=$1 non_root=$2 limits=$3
  cat <<YAML
apiVersion: v1
kind: Pod
metadata:
  name: policy-probe
  namespace: teserach
  labels:
    cnpg.io/cluster: teserach-db
spec:
  containers:
    - name: probe
      image: $image
      resources: $limits
      securityContext:
        runAsNonRoot: $non_root
        allowPrivilegeEscalation: false
        capabilities:
          drop: ["ALL"]
YAML
}

LIMITS='{ limits: { cpu: 100m, memory: 32Mi } }'

expect() {
  local outcome=$1 name=$2 message=$3 output
  if output=$(kubectl apply --dry-run=server -f - 2>&1); then
    actual=admitted
  else
    actual=denied
  fi
  if [ "$actual" = "$outcome" ] && { [ "$outcome" = admitted ] || grep -q "$message" <<<"$output"; }; then
    echo "ok: $name was $actual"
  else
    echo "FAILED: $name was $actual, expected $outcome: $output" >&2
    failed=1
  fi
}

expect admitted "a compliant pod" "" < <(pod "$IMAGE" true "$LIMITS")
expect denied "an image outside the allowlist" "commit tagged images" < <(pod "nginx:1.29" true "$LIMITS")
expect denied "a latest tag" "commit tagged images" < <(pod "teserach-registry:5000/teserach-api:latest" true "$LIMITS")
expect denied "a root container" "non root" < <(pod "$IMAGE" false "$LIMITS")
expect denied "a container without limits" "memory limits" < <(pod "$IMAGE" true "{}")
expect denied "an unsigned image" "must be signed" < <(pod "teserach-registry:5000/$UNSIGNED" true "$LIMITS")

exit $failed
