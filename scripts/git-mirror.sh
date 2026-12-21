#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

base="${TESERACH_GIT_DIR:-$HOME/.local/share/teserach/git}"
bare="$base/teserach.git"

start() {
  [ -d "$bare" ] || git init --quiet --bare --initial-branch=main "$bare"
  if [ -n "$(docker ps -aq --filter name='^teserach-git$')" ]; then
    docker start teserach-git >/dev/null
    return
  fi
  docker build --quiet -t teserach-git:local cluster/git >/dev/null
  docker run -d --name teserach-git --restart unless-stopped \
    --network k3d-teserach --ip 172.28.255.10 \
    --read-only --cap-drop ALL --security-opt no-new-privileges \
    -v "$base:/srv/git:ro" teserach-git:local >/dev/null
}

case "${1:-}" in
  start) start ;;
  publish) start && git push --quiet "$bare" "${2:-HEAD}:refs/heads/main" ;;
  published) git --git-dir="$bare" rev-parse --verify --quiet refs/heads/main ;;
  *) echo "usage: $0 start | publish [commit] | published" >&2 && exit 1 ;;
esac
