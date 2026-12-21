# 0017: Admission policies were installed but not enforced

**Found while:** checking the platform after its first full sync

## Symptom

Argo CD reported the policies as synced, yet a root container, an `nginx` image, a `latest` tag and a container without limits were all admitted to the teserach namespace.

## Root cause

The policies used the `kyverno.io/v1` ClusterPolicy kind. Kyverno 1.20 still accepts that kind but no longer enforces it. The only sign was a `READY False` column with the message `policy is not enforced`. An earlier fix to the matching rules was committed without ever being tried against a cluster, so it had no effect either.

## Fix

Both policies are now `policies.kyverno.io/v1` ValidatingPolicy resources written in CEL, with `failurePolicy: Fail`.

## Regression check

`scripts/verify-policies.sh` sends five pods to the API server as a dry run. One must be admitted and four must be denied for the expected reason. Against the old policies the four bad pods were admitted; against the new ones all five checks pass. The script needs a running cluster, so it is not part of `scripts/ci.sh`.

## Lesson

A security control counts as working only after it has refused something.
