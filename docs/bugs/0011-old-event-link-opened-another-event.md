# 0011: A link to an older event opened a different event

**Found in:** code review of the seat map page

## Symptom

Opening `/?event=<id>` for an event that was no longer among the 20 newest showed the newest event instead, without telling the user. A visitor could hold and pay for seats at the wrong event.

## Root cause

The page only knew the events returned by `GET /v1/events`, which lists 20, and fell back to the first one when the wanted id was missing.

## Fix

When the wanted id is not in the list, the page loads it with `GET /v1/events/{id}` and selects it. If it does not exist, the page says so before showing the latest event.

## Regression check

The Playwright test `a link to an older event opens that event` creates 21 newer events and expects the old one to stay selected.
