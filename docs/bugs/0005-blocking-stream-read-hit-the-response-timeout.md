# 0005: Blocking stream reads hit the client response timeout

**Found in:** code review of the worker

## Symptom

On an idle stream the ticket consumer would log `stream read failed` about every 1.5 seconds. An order confirmed while a read was blocked landed in the pending entries list, but its reply had already been dropped, so nobody issued its tickets until `XAUTOCLAIM` reclaimed it 30 seconds later. The tests did not catch it because they blocked for only 100 ms.

## Root cause

The redis crate gives every `ConnectionManager` a 500 ms response timeout by default. `XREADGROUP ... BLOCK 2000` holds the reply for up to two seconds, so the client gave up first. The publisher's `XADD` shared that multiplexed connection and queued behind the blocked read.

## Fix

`outbox::consumer_connection` builds a dedicated connection whose response timeout is the block time plus five seconds. The worker uses it only for the consumer group, and the publisher keeps its own connection.

## Regression check

`blocking_reads_outlast_the_default_response_timeout` blocks for 1.5 seconds on an idle stream and expects an empty batch, not an error.
