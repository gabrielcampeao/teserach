# 0015: The control plane died after a cluster restart

**Found while:** starting the cluster again after the WSL virtual machine had stopped

## Symptom

`kubectl` answered `Unable to connect to the server: EOF`. Docker showed the server node as up, but no k3s process was running inside it. Its log repeated `connection to the server 127.0.0.1:6443 was refused`.

## Root cause

Docker hands out addresses in start order, so the server node came back with a different IP. The last line before the process ended was `NodeIPs changed for the node`, new `172.20.0.4`, old `172.20.0.3`. The kube proxy component exits when the node address changes, and k3s runs it in the same process. The k3d entrypoint was still waiting in its uncordon loop, so the container never exited and Docker never restarted it.

## Fix

`cluster/k3d.yaml` sets a fixed `subnet`, which makes k3d pin the address of the server node. `scripts/cluster-up.sh` judges a restart by the state of the nodes, because k3d can time out waiting for its load balancer while the cluster is healthy.

Agent addresses are not pinned. An agent whose address changes exits, and Docker restarts it without help.

## Regression check

`scripts/check-config.sh` fails when `cluster/k3d.yaml` has no subnet. When the fix landed, the cluster went through two stop and start cycles. The server kept `172.28.0.3` and all three nodes returned to Ready both times.
