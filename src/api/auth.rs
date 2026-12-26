//! OAuth/OIDC + session lifecycle.
//!
//! The bearer credential lives in an httpOnly cookie that coauth's
//! `/oauth/token` endpoint sets via `Set-Cookie`. The cookie is
//! `HttpOnly + Secure + SameSite=Strict + __Host-` prefixed so it
//! cannot be read from JS, can only be sent to the issuing origin, and
//! cannot be smuggled across navigations from third-party iframes.
//!
//! This module's contract is therefore:
//!
//! - **Login** — `start_oauth_login` opens the OAuth authorize URL. PKCE verifier / state / nonce
//!   live in `sessionStorage` (still readable from JS, but they are *one-shot*: invalid after the
//!   callback consumes them, so leakage has zero replay value).
//! - **Callback** — `handle_oauth_callback` exchanges the code with `credentials: "include"`.
//!   coauth sets the session cookie. On success, codmin stores ONLY a non-secret `session_active=1`
//!   marker plus the userinfo block (id / display name). None of these carry entropy.
//! - **API calls** — `api::client::api_client` now sends every request with `credentials:
//!   "include"` so the cookie travels with the request automatically. There is no `Authorization:
//!   Bearer` header from the SPA.
//! - **Refresh** — when the cookie has expired the server returns 401, the client invokes
//!   `handle_unauthorized` which calls `/oauth/token` (grant_type=refresh_token) (also with
//!   `credentials: "include"`) and the server sets a new cookie. No JS-visible refresh_token.
//! - **Logout** — `logout` records the Station hard-logout, OAuth revoke, and coauth browser-cookie
//!   logout outcomes separately. JS-visible session state is cleared only after the cookie-owning
//!   coauth endpoint explicitly confirms browser-session termination.

use std::cell::Cell;

use gloo_net::http::Request;
use gloo_timers::future::TimeoutFuture;
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::RequestCredentials;

use crate::utils::net::error::HttpError;
use crate::utils::security::crypto::{base64url_encode, random_token};
use crate::utils::storage;

fn oauth_client_id() -> String {
    urlencoding::encode(&crate::utils::net::session::oauth_client_id()).into_owned()
}
const COAUTH_ADMIN_SCOPE: &str = "urn:coauth:admin";
const ARKRET_ADMIN_SCOPE: &str = "urn:arkret:admin:*";
const PKCE_VERIFIER_KEY: &str = "pkce_code_verifier";
const OAUTH_STATE_KEY: &str = "oauth_state";
const OAUTH_NONCE_KEY: &str = "oauth_nonce";

/// Non-secret marker localStorage key. Set to `"1"` after a successful
/// OAuth callback, removed on logout. Carries no entropy — the actual
/// bearer credential is in an httpOnly cookie.
pub(crate) const SESSION_ACTIVE_KEY: &str = "session_active";

#[derive(Debug)]
struct TextResponse {
    status: u16,
    text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogoutStepStatus {
    Confirmed,
    Failed(String),
}

impl LogoutStepStatus {
    fn is_confirmed(&self) -> bool {
        matches!(self, Self::Confirmed)
    }

    fn failure(&self) -> Option<&str> {
        match self {
            Self::Confirmed => None,
            Self::Failed(message) => Some(message),
        }
    }
}

/// Result of the three independent logout responsibilities. The Principal
/// Server owns hard account-session cleanup, OAuth revoke is a separate token
/// revocation signal, and coauth alone can expire its HttpOnly browser cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogoutReport {
    pub principal_logout: LogoutStepStatus,
    pub oauth_revoke: LogoutStepStatus,
    pub cookie_logout: LogoutStepStatus,
}

impl LogoutReport {
    /// The only safe gate for clearing the SPA marker: JavaScript cannot inspect
    /// the HttpOnly cookie, so a typed success from its owning endpoint is the
    /// confirmation boundary.
    pub fn local_cookie_cleared(&self) -> bool {
        self.cookie_logout.is_confirmed()
    }

    /// Fixed, non-sensitive codes suitable for the login-page query string
    /// after local cookie removal has already succeeded.
    pub fn login_warning_code(&self) -> Option<String> {
        if !self.local_cookie_cleared() {
            return None;
        }
        let mut failed = Vec::new();
        if !self.principal_logout.is_confirmed() {
            failed.push("principal_logout");
        }
        if !self.oauth_revoke.is_confirmed() {
            failed.push("oauth_revoke");
        }
        (!failed.is_empty()).then(|| failed.join(","))
    }

    /// User-facing retry guidance for the authenticated surface. This is used
    /// only when cookie removal was not confirmed and the session marker stays
    /// present, so the same button remains a valid retry path.
    pub fn retry_message(&self) -> String {
        let failures = [
            self.principal_logout.failure(),
            self.oauth_revoke.failure(),
            self.cookie_logout.failure(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("; ");
        format!(
            "Sign-out was not confirmed and your local session marker was kept. Retry sign-out. {failures}"
        )
    }
}

fn build_oauth_scope() -> String {
    format!("{COAUTH_ADMIN_SCOPE} {ARKRET_ADMIN_SCOPE}")
}

fn coauth_public_base() -> Option<String> {
    crate::utils::net::session::coauth_public_url()
        .map(|v| v.trim().trim_end_matches('/').to_string())
        .filter(|v| !v.is_empty())
}

fn make_err(msg: String) -> HttpError {
    HttpError::message(msg)
}

fn js_error(value: JsValue) -> String {
    value
        .as_string()
        .unwrap_or_else(|| "browser API call failed".to_string())
}

fn browser_window() -> Result<web_sys::Window, HttpError> {
    web_sys::window().ok_or_else(|| make_err("Browser window is unavailable".into()))
}

fn session_storage() -> Result<web_sys::Storage, HttpError> {
    browser_window()?
        .session_storage()
        .map_err(js_error)
        .map_err(make_err)?
        .ok_or_else(|| make_err("Session storage is unavailable".into()))
}

fn current_origin() -> Result<String, HttpError> {
    browser_window()?
        .location()
        .origin()
        .map_err(js_error)
        .map_err(make_err)
}

fn redirect_to_login() {
    if let Some(window) = web_sys::window() {
        let _ = window.location().set_href("/login");
    }
}

async fn read_text_response(response: gloo_net::http::Response) -> Result<TextResponse, HttpError> {
    let status = response.status();
    let text = response.text().await.map_err(|e| make_err(e.to_string()))?;
    Ok(TextResponse { status, text })
}

async fn send_form_post(url: &str, body: &str) -> Result<TextResponse, HttpError> {
    let deadline = crate::utils::net::deadline::RequestDeadline::new(15_000).map_err(make_err)?;
    let builder = Request::post(url)
        .abort_signal(Some(&deadline.signal()))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        // S5: every OAuth call must carry the httpOnly cookie so the
        // server can both set the cookie on /token and read it on
        // /refresh and /revoke.
        .credentials(RequestCredentials::Include);

    let response = builder
        .body(body.to_string())
        .map_err(|e| make_err(e.to_string()))?
        .send()
        .await
        .map_err(|e| make_err(e.to_string()))?;

    read_text_response(response).await
}

async fn send_oauth_form_request(path: &str, body: &str) -> Result<TextResponse, HttpError> {
    send_form_post(path, body).await
}

mod login;
#[cfg(all(test, target_arch = "wasm32"))]
use login::compute_code_challenge;
pub use login::{handle_oauth_callback, start_oauth_login};
#[derive(Deserialize)]
struct TokenResponse {
    expires_in: Option<u64>,
    id_token: Option<String>,
}

/// Extract an unsigned `nonce` claim from a JWT id_token payload.
/// Returns `None` if the token is malformed or has no nonce claim.
fn extract_unsigned_id_token_nonce(id_token: &str) -> Option<String> {
    let parts: Vec<&str> = id_token.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let payload_bytes = crate::utils::security::crypto::base64url_decode(parts[1])?;
    let payload: serde_json::Value = serde_json::from_slice(&payload_bytes).ok()?;
    payload.get("nonce")?.as_str().map(String::from)
}

pub async fn handle_unauthorized() -> bool {
    if refresh_oauth_token_singleflight().await {
        return true;
    }
    clear_session_marker();
    redirect_to_login();
    false
}

thread_local! {
    static REFRESH_IN_FLIGHT: Cell<bool> = const { Cell::new(false) };
}

struct RefreshFlightGuard;

impl RefreshFlightGuard {
    fn acquire() -> Option<Self> {
        let acquired = REFRESH_IN_FLIGHT.with(|flag| {
            if flag.get() {
                false
            } else {
                flag.set(true);
                true
            }
        });
        acquired.then_some(Self)
    }
}

impl Drop for RefreshFlightGuard {
    fn drop(&mut self) {
        REFRESH_IN_FLIGHT.with(|flag| flag.set(false));
    }
}

fn refresh_in_flight() -> bool {
    REFRESH_IN_FLIGHT.with(|flag| flag.get())
}

async fn wait_for_refresh() -> bool {
    let deadline = js_sys::Date::now() + 20_000.0;
    while refresh_in_flight() {
        if js_sys::Date::now() >= deadline {
            return false;
        }
        TimeoutFuture::new(25).await;
    }
    true
}

async fn refresh_oauth_token_singleflight() -> bool {
    if let Some(_guard) = RefreshFlightGuard::acquire() {
        return refresh_oauth_token().await;
    }
    if !wait_for_refresh().await {
        return false;
    }
    is_authenticated() && !token_expires_soon()
}

pub async fn refresh_oauth_token() -> bool {
    let oauth_client_id = oauth_client_id();
    // S5: the refresh token is in the httpOnly cookie. Just hit
    // /oauth/token (refresh) with credentials: "include" — coauth pulls the
    // refresh token from the cookie, mints a new pair, and ships back
    // a new cookie. The JSON body carries no secrets.
    let form_body = format!("grant_type=refresh_token&client_id={oauth_client_id}");

    let response = match send_oauth_form_request("/oauth/token", &form_body).await {
        Ok(r) => r,
        Err(_) => return false,
    };

    if response.status >= 400 {
        return false;
    }

    let token_resp: TokenResponse = match serde_json::from_str(&response.text) {
        Ok(t) => t,
        Err(_) => return false,
    };

    persist_token_expiry(token_resp.expires_in);
    true
}

fn has_admin_access(server_admin: Option<bool>) -> bool {
    server_admin == Some(true)
}

pub async fn verify_admin() -> Result<bool, HttpError> {
    if !is_authenticated() {
        return Err(make_err("Not authenticated".into()));
    }

    let viewer = crate::api::viewer::get_viewer().await?;
    Ok(has_admin_access(viewer.is_server_admin))
}

fn persist_token_expiry(expires_in: Option<u64>) {
    if let Some(expires_in) = expires_in {
        storage::set_item(
            "token_expires_at_ms",
            &((js_sys::Date::now() as u64) + expires_in.saturating_mul(1000)).to_string(),
        );
    } else {
        storage::remove_item("token_expires_at_ms");
    }
}

pub fn token_expiry_ms() -> Option<u64> {
    storage::get_item("token_expires_at_ms").and_then(|value| value.parse().ok())
}

/// Window before access-token expiry where we proactively spend a
/// refresh round-trip rather than gambling that the next admin call will
/// land before the server starts rejecting with 401.
const TOKEN_REFRESH_LEEWAY_MS: u64 = 60_000;

/// True if the cached access token is within `TOKEN_REFRESH_LEEWAY_MS`
/// of a known expiry. A missing expiry leaves refresh to the 401 handler.
pub fn token_expires_soon() -> bool {
    match token_expiry_ms() {
        Some(expiry) => {
            let now = js_sys::Date::now() as u64;
            expiry.saturating_sub(now) <= TOKEN_REFRESH_LEEWAY_MS
        }
        None => false,
    }
}

/// Issue a refresh round-trip if we're inside the leeway window. Called
/// from `api::client::api_client` ahead of every admin call so the
/// happy-path stays a single request and we don't rely on the 401 retry.
pub async fn refresh_if_expiring_soon() {
    if !is_authenticated() {
        return;
    }
    if !token_expires_soon() {
        return;
    }
    let _ = refresh_oauth_token_singleflight().await;
}

mod sign_out;
pub use sign_out::logout;
#[cfg(test)]
use sign_out::{classify_cookie_logout, classify_oauth_revoke, classify_principal_logout};
fn finalize_logout_report(report: &LogoutReport) -> bool {
    if !report.local_cookie_cleared() {
        return false;
    }
    clear_session_marker();
    true
}

/// Drop every JS-visible piece of session state so the next user on
/// the same browser doesn't inherit a logged-in UI shell. The actual
/// bearer cookie is cleared by the server's Set-Cookie response — this
/// helper handles ONLY the markers that survive in localStorage.
fn clear_session_marker() {
    const KEYS_TO_CLEAR: &[&str] = &[
        SESSION_ACTIVE_KEY,
        "token_expires_at_ms",
        "user_id",
        "user_display_name",
    ];
    for key in KEYS_TO_CLEAR {
        storage::remove_item(key);
    }
}

/// True if the JS-visible session marker is set. The actual bearer
/// credential lives in an httpOnly cookie; this is just a hint for
/// rendering the login page vs. the authenticated layout. The server
/// is the ultimate source of truth on every API call.
pub fn is_authenticated() -> bool {
    storage::get_item(SESSION_ACTIVE_KEY).is_some()
}

#[cfg(test)]
mod tests;

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use wasm_bindgen_test::*;

    use super::{
        LogoutReport, LogoutStepStatus, SESSION_ACTIVE_KEY, compute_code_challenge,
        finalize_logout_report, is_authenticated,
    };

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test(async)]
    async fn compute_code_challenge_matches_rfc_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = compute_code_challenge(verifier).await.unwrap();
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[wasm_bindgen_test]
    fn missing_expiry_does_not_trigger_proactive_refresh() {
        super::persist_token_expiry(None);
        assert!(!super::token_expires_soon());
    }

    #[wasm_bindgen_test]
    fn marker_is_kept_until_cookie_logout_is_confirmed() {
        crate::utils::storage::set_item(SESSION_ACTIVE_KEY, "1");
        let unconfirmed = LogoutReport {
            principal_logout: LogoutStepStatus::Confirmed,
            oauth_revoke: LogoutStepStatus::Confirmed,
            cookie_logout: LogoutStepStatus::Failed(
                "Browser cookie logout returned HTTP 503".to_owned(),
            ),
        };
        finalize_logout_report(&unconfirmed);
        assert!(is_authenticated());

        let confirmed = LogoutReport {
            cookie_logout: LogoutStepStatus::Confirmed,
            ..unconfirmed
        };
        finalize_logout_report(&confirmed);
        assert!(!is_authenticated());
    }
}
