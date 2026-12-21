# 0004: Credential check failed after renaming the project

**Found while:** renaming the project from its working name to Teserach
**Fixed in:** `scripts/check-config.sh`, in the commit that adds this entry

## Symptom

Right after the rename, `scripts/check-config.sh` failed on three lines that hold no secret at all:

```
deploy/chart/values.yaml:3:databaseSecret: teserach-db-app
deploy/chart/values.yaml:4:redisSecret: teserach-redis
deploy/chart/values.yaml:5:adminSecret: teserach-admin
```

## Root cause

The pattern was `(password|token|secret): +[A-Za-z0-9+/]{8,}`, matched case insensitively and anywhere in a line. Keys such as `redisSecret` end in `secret`, so they always matched the first half. The second half needed eight characters from a set without the hyphen. The old project name had seven letters, so the value stopped matching at the hyphen. The new name has eight, so the check failed.

The check had never been right. It only passed because the project name happened to be one letter short.

## Fix

The pattern now matches only keys named exactly `password`, `passwd`, `token`, `secret` or `api_key`, at the start of a YAML line or list item, with a literal value of at least eight characters that is not a template expression.

## Regression check

`scripts/check-config.sh` passes on the repository, and the same expression still flags `password: hunter2hunter2` in a scratch file. Both were verified when the fix landed.

## Lesson

A check that passes for an accidental reason is not a check. Test a guard against a known bad input and a known good input, not only against the current tree.
