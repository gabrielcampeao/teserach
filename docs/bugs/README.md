# Bug ledger

Every defect that reached a commit gets an entry here. An entry names the symptom, the root cause, the fix, and the automated check that now fails if the defect comes back. The check runs in `scripts/ci.sh` unless the entry says otherwise.

| Id | Title | Area | Guarded by |
|----|-------|------|------------|
| [0001](0001-ingress-ports-on-all-interfaces.md) | Ingress ports published on every interface | cluster | `scripts/check-config.sh` |
| [0002](0002-rate-limit-test-shared-redis-state.md) | Rate limit tests failed on a second run | api tests | `rate_limit_applies_per_client`, `spoofed_forwarded_prefixes_do_not_reset_the_limit` |
| [0003](0003-image-build-without-buildkit.md) | Image build failed after every test had passed | ci | preflight in `scripts/ci.sh` |
| [0004](0004-credential-check-tied-to-name-length.md) | Credential check failed after renaming the project | ci | `scripts/check-config.sh` |
| [0005](0005-blocking-stream-read-hit-the-response-timeout.md) | Blocking stream reads hit the client response timeout | worker | `blocking_reads_outlast_the_default_response_timeout` |
| [0006](0006-one-bad-stream-entry-stopped-ticket-issuing.md) | One bad stream entry stopped ticket issuing | worker | `malformed_entries_go_to_the_dead_letter_stream` |
| [0007](0007-sweeper-and-holds-could-deadlock.md) | The sweeper and new holds could deadlock | core | `sweeps_and_overlapping_holds_never_deadlock` |
| [0008](0008-api-metrics-unscraped-and-public.md) | API metrics were never scraped and were public | api, chart | `metrics_stay_off_the_public_listener` |
| [0009](0009-credential-check-missed-real-keys.md) | The credential check missed real secret keys | ci | fixtures in `scripts/testdata/check-config` |
| [0010](0010-connection-pools-could-exceed-postgres-limits.md) | Connection pools could exceed the PostgreSQL limit | chart | `DATABASE_POOL_SIZE` per workload |
| [0011](0011-old-event-link-opened-another-event.md) | A link to an older event opened a different event | page | `a link to an older event opens that event` |
| [0012](0012-image-rollouts-could-be-reverted.md) | Automatic image rollouts could be reverted | gitops | `ignoreDifferences` on `root` |
| [0013](0013-request-methods-grew-metric-labels.md) | Arbitrary request methods grew the metrics registry | api | `metrics_stay_off_the_public_listener` |
| [0014](0014-test-fixtures-failed-after-a-docker-restart.md) | Test fixtures failed after a Docker restart | tests | cold start run after `docker stop` |
| [0015](0015-control-plane-died-after-a-restart.md) | The control plane died after a cluster restart | cluster | `scripts/check-config.sh` |
| [0016](0016-wsl-stopped-the-cluster-when-idle.md) | WSL stopped the cluster when no session was open | host | manual, see the entry |
| [0017](0017-admission-policies-were-not-enforced.md) | Admission policies were installed but not enforced | platform | `scripts/verify-policies.sh` |
| [0018](0018-grafana-was-killed-during-its-first-start.md) | Grafana was killed during its first start | monitoring | manual, see the entry |
| [0019](0019-first-rollout-waited-for-a-missing-image.md) | The first rollout waited for an image that did not exist | gitops | manual, see the entry |
| [0020](0020-scripts-were-not-executable.md) | Scripts were not executable in a fresh clone | ci | `scripts/ci.sh` on a Linux filesystem |
| [0021](0021-database-outages-returned-500.md) | Database outages were reported as internal errors | api | `an_exhausted_pool_answers_503_and_recovers`, `an_unreachable_database_answers_503` |
| [0022](0022-applications-ignored-their-sync-order.md) | Applications ignored their sync order | gitops | manual, see the entry |
| [0023](0023-syncs-undid-the-autoscaler.md) | Syncs undid the autoscaler | chart | `scripts/check-scaling.sh` |
| [0024](0024-race-test-matched-a-hidden-element.md) | The race test matched a hidden element | e2e | `two browsers race for one seat and exactly one wins` |
| [0025](0025-cached-images-were-never-rolled-out.md) | Cached images were never rolled out | ci | date check in `scripts/ci.sh` |
| [0026](0026-grafana-stalled-when-the-dashboard-opened.md) | Grafana stalled when the dashboard opened | monitoring | manual, see the entry |
| [0027](0027-metrics-were-lost-on-restart.md) | Metrics were lost on restart | monitoring | manual, see the entry |
