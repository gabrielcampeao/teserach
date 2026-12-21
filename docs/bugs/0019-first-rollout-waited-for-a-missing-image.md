# 0019: The first rollout waited for an image that did not exist

**Found while:** installing on a new cluster with an empty registry

## Symptom

The migration Job stayed in `ImagePullBackOff`, and the API and the worker were never created.

## Root cause

A new cluster starts with an empty registry, so the default tag in the chart was gone. Image Updater set the new tag for the API, but it only updates images it can see running, and the worker had never run. The sync that was already in progress also kept its original parameters.

## Fix

The first attempt relied on `forceUpdate` in Image Updater and `refresh` in the sync retries. The bug came back on the next new cluster, because the first sync had already started with the old tag and its migration Job never finished.

`scripts/bootstrap.sh` now creates the teserach Application with the tag that the pipeline last published, before anything can sync it. It stops with a clear message if that tag is missing from the registry.

## Regression check

None is automated. On a new cluster, the first `teserach-migrate` Job must use the published tag.
