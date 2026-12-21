#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

ARGOCD_CHART_VERSION=10.20.12
REPO=gabrielcampeao/tessera
KEY_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/tessera"
KEY="$KEY_DIR/argocd_deploy_key"
GH=$(command -v gh || command -v gh.exe)

kubectl config use-context k3d-tessera >/dev/null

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

if [ ! -f "$KEY" ]; then
  mkdir -p "$KEY_DIR"
  chmod 700 "$KEY_DIR"
  ssh-keygen -t ed25519 -N "" -C "argocd@tessera" -f "$KEY" >/dev/null
  public_key="$KEY.pub"
  case "$GH" in
    *.exe) cp "$KEY.pub" ./argocd_deploy_key.pub && public_key=argocd_deploy_key.pub ;;
  esac
  "$GH" repo deploy-key add "$public_key" --repo "$REPO" --title "argocd local cluster"
  rm -f ./argocd_deploy_key.pub
  echo "registered a read only deploy key"
fi

helm repo add argo https://argoproj.github.io/argo-helm >/dev/null 2>&1 || true
helm repo update argo >/dev/null
helm upgrade --install argocd argo/argo-cd \
  --version "$ARGOCD_CHART_VERSION" \
  --namespace argocd --create-namespace \
  --values deploy/bootstrap/argocd-values.yaml \
  --wait --timeout 10m

kubectl -n argocd create secret generic tessera-repo \
  --from-literal=type=git \
  --from-literal=url="git@github.com:$REPO.git" \
  --from-file=sshPrivateKey="$KEY" \
  --dry-run=client -o yaml \
  | kubectl label --local -f - argocd.argoproj.io/secret-type=repository -o yaml \
  | kubectl apply -f - >/dev/null

ensure_secret tessera tessera-redis --from-literal=password="$(random_secret)"
ensure_secret tessera tessera-admin \
  --from-literal=token="$(random_secret)" \
  --from-literal=order-token-secret="$(random_secret)$(random_secret)"
ensure_secret monitoring grafana-admin --from-literal=user=admin --from-literal=password="$(random_secret)"

kubectl apply -f deploy/argocd/root.yaml
echo "Argo CD now syncs deploy/argocd/apps from main"
