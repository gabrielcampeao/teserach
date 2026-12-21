# 0023: Syncs undid the autoscaler

**Found while:** watching the autoscaler during the k6 run

## Symptom

The API scaled from 2 to 6 replicas under load, dropped back to 2 less than a minute later, and then scaled up again.

## Root cause

The Deployment set `replicas: 2`. Argo CD treated the scaled Deployment as drift and its self heal restored the original count.

## Fix

The API Deployment no longer sets `replicas`. The autoscaler owns that number, with a minimum of 2.

## Regression check

`scripts/check-scaling.sh` renders the chart and fails if the API Deployment sets `replicas`.
