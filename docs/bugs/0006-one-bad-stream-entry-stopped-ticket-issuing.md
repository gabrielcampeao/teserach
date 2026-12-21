# 0006: One bad stream entry stopped ticket issuing

**Found in:** code review of the outbox consumer

## Symptom

A single entry without a `payload` field, or one message that always failed to issue, would have stopped ticket issuing on every replica for good.

## Root cause

`read_new` and `claim_stale` collected the parsed entries into one `Result`, so one bad entry failed the whole batch, and the good entries in it stayed unacknowledged. Once that entry was stale, `claim_stale` failed on every loop, and the worker then skipped `read_new` entirely. Nothing ever acknowledged or removed the bad entry.

## Fix

Entries are parsed one by one into a `Batch` of messages and malformed ids. Malformed entries, and messages that have failed `MAX_DELIVERIES` times, move to the `teserach.orders.dead` stream with the reason and the original fields, and are then acknowledged. A failed claim no longer blocks reading new entries.

## Regression check

`malformed_entries_go_to_the_dead_letter_stream` writes one broken entry and one valid entry. It checks that the valid entry is still delivered, the broken one reaches the dead letter stream, and only the valid one stays pending.
