# 0025: Cached images were never rolled out

**Found while:** waiting for the first automatic rollout to a running service

## Symptom

The pipeline published a new tag, but the cluster kept the previous one.

## Root cause

Image Updater picks the image with the latest creation date. When a commit does not change the compiled code, the Docker cache returns an image with its original date, so the new tag does not look newer. A commit that reverts code would have been ignored for the same reason.

## Fix

`scripts/ci.sh` passes the commit time as `SOURCE_DATE_EPOCH`, so every image is dated by its commit.

## Regression check

`scripts/ci.sh` compares the creation date of each image with the commit time and stops before publishing if they differ.
