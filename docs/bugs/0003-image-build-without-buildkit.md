# 0003: Image build failed after every test had passed

**Found while:** running `scripts/ci.sh` on a fresh WSL Ubuntu with the distribution `docker.io` package
**Fixed in:** `bd96f0f ci: fail fast when BuildKit is missing`

## Symptom

The pipeline spent several minutes on formatting, clippy and the full test suite, then stopped at the first image:

```
the --mount option requires BuildKit
```

The `ci-local` status went to failure and no image was pushed, so the cluster was never touched. The gate worked, but the failure arrived late and the message did not say what to install.

## Root cause

The Dockerfile uses `RUN --mount=type=cache` to keep the cargo registry and target directory between builds. Cache mounts exist only in BuildKit. Ubuntu's `docker.io` package does not pull in `docker-buildx`, and without the buildx plugin `docker build` falls back to the legacy builder.

## Fix

Install `docker-buildx`, and make `scripts/ci.sh` check for it before any other step.

## Regression check

`scripts/ci.sh` now exits in under a second with `docker buildx is missing, the Dockerfile cache mounts need BuildKit` when the plugin is absent, before it posts a pending status or runs a single test.

## Lesson

Check the toolchain before the expensive work, and phrase the failure as the action that fixes it.
