# 0018: Grafana was killed during its first start

**Found while:** checking the platform after its first full sync

## Symptom

Grafana restarted four times in its first minutes, and the monitoring application stayed degraded.

## Root cause

The first start creates the Grafana database through a long list of migrations. With a limit of half a CPU that took longer than the liveness probe allowed, so the kubelet stopped the container with exit code 143 while the migrations were still running.

## Fix

The liveness probe waits five minutes before its first check, and the CPU limit is 1.5 cores.

## Regression check

None is automated. The monitoring application must reach Healthy after `scripts/bootstrap.sh` on a new cluster.
