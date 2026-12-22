# Release checklist

Run this after changing anything under `deploy` or `scripts`.

1. `scripts/bootstrap.sh` on a new cluster ends with nine healthy applications.
2. `scripts/verify-policies.sh` admits one pod and refuses five.
3. Playwright passes all 12 tests.
4. k6 stays under its limits, and `load/check-sales.sql` reports zero seats sold twice.
5. A new commit reaches both Deployments without a manual step.
6. The image tag stays the same after a forced sync of the `root` application.

The browser and load tests need the admin token:

```bash
export TESERACH_ADMIN_TOKEN=$(kubectl -n teserach get secret teserach-admin -o jsonpath='{.data.token}' | base64 -d)
(cd e2e && npm ci && npx playwright install chromium && npx playwright test)
k6 run -e TESERACH_ADMIN_TOKEN="$TESERACH_ADMIN_TOKEN" load/booking.js
```
