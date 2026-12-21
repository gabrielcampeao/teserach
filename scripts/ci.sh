#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
. scripts/dev-env.sh

REGISTRY=localhost:5050
SHA=$(git rev-parse HEAD)
TAG=${SHA:0:12}
COMMITTED_AT=$(git log -1 --format=%ct)
REPO=gabrielcampeao/teserach
GH=$(command -v gh || command -v gh.exe)

status() {
  "$GH" api --silent "repos/$REPO/statuses/$SHA" \
    -f state="$1" -f context=ci-local -f description="$2" >/dev/null || true
}

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "commit or stash your changes first, CI runs against HEAD" >&2
  exit 1
fi

if ! docker buildx version >/dev/null 2>&1; then
  echo "docker buildx is missing, the Dockerfile cache mounts need BuildKit" >&2
  exit 1
fi

trap 'status failure "failed at: $BASH_COMMAND"' ERR
status pending "running checks"

cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
scripts/check-config.sh
scripts/check-scaling.sh
helm lint deploy/chart deploy/data
helm template teserach deploy/chart >/dev/null
helm template teserach-data deploy/data >/dev/null

for bin in api worker; do
  git archive --format=tar HEAD \
    | docker build --build-arg BIN="$bin" --build-arg SOURCE_DATE_EPOCH="$COMMITTED_AT" -t "$REGISTRY/teserach-$bin:$TAG" -
  created=$(docker image inspect --format '{{.Created}}' "$REGISTRY/teserach-$bin:$TAG")
  if [ "$(date -d "$created" +%s)" != "$COMMITTED_AT" ]; then
    echo "teserach-$bin:$TAG is dated $created instead of its commit time" >&2
    false
  fi
  docker push "$REGISTRY/teserach-$bin:$TAG"
  scripts/image-signing.sh sign "teserach-$bin" "$TAG"
done

scripts/git-mirror.sh publish "$SHA"

status success "checks passed, images $TAG pushed"
echo "images tagged $TAG, Argo CD Image Updater rolls them out"
