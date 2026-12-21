# 0001: Ingress ports published on every interface

**Found in:** `1f98453 feat(cluster): three node k3s cluster with a local registry`
**Fixed in:** `21c73d7 fix(cluster): bind ingress ports to loopback`

## Symptom

`docker ps` showed the k3d load balancer as `0.0.0.0:80->80/tcp` and `0.0.0.0:443->443/tcp`. Any machine on the same network could reach the cluster ingress, including Argo CD and Grafana once they were exposed through Traefik.

## Root cause

The `ports` entries in `cluster/k3d.yaml` were written as `80:80` and `443:443`, targeting the load balancer node. Without a host address Docker binds the published port on all interfaces. The Kubernetes API had an explicit `hostIP: 127.0.0.1`, so the gap was easy to miss in review: one listener was private and the other two were not.

## Fix

Prefix both entries with the loopback address: `127.0.0.1:80:80` and `127.0.0.1:443:443`, then recreate the cluster.

## Regression check

`scripts/check-config.sh` reads every published port in `cluster/k3d.yaml` and fails unless it starts with `127.0.0.1:`. It also fails when the API listener loses its `hostIP`. The script runs as part of `scripts/ci.sh`, so a commit that reopens the ports never gets a green `ci-local` status and never produces images for Argo CD to deploy.

## Lesson

Treat every listener as public until a check proves otherwise. Reviewing the one line that looks risky is not enough when its neighbours share the same failure mode.
