# 0008: API metrics were never scraped and were public

**Found in:** code review of the chart and the router

## Symptom

The HTTP, hold and order panels in Grafana stayed empty. At the same time `https://teserach.localhost/metrics` answered anyone, exposing order volumes and latencies.

## Root cause

The chart declared a `metrics` port 9090, and the ServiceMonitor and NetworkPolicy targeted it. The binary only listened on 8080 and served `/metrics` on the public router, which the Ingress exposed in full.

## Fix

The API now serves `/metrics` on a second listener, `METRICS_ADDR`, which defaults to `0.0.0.0:9090`. The route is gone from the public router. Only the monitoring namespace can reach 9090, and the Ingress only knows 8080.

## Regression check

`metrics_stay_off_the_public_listener` expects 404 for `/metrics` on the public listener and real counters on the metrics listener.
