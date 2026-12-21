# 0010: Connection pools could exceed the PostgreSQL limit

**Found in:** code review of the chart

## Symptom

Once the HPA reached six API replicas and a rollout added a surge pod, new database connections could fail with `too many clients`.

## Root cause

Every process used a default pool of 20 connections: seven API pods, three worker pods and the migration job added up to about 190. That was too close to `max_connections = 200` once the CloudNativePG reserved connections were counted.

## Fix

Pool sizes are explicit in the chart: 10 per API pod, 5 per worker and 2 per job. The worst case during a rollout is now 7 × 10 + 3 × 5 + 2 + 2 = 89 connections.

## Regression check

`helm template` renders `DATABASE_POOL_SIZE` for every workload, and the worker reads it instead of a hard coded value. The arithmetic above lives in this entry so the next change to replica counts can redo it.
