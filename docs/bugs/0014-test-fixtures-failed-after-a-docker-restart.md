# 0014: Test fixtures failed after a Docker restart

**Found while:** running the suite right after the WSL virtual machine restarted

## Symptom

Every API test failed at once with `redis connects`, roughly 100 seconds into the run. The next run passed without any change.

## Root cause

The test containers are reused by name. After a Docker restart they exist but are stopped. Testcontainers starts them again and returns the mapped port before the server inside accepts connections. The PostgreSQL fixture already retried its first connection; the Redis fixture connected once and gave up.

## Fix

The Redis fixture waits until `PING` succeeds, polling every 500 ms for up to two minutes. The PostgreSQL wait grew from 30 seconds to two minutes for the same reason, because a cold start under a full compile took longer than 30 seconds.

## Regression check

Stop both containers with `docker stop teserach-test-redis teserach-test-postgres`, then run `cargo test --workspace`. The first run after the stop passed with all 39 tests when this fix landed.
