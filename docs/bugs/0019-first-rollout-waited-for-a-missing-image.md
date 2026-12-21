# 0019: The first rollout waited for an image that did not exist

**Found while:** installing on a new cluster with an empty registry

## Symptom

The migration Job stayed in `ImagePullBackOff`, and the API and the worker were never created.

## Root cause

A new cluster starts with an empty registry, so the default tag in the chart was gone. Image Updater set the new tag for the API, but it only updates images it can see running, and the worker had never run. The sync that was already in progress also kept its original parameters.

## Fix

The updater uses `forceUpdate`, so it sets both images before either one runs. Sync retries use `refresh`.

## Regression check

None is automated. Both image parameters must appear on the teserach Application after `scripts/bootstrap.sh`.
