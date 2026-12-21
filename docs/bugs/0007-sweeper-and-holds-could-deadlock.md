# 0007: The sweeper and new holds could deadlock

**Found in:** code review of hold expiry

## Symptom

Under contention a request for several seats could fail with a 500. The cause was PostgreSQL aborting the transaction with `40P01 deadlock detected`.

## Root cause

`holds::create` locked seats in id order. The sweeper updated the same seat rows inside one data modifying statement, and `orders::confirm` did the same, both in whatever order the plan produced. Suppose a new hold locked seat A and wanted B while a sweep held B and wanted A. That cycle is a deadlock.

## Fix

The sweeper now runs as a short transaction. It claims due holds with `SKIP LOCKED`, locks their seats with `ORDER BY id FOR UPDATE`, and only then updates them. `orders::confirm` locks its seats the same way before selling them. Every path that locks seats now takes the locks in the same order.

## Regression check

`sweeps_and_overlapping_holds_never_deadlock` runs fifteen rounds of eight sweepers and eight overlapping three seat holds against twelve seats that keep expiring. It fails on any error other than a seat conflict.
