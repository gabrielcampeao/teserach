# 0021: Database outages were reported as internal errors

**Found while:** running the end to end suite while PostgreSQL was recovering

## Symptom

Requests returned 500 when the connection pool was exhausted or the database could not be reached. Clients had no sign that a retry would help.

## Root cause

Every `sqlx::Error` became `AppError::Internal`, whatever its cause.

## Fix

Pool timeouts, broken connections, and the PostgreSQL codes for shutdown, startup, too many connections and a read only primary now become `AppError::Unavailable`. The API answers 503 with a `Retry-After` header. The response is never stored under the idempotency key, so a client can retry an order with the same key.

## Regression check

`an_exhausted_pool_answers_503_and_recovers` and `an_unreachable_database_answers_503`. Both returned 500 before the fix.
