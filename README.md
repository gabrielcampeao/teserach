# Teserach

Teserach is a seat reservation service written in Rust. You pick seats for an event, hold them for five minutes, confirm the order and get your tickets. It runs on a three node k3s cluster on a single machine, together with PostgreSQL, Redis, monitoring and its own delivery pipeline.

I built it to work through the parts of a booking system that break under pressure: two people clicking the same seat, a client that retries a payment, a worker that dies halfway through a job.

![Seat map with sold and held seats](docs/screenshots/booking.png)

## How it works

![Architecture](docs/architecture.svg)

**One seat, one buyer.** Every routine that locks seats does it in id order with `SELECT ... FOR UPDATE`, so overlapping requests wait for each other instead of deadlocking. A partial unique index allows a single active hold per seat, even if the application code gets it wrong.

**Safe retries.** `POST /v1/orders` requires an `Idempotency-Key`. The key is stored in the same transaction as the order, and a repeated request gets the original response. Reusing a key with a different body returns 422. If the database is down, the API answers 503 with `Retry-After` and stores nothing, so the client can try again with the same key.

**Events that match the data.** An order and its event are written in one transaction through an outbox table. The worker publishes the event to Redis Streams, and the consumer discards duplicates before it issues tickets. Messages that keep failing move to a dead letter stream.

**No leader.** Workers share the load with `SKIP LOCKED` and consumer groups, so any replica can disappear.

## Measured results

These numbers come from k6 with 60 virtual users competing for 120 seats for almost three minutes. The load generator, the cluster and the databases shared one desktop with a Ryzen 7 5700X3D, 16 GB of RAM and an NVMe drive, with 10 GB of memory assigned to WSL2.

| Scenario | Requests | p95 | Failed requests | Seats sold twice |
|---|---|---|---|---|
| Steady load | 313,100 | 84 ms | 0 | 0 |
| New version rolled out during the run | 287,213 | 89 ms | 0 | 0 |
| One API pod and one worker pod killed during the run | 289,154 | 89 ms | 0 | 0 |

Most of those requests are holds that lose the race and get a 409, which is the point of the test. All 120 seats were sold in every run, with 120 tickets issued. The autoscaler took the API from 2 to 6 replicas.

![Grafana dashboard during the load tests](docs/screenshots/grafana.png)

## Delivery

`scripts/ci.sh` runs the whole pipeline on the local machine. It checks formatting and lints, runs the Rust tests against real PostgreSQL and Redis containers, checks the configuration, builds both images from the committed tree, signs them and pushes them to a local registry. Only then does it publish the commit to the git mirror that Argo CD reads.

Image Updater finds the new image and Argo CD rolls it out. Kyverno refuses any pod whose image was not signed by the pipeline, runs as root or has no resource limits. The cluster holds no GitHub credentials.

![Argo CD applications](docs/screenshots/argocd.png)

## Run it

You need Linux, or Windows with WSL2 and systemd, plus Docker with buildx, Rust through rustup, Node, `jq` and about 10 GB of free memory. The scripts expect to run as root. A slow disk will hurt: PostgreSQL waits for every commit to reach it.

```bash
sudo bash scripts/install-tools.sh
scripts/cluster-up.sh
scripts/ci.sh
scripts/bootstrap.sh
kubectl -n argocd get applications
```

A new cluster takes a few minutes to settle. When all nine applications are healthy, open https://teserach.localhost. The certificate comes from a local authority, so the browser will warn you once.

To run the browser tests and the load test:

```bash
export TESERACH_ADMIN_TOKEN=$(kubectl -n teserach get secret teserach-admin -o jsonpath='{.data.token}' | base64 -d)
(cd e2e && npm ci && npx playwright install chromium && npx playwright test)
k6 run -e TESERACH_ADMIN_TOKEN="$TESERACH_ADMIN_TOKEN" load/booking.js
```

## End to end checklist

Run this after changing anything under `deploy` or `scripts`.

1. `scripts/bootstrap.sh` on a new cluster ends with nine healthy applications.
2. `scripts/verify-policies.sh` admits one pod and refuses five.
3. Playwright passes all 12 tests.
4. k6 stays under its limits, and `load/check-sales.sql` reports zero seats sold twice.
5. A new commit reaches both Deployments without a manual step.
6. The image tag stays the same after a forced sync of the `root` application.

## Limits

This is one machine pretending to be three. The nodes are containers on the same host, so losing the host loses everything. The signing key also lives on that host, so it protects the registry and nothing beyond it. There is no payment step.

## More

[The bug ledger](docs/bugs/README.md) lists every defect that reached a commit, with its cause and the check that guards against it. [The learning path](docs/learning-path.yaml) links each part of the code to books, papers and exercises.
