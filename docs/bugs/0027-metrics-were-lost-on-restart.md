# 0027: Metrics were lost on restart

**Found while:** opening the dashboard after a cluster restart

## Symptom

Every panel showed "No data" for the load tests that ran before the restart.

## Root cause

Prometheus had no persistent volume, so its data disappeared with the pod.

## Fix

Prometheus now stores its data on a 4Gi volume and keeps two days or 3 GB, whichever comes first.

## Regression check

None is automated. Metrics recorded before the Prometheus pod is deleted must still be there afterwards.
