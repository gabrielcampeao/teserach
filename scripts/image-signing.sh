#!/usr/bin/env bash
set -euo pipefail

registry=localhost:5050
dir="${XDG_CONFIG_HOME:-$HOME/.config}/teserach"
accept='application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json'

ensure_key() {
  [ -f "$dir/cosign.key" ] && return
  mkdir -p "$dir"
  chmod 700 "$dir"
  (
    umask 077
    cd "$dir"
    head -c 32 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' >cosign.password
    COSIGN_PASSWORD=$(cat cosign.password) cosign generate-key-pair >&2
  )
}

digest_of() {
  curl -fsSI -H "Accept: $accept" "http://$registry/v2/$1/manifests/$2" \
    | tr -d '\r' | awk 'tolower($1) == "docker-content-digest:" { print $2 }'
}

ensure_key

case "${1:-}" in
  sign)
    COSIGN_PASSWORD=$(cat "$dir/cosign.password") cosign sign --yes --key "$dir/cosign.key" \
      --tlog-upload=false --use-signing-config=false --new-bundle-format=false \
      --allow-http-registry "$registry/$2@$(digest_of "$2" "$3")"
    ;;
  public-key) echo "$dir/cosign.pub" ;;
  *) echo "usage: $0 sign <name> <tag> | public-key" >&2 && exit 1 ;;
esac
