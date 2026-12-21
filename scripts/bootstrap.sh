#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

ARGOCD_CHART_VERSION=10.20.12

kubectl config use-context k3d-teserach >/dev/null

random_secret() {
  head -c 32 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | head -c 32
}

ensure_secret() {
  local namespace=$1 name=$2
  shift 2
  kubectl create namespace "$namespace" --dry-run=client -o yaml | kubectl apply -f - >/dev/null
  if ! kubectl -n "$namespace" get secret "$name" >/dev/null 2>&1; then
    kubectl -n "$namespace" create secret generic "$name" "$@" >/dev/null
    echo "created secret $namespace/$name"
  fi
}

helm repo add argo https://argoproj.github.io/argo-helm >/dev/null 2>&1 || true
helm repo update argo >/dev/null
helm upgrade --install argocd argo/argo-cd \
  --version "$ARGOCD_CHART_VERSION" \
  --namespace argocd --create-namespace \
  --values deploy/bootstrap/argocd-values.yaml \
  --wait --timeout 10m

ensure_secret teserach teserach-redis --from-literal=password="$(random_secret)"
ensure_secret teserach teserach-admin \
  --from-literal=token="$(random_secret)" \
  --from-literal=order-token-secret="$(random_secret)$(random_secret)"
ensure_secret monitoring grafana-admin --from-literal=user=admin --from-literal=password="$(random_secret)"

kubectl apply -f deploy/argocd/root.yaml
echo "Argo CD now syncs deploy/argocd/apps from the local git mirror"
