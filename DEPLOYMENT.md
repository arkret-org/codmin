# codmin Deployment

This document covers local/container deployment and the image contract used by
the Gitea workflow.

## Runtime Model

`codmin` is a static Glory/Sapid WASM bundle served by nginx. At container start, `docker-entrypoint.sh` writes `/runtime/config.json` and renders nginx upstream proxy settings from environment variables.

## Environment Variables

| Variable | Required | Purpose |
| --- | --- | --- |
| `COLAND_URL` | yes | Internal URL for the coland Station upstream. Requests to `/_arkret/` and the `/_coland/admin/` operator surface proxy here. |
| `COAUTH_URL` | recommended | Internal URL for coauth admin/auth endpoints. Enables `/auth/`, `/_arkret/gate/account/`, the coauth `/_coauth/admin/*` resource roots, `/authorize`, `/oauth/`, and `/.well-known/` proxy locations. |
| `COAUTH_PUBLIC_URL` | recommended | Browser-facing coauth origin written to `/config.json` for OAuth2 PKCE redirects. Use an HTTPS origin without a path, query or credentials. HTTP is accepted only on localhost, 127.0.0.1 and [::1]. |
| `CODMIN_PORT` | no | nginx listen port. Defaults to `80`. |
| `CODMIN_OAUTH_CLIENT_ID` | no | Coauth's registered public client ID (ULID). Written as `oauth_client_id` in `/config.json`. Defaults to `01GFWR28C4KNE04WG3HKXB7C9R`. Register that same ID with the exact Codmin origin's `/oauth/callback` redirect URI. |
| `CODMIN_TELEMETRY_ENDPOINT` | no | Opt-in same-origin path beginning with one slash. Set `localStorage.setItem("codmin_telemetry_opt_in", JSON.stringify("1"))` to enable structured error reports. The browser omits credentials and aborts after five seconds. |

## Port / Path Routing Table

Custom static hosts must serve the matching `oauth_client_id` in `/config.json`.
Coauth uses ULID client IDs; the former hard-coded client name `codmin` is not a
valid client ID. Authorization, code exchange, refresh and revoke all use the
configured value. The client ID is public configuration, never a client secret.

The codmin container is a single nginx instance serving a Glory/Sapid WASM SPA
plus reverse-proxy locations for upstream services. Operators
fronting additional services should update both `connect-src` in the
CSP header and the routing table below.

| Browser path | Upstream | Notes |
| --- | --- | --- |
| `/` (SPA fall-through) | codmin nginx | Serves `index.html`; SPA router takes over. |
| `/healthz` | codmin nginx | Startup verifies the generated SHA-256 manifest. Keep `startup.sha256` with the matching release. Subsequent probes return 503 if the runtime config or a listed file disappears. Content is only checked on startup. |
| `/healthz/deep` | codmin nginx → `${COLAND_URL}/readyz` | Readiness probe; returns 503 if coland is unreachable within 2s. |
| `/_codmin/upstreams/coauth/health` | `${COAUTH_URL}/health` | Authority status, or 503 when unconfigured. |
| `/config.json` | codmin nginx | Runtime config rendered at boot from env. Both config and index use `no-store`. |
| `/_arkret/self/events/` | `${COLAND_URL}` | Event ingestion. |
| `/_arkret/self/sync/` | `${COLAND_URL}` | Sync long-poll. |
| `/_arkret/find/directory/` | `${COLAND_URL}` | Directory queries. |
| `/_arkret/` (other trust circles) | `${COLAND_URL}` | Remaining self/root/find/peer/open/edge surface. |
| coauth `/_coauth/admin/*` resource roots (accounts, claims, oauth-sessions, personal-sessions, upstream-oauth-*, user-registration-tokens, connector-health, notification-*, audit-feed, bridge) | `${COAUTH_URL}` | coauth admin endpoints (RBAC enforced server-side); longest-prefix match wins over coland. |
| `/_coland/` and `/_codmin/upstreams/coland/health` | `${COLAND_URL}` | Station administration, self policies, root identity recovery policies and health. |
| `/auth/` and `/_arkret/gate/account/` | `${COAUTH_URL}` | Account Authority endpoints. The exact Station logout path is handled separately. |
| `/authorize`, `/oauth/`, `/.well-known/` | `${COAUTH_URL}` | OAuth2 PKCE and discovery. The exact /oauth/callback serves the SPA. Token, revoke and logout requests require X-Arkret-Request-Id at this proxy. |
| `*.wasm`, `*.js`, `*.css`, images | codmin nginx (`Cache-Control: no-cache`) | Revalidate with ETags. Release startup URLs include a content fingerprint. |

Release packaging precompresses WASM when the Brotli CLI or Node is
available. The image builder supplies the CLI. Keep the WASM file and its
Brotli representation together. Nginx negotiates Brotli, gzip and identity
on the same URL, varying the response by Accept-Encoding. Serve the emitted
index unchanged to preserve the matching startup URLs.

The exact `/_arkret/gate/account/logout` path goes to Coland. The proxy
forwards requests and cannot create a DPoP proof from a browser cookie.
Verify the deployed authorization path for `/_coland/admin/viewer` and
Station logout before relying on a browser session. Keep the request-ID
checks at the browser entry point and restrict credentialed CORS.

When `floria` (E2EE / matrix bridge) or `flagon` (developer
console) are fronted alongside codmin, the recommended pattern is a
separate nginx in front of all three, with codmin keeping its own
SPA-only fall-through. Inline proxy entries in `docker-entrypoint.sh`
are intentionally minimal: only coland + coauth are first-class
upstreams.

Supply HTTP(S) origins without credentials, paths, query strings or fragments. The proxy resolves service names through the container DNS servers at request time. Use a readable absolute CA path containing letters, digits, underscores, dots, slashes or hyphens.

## Local Container Run

```bash
docker build -f codmin/Dockerfile -t codmin:local .
docker run --rm -p 9090:80 \
  -e COLAND_URL=http://coland:8008 \
  -e COAUTH_URL=http://coauth:7080 \
  -e COAUTH_PUBLIC_URL=http://localhost:7080 \
  -e CODMIN_PORT=80 \
  codmin:local
```

## Published Images

The Gitea Docker workflow currently builds and publishes ARM64 images only.
It never publishes an unsuffixed `latest` tag or a multi-architecture manifest.
Use an architecture-suffixed tag until an amd64 build and manifest job exists.

| Registry configuration | Published repository | Published tags |
| --- | --- | --- |
| `REGISTRY_USER` + `REGISTRY_TOKEN` | `<gitea-host>/<owner>/codmin` | `sha-<sha>-arm64`, `<branch>-arm64`, `latest-arm64` on `main`, version suffixes with `-arm64` on `v*` tags |
| `DOCKERHUB_USER` + `DOCKERHUB_TOKEN` | `<DOCKERHUB_NAMESPACE-or-user>/codmin` | Same architecture-suffixed tags |
| Pull requests or missing registry credentials | local build only | Not pushed |

The Kubernetes example in `deploy/k8s/deployment.yaml` is therefore pinned to
`kubernetes.io/arch=arm64` and uses `latest-arm64` as the example tag. Replace
the repository with the registry configured for your deployment and pin the
image by digest in production.

## Security Headers

The nginx template sets CSP, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and a restrictive `Permissions-Policy`. If an operator fronts additional origins, update `connect-src` in `docker-entrypoint.sh` and keep the change local to that deployment.

The CSP `script-src` directive includes `'wasm-unsafe-eval'` (required
by the Glory WASM bundle) but intentionally OMITS `'unsafe-eval'` and
`'unsafe-inline'`. Confirmation dialogs use the existing
Glory/Sapid controls with explicit confirmation phrases and do not
introduce any inline-script or eval-based dialog framework; the strict
CSP is preserved.

## Backend RBAC is Canonical

UI "hiding" of buttons and links is a usability affordance, **never** a
security boundary. The backend (coland for admin endpoints, coauth for
auth/identity endpoints) MUST enforce capability checks on every
admin-scoped route, and MUST reject disallowed actions with
`capability_denied`. If a codmin operator forges a request
through DevTools or curl with a stale token, the server-side RBAC layer
is the one that says no.

## Database migration

codmin itself is stateless — it ships no database. Operator-facing data
lives in the upstream services (`coland`, `coauth`, `flagon`). Migration
during a codmin upgrade is therefore a coordination concern, not a
codmin concern:

1. Run upstream migrations first (`coland`, `coauth`, `flagon`) and
   confirm `/healthz/deep` reports green for each.
2. Roll codmin forward only after the upstream schema version is
   compatible with the new SPA bundle. The runtime config endpoint
   (`/config.json`) carries the configured upstream URLs; the SPA does
   not pin a schema version, so a backwards-compatible upstream is
   sufficient.
3. If an upstream rollback is required, roll the codmin SPA back to the
   matching tag first so the SPA never calls a schema it does not know.

## Backup / restore

codmin holds no persistent data; there is nothing to back up at the
codmin layer. Operator backup procedures should target:

* `coland` PostgreSQL — daily logical dump (`pg_dump --format=custom`)
  plus 15-minute WAL archive to the operator-owned object store.
* `coauth` PostgreSQL — same cadence; coauth additionally requires the
  admin token rotation table to be included (default).
* `flagon` PostgreSQL — same cadence; directory rebuild from event log
  is possible but slow, so periodic snapshots are preferred.

Restore is upstream-first: bring up the upstream Postgres replica, point
the upstream service at it, verify `/healthz/deep`, then redeploy
codmin. The SPA picks up the new endpoints on next browser reload via
`/config.json`.

## Disaster recovery

For region-loss scenarios:

1. **DNS failover** — repoint `codmin.example.com` to the DR region's
   ingress. The SPA is served from any region without state migration.
2. **Upstream failover** — promote the DR-region Postgres replica for
   `coland` / `coauth` / `flagon`; update the codmin Deployment's
   `COLAND_URL` / `COAUTH_URL` env vars to point at the DR-region
   upstreams and roll the Deployment.
3. **Capability re-issuance** — coauth admin grants reference an admin
   DID, not a region; existing operator capability rows survive the
   failover. No re-grant cycle is required.
4. **Verification** — load `/healthz/deep` (browser-side it returns 200
   only when `${COLAND_URL}/readyz` is reachable within 2s) and walk
   the operator smoke-test in `docs/admin-onboarding.md`.

Recovery time objective (RTO) is bounded by the slowest upstream
Postgres promotion. codmin's own RTO is ~30s (rolling Deployment
replacement); plan for 5-10 minutes end-to-end including DNS TTLs.

## List pagination

The SPA treats each list cursor as opaque. A missing or null
`next_cursor` ends the list. Applying a different search restarts at the
first page.

For `/_coland/admin/federation`, Coland filters literal operation and Realm
ID substrings case-insensitively before paging in ascending operation ID
order. Each page and its exact `total` share a database snapshot. The
cursor represents an offset, so concurrent writes can affect later pages
and counting may scan matching IDs. Restart a list opened before a server
upgrade. Deploy Coland before Codmin.

A detail request supplies only `operation_id`. A successful lookup returns
one matching row or an empty collection with total zero. An invalid response
or a storage failure is shown as an error with a retry action.
