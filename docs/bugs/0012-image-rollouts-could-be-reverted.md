# 0012: Automatic image rollouts could be reverted

**Found in:** code review of the GitOps setup

## Symptom

After Image Updater moved the service to a new image, the root application's self heal could reset the image parameters to the tag in git. The Kyverno image policy then rejected that tag.

## Root cause

Image Updater writes the tag into the live `teserach` Application. That Application is itself managed from git by the root application, which had no `ignoreDifferences` for those parameters. The chart default was also a tag that never existed.

## Fix

The root application ignores `/spec/source/helm/parameters` on the `teserach` Application and syncs with `RespectIgnoreDifferences`. The chart default is a real commit tag that the pipeline published.

## Regression check

After a pipeline run, the live image tag on the `teserach` Application has to survive a forced sync of `root`. The [release checklist](../checklist.md) covers this.
