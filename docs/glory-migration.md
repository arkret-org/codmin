# Glory and Sapid frontend

Builds use the registry versions of Glory and Sapid pinned by Cargo.lock.
The application is a WASM library with a small static loading host in `web/`.
`python scripts/build-web.py --release` runs Cargo and the matching
wasm-bindgen CLI version from Cargo.lock, then stages the browser bundle in Cargo's reported
`target_directory/web`. Windows defaults and tool checks keep build outputs,
Cargo caches, compiler temporaries and tool binaries on D:.

The existing typed API clients, protocol-owner DTOs, cookies, PKCE checks and
browser settings keys remain in use. Station and Coauth management routes,
filters, cursor pagination, numerical page navigation, CSV export, automatic
refresh, relationship views and destructive operations use semantic widgets.
Global navigation, keyboard chords, cross-tab logout and development warnings
are owned by the mounted application. Theme and language switches reload the
page; complete in-progress forms before switching.

Read resources cancel superseded work and ignore stale replies. Mutations in
refreshed Coauth rows belong to the page and share a keyed busy state. Refresh
and pagination therefore cannot lose a pending token-regeneration response or
start a second operation on the same object. Page retirement still cancels
outstanding work. Confirmation phrases and validated audit reasons gate
sensitive actions, and failures retain the input needed for a retry.

## Validation

- 83 native unit tests pass, including resource cancellation, owner retirement,
  mutation lifetime, large audit cells, same-tick pagination guards and asynchronous
  region placement between stable siblings and distinct semantic IDs for tables
  that share their first column.
- Native and WASM application Clippy pass with warnings denied. Two existing
  unused-helper warnings from the separately owned glory-web dependency remain.
- The release WASM bundle builds and loads in Microsoft Edge.
- All 11 migration browser tests pass, including mounting every administration
  route, typed HTTP fixtures, denied access, filtering, pagination, destructive
  actions, token regeneration during refresh, logout, keyboard navigation,
  cross-tab synchronization, mobile navigation and public-page accessibility.
- YAML, Python, JavaScript, shell syntax and translation-key parity checks pass.

Run the browser checks with `npm run test:migration`; set
`CODMIN_E2E_CHANNEL=msedge` or `chrome` to reuse an installed browser.
The suite exercises the actual WASM/DOM against mocked HTTP contracts. It does
not establish live OAuth/provider behavior or backend authorization. Docker
builds and a real service-stack integration run were not performed.

## CI and deployment

Builds use the registry versions of Glory and Sapid pinned by Cargo.lock.


Docker uses Glory/Sapid named build contexts and the same build script.
The nginx runtime configuration and reverse-proxy contract remain in place.
Release packaging consumes the static web directory and includes dependency
commit provenance and checksums. No frontend framework CLI or git UI dependency
is required.

## Layout restoration

The last Dioxus source at `503ef6b` is the reference for the page structure,
column order, grouping, spacing and Soft Orbit palette. The original migration
used generic record panels and did not preserve these layouts. Station and
Coauth screens now render their typed fields explicitly, with compact operations,
grouped navigation, six dashboard metrics, responsive cards and local table
scrolling. The login brand and card retain their centered 448 px layout.

Application CSS follows the Glory host reset. Explicit flex styles preserve
row/column behavior when a widget replaces its style, and asynchronous regions
have persistent containers so refreshes cannot append a table after pagination.
Mobile toolbars use two columns, while long resource titles wrap inside the page.

Run `npm run test:layout` for non-empty HTTP-contract fixtures and actual Edge
WASM/DOM screenshots. The suite measures the 256/64 px navigation, 56 px header,
24 px metric typography, responsive metric rows, table/pagination order and
viewport overflow. It also checks the original Coauth account columns and mobile
operation-form expansion/retention. The matrix covers 41 populated routes and
4 resource-selection entry points at desktop and mobile widths, in light and
dark modes, plus 6 Chinese-language routes. Light and dark screenshots complement these
measurements; passing action tests alone does not establish visual acceptance.

The fixtures are browser test data, not evidence of a live service-stack run.
Original logs, screenshots and their SHA-256 manifest are stored in the ignored
`artifacts/glory-layout-restoration/` directory; compilation and browser caches
remain under `D:/BuildCache/codmin-glory/`.
