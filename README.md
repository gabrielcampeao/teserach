# Teserach

A seat reservation service in Rust, built to stay correct when many people want the same seat. It runs on a three node Kubernetes cluster with its own delivery pipeline.

![Seat map with sold and held seats](docs/screenshots/booking.png)

## What it does

* Sells each seat once, using ordered row locks and a unique index in PostgreSQL.
* Lets clients retry an order safely with an idempotency key.
* Issues tickets through an outbox and Redis Streams, even if a worker dies halfway.
* Deploys new versions under load without dropping requests.

## Results

Load test with 60 virtual users competing for 120 seats, on one desktop (Ryzen 7 5700X3D, 16 GB of RAM, NVMe drive).

| Scenario | Requests | p95 | Failed | Seats sold twice |
|---|---|---|---|---|
| Steady load | 311,920 | 81 ms | 0 | 0 |
| Deploy during the test | 287,213 | 89 ms | 0 | 0 |
| Pods killed during the test | 289,154 | 89 ms | 0 | 0 |

![Grafana dashboard during a load test](docs/screenshots/grafana.png)

## Architecture

![Architecture diagram](docs/architecture.svg)

| Area | Tools |
|---|---|
| Service | Rust, axum, sqlx |
| Data | PostgreSQL, Redis Streams |
| Platform | k3s, Argo CD, Kyverno, cosign |
| Monitoring | Prometheus, Grafana |
| Tests | Testcontainers, Playwright, k6 |

## Run it

You need Linux or WSL2, a root shell, Docker with buildx, Rust, Node, `jq` and about 10 GB of free memory.

```bash
scripts/install-tools.sh
scripts/cluster-up.sh
scripts/ci.sh
scripts/bootstrap.sh
```

After a few minutes, open https://teserach.localhost and accept the local certificate.

## Screenshots

| Confirmed order | Argo CD |
|---|---|
| ![Confirmed order with tickets](docs/screenshots/tickets.png) | ![Argo CD applications](docs/screenshots/argocd.png) |

## Documentation

* [Bug ledger](docs/bugs/README.md): every defect, its cause and the check that guards against it
* [Release checklist](docs/checklist.md): what to verify after a change
* [Learning path](docs/learning-path.yaml): books, papers and exercises for each part of the code

## License

[MIT](LICENSE)
