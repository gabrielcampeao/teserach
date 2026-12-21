# 0002: Rate limit tests failed on a second run

**Found while:** running `cargo test --workspace` twice within the same minute
**Fixed in:** `6cd7b0d fix(api): protect event creation, order details and the rate limiter`

## Symptom

`rate_limit_applies_per_client` passed on a clean machine and failed on the next run with `statuses[..3]` already at `429 Too Many Requests`.

## Root cause

The test containers are reused between runs to keep the suite fast, so Redis keeps its keys. The limiter counts requests under `teserach:rate:<client ip>:<minute>`, and the test always used `203.0.113.7`. A second run inside the same minute started with the counter left by the first run. A smaller, related flaw: four requests against a limit of three can straddle a minute boundary, and then no request is rejected at all.

## Fix

Each test now draws a fresh client address, and sends seven requests against a limit of three. Seven requests split over at most two fixed windows put at least four in one of them, so a rejection is guaranteed regardless of when the test starts.

## Regression check

The suite was run four times back to back with no failure. The tests themselves are the guard: any reuse of a fixed address or a request count that a window boundary can defeat brings the failure back.

## Lesson

Shared fixtures need per test identifiers for every piece of state they keep, not only for databases. Time windows belong in the assertion design, not in luck.
