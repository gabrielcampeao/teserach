# 0009: The credential check missed real secret keys

**Found in:** code review of the fix for bug 0004

## Symptom

After the fix for 0004, `redisPassword: s3cr3tvalue1`, `ORDER_TOKEN_SECRET: 3f9a...` or `client_secret: ...` under `deploy` would all have passed the check.

## Root cause

The 0004 fix narrowed the pattern to keys named exactly `password`, `token` or `secret`. That stopped the false positive and also stopped most true positives. Neither version was ever tested against a planted secret.

## Fix

The pattern matches keys that end in password, passwd, token, api key, secret key, client secret or private key, plus `secret` and `*_SECRET`. It skips template values, environment references and empty strings. Resource references such as `redisSecret` and `secretName` stay allowed.

## Regression check

Before it scans `deploy`, `scripts/check-config.sh` scans `scripts/testdata/check-config`. It must find all six credentials planted in `leaks` and none in `clean`, or the run fails. A pattern change that loosens or tightens the check now fails CI.
