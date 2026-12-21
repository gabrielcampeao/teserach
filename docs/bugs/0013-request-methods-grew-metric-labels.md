# 0013: Arbitrary request methods grew the metrics registry

**Found in:** code review of the request middleware

## Symptom

A client sending requests with made up methods such as `PROBE1` or `PROBE2` added a new counter for each method. Memory grew until the pod hit its limit.

## Root cause

The middleware used the raw method as a label value, and the registry never removes entries.

## Fix

Methods map to `GET`, `POST`, `HEAD` or `other` before labelling.

## Regression check

`metrics_stay_off_the_public_listener` sends five invented methods and expects only `method="other"` in the output.
