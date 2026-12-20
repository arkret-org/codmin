# Operator runbook

## Cannot open the dashboard

Check `/config.json` on the browser origin and compare the public issuer and client ID with the authorization server registration. Verify the redirect URI and clock. Check `/_codmin/upstreams/coland/health` from the same origin. For login failures inspect `/_coland/admin/viewer` after authentication. Renew an expired session on 401 and request role review on 403. Never bypass the viewer check.

## Investigate incidents

1. Record UTC time, affected resource and request ID. Redact tokens, callback parameters and sensitive payloads.
2. Inspect `/server-status` for availability and `/hardening` for deployment warnings. For a Realm, check `/realms/{id}/authority`. A change to Realm policy requires the proper authorized protocol client.
3. Correlate `/audit` with the service logs. After an ambiguous write outcome, refresh authoritative state before retrying. Escalate unresolved outcomes with the request ID.
4. For account authority incidents, check `/_codmin/upstreams/coauth/health` and the configured proxy before using `/coauth/accounts`. Distinguish an unavailable integration from a denied operation.
5. After mitigation refresh the affected view and confirm the expected state and audit evidence.
