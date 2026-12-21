#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dest="${TOOLS_DIR:-/usr/local/bin}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

while read -r name version url sha member; do
  [[ -z "$name" ]] && continue
  if [[ -x "$dest/$name" ]] && grep -q "$version" <("$dest/$name" version 2>/dev/null || "$dest/$name" --version 2>/dev/null || true); then
    echo "$name $version already installed"
    continue
  fi
  file="$work/$(basename "$url")"
  curl -fsSL -o "$file" "$url"
  echo "$sha  $file" | sha256sum -c --quiet
  if [[ "$member" == "bin" ]]; then
    install -m 0755 "$file" "$dest/$name"
  else
    tar -xzf "$file" -C "$work" "$member"
    install -m 0755 "$work/$member" "$dest/$name"
  fi
  echo "$name $version installed"
done < "$root/tools.lock"
