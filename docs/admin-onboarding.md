# Administrator onboarding

1. Ask the deployment owner to assign the Station administrator role. Use a dedicated operator identity. Keep the OAuth public client ID and redirect URI aligned with the deployment.
2. Open `/login` at the trusted HTTPS origin. Use the configured Coauth authorization flow with PKCE. Codmin never generates a device signing key or requests an OAuth client secret.
3. After callback, verify that the dashboard at `/` loads. The Station checks the current role at `/_coland/admin/viewer`. A successful login alone grants no administrative privileges.
4. Review `/server-status` and `/hardening`. Treat `/capabilities` and `/key-backup` as read-only. For a Realm use `/realms/{id}/authority` with its URL-encoded identifier.
5. Use `/coauth/accounts` only if the account authority is configured and grants access. Verify the operator, affected account, reason and approval requirements before any destructive action.
6. Sign out after the session and inspect `/audit` for the outcome. Never share a credential or raw callback URL in a ticket.
