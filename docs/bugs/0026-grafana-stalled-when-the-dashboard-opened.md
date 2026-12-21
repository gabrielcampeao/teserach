# 0026: Grafana stalled when the dashboard opened

**Found while:** taking a screenshot of the dashboard

## Symptom

Opening the dashboard timed out after 30 seconds, and the Grafana pod failed its readiness probe.

## Root cause

The container sat at its 384Mi memory limit, and the kernel had to reclaim memory almost 1.8 million times, mostly to read the same files again. CPU throttling was negligible. The readiness probe also allowed only one second for an answer.

## Fix

The memory limit is 768Mi and the readiness probe allows five seconds.

## Regression check

None is automated. The dashboard must load while the pod stays ready.
