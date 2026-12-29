//! Minimal opt-in browser error telemetry.
//!
//! This module is intentionally tiny: when the deployment exposes a
//! same-origin telemetry endpoint value in `/config.json` AND the operator
//! has flipped the local `codmin_telemetry_opt_in` flag in localStorage,
//! browser-side errors (HTTP errors with a status, JSON parse failures,
//! capability denials) are POSTed to that endpoint as a structured
//! payload — no PII, no message bodies, only:
//!
//! * `errcode` (e.g. `capability_denied`)
//! * `status` HTTP status code
//! * `request_id` from the `X-Arkret-Request-Id` header
//! * `path` (a fixed route template without parameter values)
//! * `ts` ISO-8601 timestamp
//!
//! Operators can correlate `request_id` with coland / coauth structured
//! logs to find the corresponding server-side log line. The
//! `request_id` is also preserved in error UI metadata so the operator
//! can paste it into a support ticket without opening DevTools.
//!
//! Sending failures are silently swallowed; telemetry MUST never break
//! the UI.
//!
//! Error storms (e.g. coland briefly returning 5xx on every API call) are
//! bounded by a client-side token-bucket rate limiter: at most
//! [`MAX_EVENTS_PER_WINDOW`] events are sent per [`WINDOW_MS`]; overflow is
//! dropped so telemetry never amplifies an outage into a request flood.

use std::cell::RefCell;
use std::collections::VecDeque;

use serde::Serialize;

use crate::utils::net::error::HttpError;
use crate::utils::storage;

/// Sliding rate-limit window length, in milliseconds.
const WINDOW_MS: f64 = 5_000.0;
/// Maximum telemetry events emitted within any [`WINDOW_MS`] window.
const MAX_EVENTS_PER_WINDOW: usize = 10;

thread_local! {
    /// Timestamps (ms since epoch) of recently sent telemetry events, used
    /// for the sliding-window rate limit. WASM is single-threaded, so a
    /// thread-local `RefCell` is sufficient and lock-free.
    static SEND_TIMES: RefCell<VecDeque<f64>> = const { RefCell::new(VecDeque::new()) };
}

/// Token-bucket gate: returns `true` (and records the send) when another
/// telemetry event is allowed inside the current window, `false` when the
/// window is saturated and the event must be dropped.
fn allow_send() -> bool {
    let now = js_sys::Date::now();
    SEND_TIMES.with(|cell| {
        let mut times = cell.borrow_mut();
        while times.front().is_some_and(|t| now - *t > WINDOW_MS) {
            times.pop_front();
        }
        if times.len() >= MAX_EVENTS_PER_WINDOW {
            return false;
        }
        times.push_back(now);
        true
    })
}

/// localStorage key for the operator opt-in flag.
const OPT_IN_KEY: &str = "codmin_telemetry_opt_in";
fn endpoint() -> Option<&'static str> {
    let path = super::config::deployment()?.telemetry_endpoint.trim();
    (storage::get_item(OPT_IN_KEY).as_deref() == Some("1")
        && path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.contains("://")
        && !path.chars().any(char::is_control))
    .then_some(path)
}

#[derive(Debug, Clone, Serialize)]
struct ErrorEvent<'a> {
    errcode: &'a str,
    status: u16,
    request_id: Option<&'a str>,
    path: &'static str,
    ts: String,
}

/// Only constants can leave the client. Unknown routes never contribute
/// user-controlled segments, including short names or percent-encoded IDs.
fn redact_path(url: &str) -> &'static str {
    const ROUTES: &[&str] = &[
        "/_arkret/describe",
        "/_arkret/open/realm-authority-bundles/resolve",
        "/_codmin/upstreams/coland/health",
        "/_codmin/upstreams/coauth/health",
        "/_coland/admin/viewer",
        "/_coland/admin/server/info",
        "/_coland/admin/server/stats",
        "/_coland/admin/server/status",
        "/_coland/admin/actors",
        "/_coland/admin/actors/{id}",
        "/_coland/admin/audit",
        "/_coland/admin/capabilities",
        "/_coland/admin/devices",
        "/_coland/admin/federation",
        "/_coland/admin/handles",
        "/_coland/admin/handles/{id}",
        "/_coland/admin/handles/{id}/audit",
        "/_coland/admin/handles/{id}/reassign",
        "/_coland/admin/handles/{id}/revoke",
        "/_coland/admin/invite-tokens",
        "/_coland/admin/key-backups",
        "/_coland/admin/media",
        "/_coland/admin/media/by-actor",
        "/_coland/admin/media/statistics",
        "/_coland/admin/realms",
        "/_coland/admin/realms/{id}",
        "/_coland/admin/realms/{id}/links",
        "/_coland/admin/realms/{id}/media-service",
        "/_coland/admin/realms/{id}/organizations",
        "/_coland/admin/service-routes",
        "/_coland/admin/service-routes/{id}/{id}",
        "/_coland/admin/spaces",
        "/_coland/admin/spaces/{id}",
        "/_coland/self/policies",
        "/_coland/self/policies/{id}",
        "/_coland/self/recovery-policies",
        "/_coauth/account/integration/describe",
        "/_coauth/admin/accounts",
        "/_coauth/admin/accounts/{id}",
        "/_coauth/admin/accounts/{id}/claims",
        "/_coauth/admin/accounts/{id}/devices",
        "/_coauth/admin/accounts/{id}/devices/{id}/revoke",
        "/_coauth/admin/accounts/{id}/dids",
        "/_coauth/admin/accounts/{id}/dids/{id}",
        "/_coauth/admin/accounts/{id}/disable",
        "/_coauth/admin/accounts/{id}/risk-action",
        "/_coauth/admin/accounts/{id}/risk-action/current",
        "/_coauth/admin/accounts/{id}/risk-action/history",
        "/_coauth/admin/accounts/{id}/risk-action/{id}/execute",
        "/_coauth/admin/audit-feed",
        "/_coauth/admin/bridge/describe",
        "/_coauth/admin/claims/{id}/revoke",
        "/_coauth/admin/connector-health",
        "/_coauth/admin/notification-channels",
        "/_coauth/admin/notification-templates",
        "/_coauth/admin/oauth-sessions",
        "/_coauth/admin/oauth-sessions/{id}/finish",
        "/_coauth/admin/organizations/{id}",
        "/_coauth/admin/personal-sessions",
        "/_coauth/admin/personal-sessions/{id}/regenerate",
        "/_coauth/admin/personal-sessions/{id}/revoke",
        "/_coauth/admin/upstream-oauth-links",
        "/_coauth/admin/upstream-oauth-links/{id}",
        "/_coauth/admin/upstream-oauth-providers",
        "/_coauth/admin/upstream-oauth-providers/{id}",
        "/_coauth/admin/upstream-oauth-providers/{id}/{action}",
        "/_coauth/admin/user-registration-tokens",
        "/_coauth/admin/user-registration-tokens/{id}/revoke",
    ];
    let path = url.split(['?', '#']).next().unwrap_or_default();
    ROUTES
        .iter()
        .copied()
        .find(|template| {
            let mut actual = path.split('/');
            template.split('/').all(|part| {
                actual.next().is_some_and(|value| {
                    if part.starts_with('{') {
                        !value.is_empty()
                    } else {
                        part == value
                    }
                })
            }) && actual.next().is_none()
        })
        .unwrap_or("/unknown")
}

/// Fire-and-forget POST of an error event. No-op when telemetry is
/// disabled, the URL is unset, or the user has not opted in.
///
/// Callers MUST NOT include the operator's input value, the server
/// error body, or anything that could carry credentials. Only the
/// fields documented on [`ErrorEvent`] are emitted.
pub fn report_http_error(path: &str, error: &HttpError) {
    let Some(endpoint) = endpoint() else {
        return;
    };
    // Bound error storms: drop the event when the window is saturated.
    if !allow_send() {
        return;
    }

    let errcode = error
        .body
        .as_ref()
        .map(|b| b.code())
        .unwrap_or("codmin.http_status");
    let event = ErrorEvent {
        errcode,
        status: error.status,
        request_id: error.request_id.as_deref(),
        path: redact_path(path),
        ts: iso_now(),
    };
    let body = match serde_json::to_string(&event) {
        Ok(b) => b,
        Err(_) => return,
    };

    // Fire-and-forget. We do not await — telemetry MUST never block.
    wasm_bindgen_futures::spawn_local(async move {
        // Telemetry MUST never break the UI: if the request builder
        // fails, drop the event silently rather than panicking.
        let Ok(deadline) = super::deadline::RequestDeadline::new(5_000) else {
            return;
        };
        if let Ok(req) = gloo_net::http::Request::post(endpoint)
            .mode(web_sys::RequestMode::SameOrigin)
            .credentials(web_sys::RequestCredentials::Omit)
            .abort_signal(Some(&deadline.signal()))
            .header("Content-Type", "application/json")
            .body(body)
        {
            let _ = req.send().await;
        }
    });
}

fn iso_now() -> String {
    // js_sys::Date::to_iso_string returns a JsString; convert to native.
    js_sys::Date::new_0()
        .to_iso_string()
        .as_string()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_path_strips_query_and_fragment() {
        assert_eq!(
            redact_path("/_arkret/describe?cursor=c1#fragment"),
            "/_arkret/describe"
        );
        assert_eq!(
            redact_path("/_coland/admin/handles/al?name=x"),
            "/_coland/admin/handles/{id}"
        );
        assert_eq!(
            redact_path("/_coland/admin/handles/a%2Fb/audit"),
            "/_coland/admin/handles/{id}/audit"
        );
        assert_eq!(redact_path("/_coland/admin/handles/a/b/audit"), "/unknown");
        assert_eq!(redact_path("/secret/private"), "/unknown");
    }

    #[test]
    fn redact_path_templates_inline_ids() {
        // ULID account id + DID segment → both templated; static words
        // (_coland / admin / accounts / dids) preserved.
        assert_eq!(
            redact_path("/_coauth/admin/accounts/01HXYABCDEF/dids/did:web:alice.example"),
            "/_coauth/admin/accounts/{id}/dids/{id}"
        );
        // Numeric id templated.
        assert_eq!(
            redact_path("/_coauth/admin/accounts/12345/disable"),
            "/_coauth/admin/accounts/{id}/disable"
        );
        // No ids → unchanged.
        assert_eq!(
            redact_path("/_coland/admin/server/info"),
            "/_coland/admin/server/info"
        );
    }
}
