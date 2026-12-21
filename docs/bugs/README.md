# Bug ledger

Every defect that reached a commit gets an entry here. An entry names the symptom, the root cause, the fix, and the automated check that now fails if the defect comes back. A bug is closed only when that check exists and runs in `scripts/ci.sh`.

| Id | Title | Area | Guarded by |
|----|-------|------|------------|
| [0001](0001-ingress-ports-on-all-interfaces.md) | Ingress ports published on every interface | cluster | `scripts/check-config.sh` |
| [0002](0002-rate-limit-test-shared-redis-state.md) | Rate limit tests failed on a second run | api tests | `rate_limit_applies_per_client`, `spoofed_forwarded_prefixes_do_not_reset_the_limit` |
| [0003](0003-image-build-without-buildkit.md) | Image build failed after every test had passed | ci | preflight in `scripts/ci.sh` |
| [0004](0004-credential-check-tied-to-name-length.md) | Credential check failed after renaming the project | ci | `scripts/check-config.sh` |
