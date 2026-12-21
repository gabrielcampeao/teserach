# 0022: Applications ignored their sync order

**Found while:** installing on a new cluster

## Symptom

The admission policies were created 40 seconds after the database, although they belong to an earlier wave.

## Root cause

A sync wave waits until its resources are healthy, but Argo CD does not assess the health of `Application` resources by default. The root application therefore created every wave at once.

## Fix

`deploy/bootstrap/argocd-values.yaml` adds a health check for `Application`, so each wave waits for the one before it.

## Regression check

None is automated. On a new cluster, the policies must be older than the `teserach-db` cluster.
