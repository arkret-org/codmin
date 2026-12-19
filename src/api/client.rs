use std::cell::Cell;
use std::rc::Rc;

use gloo_net::http::{Headers, Request, RequestBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;
use web_sys::{AbortController, RequestCredentials};

use crate::utils::net::error::{AdminProblemView, HttpError, display_error};
use crate::utils::net::perf;
use crate::utils::security::crypto::random_token;

pub const HEADER_REQUEST_ID: &str = "X-Arkret-Request-Id";
pub const HEADER_IDEMPOTENCY_KEY: &str = "Idempotency-Key";
const REQUEST_TIMEOUT_MS: u32 = 30_000;

// Match the operation's success status before touching the payload. Even a
// type with all-default fields needs a real JSON document.
struct Success<T> {
    status: u16,
    decode: fn(&str) -> Result<T, String>,
    accepts: fn(&T) -> bool,
}

impl<T: DeserializeOwned> Success<T> {
    fn json(status: u16) -> Self {
        Self {
            status,
            accepts: |_| true,
            decode: |text| {
                if text.trim().is_empty() {
                    return Err("expected a JSON body".into());
                }
                serde_json::from_str(text).map_err(|e| format!("invalid JSON response: {e}"))
            },
        }
    }
}

const NO_CONTENT: Success<()> = Success {
    status: 204,
    accepts: |_| true,
    decode: |text| {
        if text.is_empty() {
            Ok(())
        } else {
            Err("expected no response body".into())
        }
    },
};

impl<T> Success<T> {
    fn parse(
        &self,
        status: u16,
        text: &str,
        request_id: Option<String>,
        retry_after_ms: Option<u64>,
    ) -> Result<T, HttpError> {
        let result = if status == self.status {
            (self.decode)(text)
        } else {
            Err(format!("expected HTTP {}, received {status}", self.status))
        };
        result
            .and_then(|body| {
                if (self.accepts)(&body) {
                    Ok(body)
                } else {
                    Err("missing operation confirmation".to_owned())
                }
            })
            .map_err(|reason| HttpError {
                message: format!("unexpected admin response: {reason}"),
                status,
                body: None,
                request_id,
                retry_after_ms,
            })
    }
}

/// Sentinel for bodyless requests. Fixes `B = ()` so callers write
/// `api_client(url, method, NO_BODY)` instead of a `None::<()>` turbofish.
pub const NO_BODY: Option<()> = None;

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "access_token",
    "api_key",
    "apikey",
    "auth",
    "authorization",
    "bearer",
    "client_secret",
    "code",
    "id_token",
    "otp",
    "password",
    "refresh_token",
    "session",
    "session_token",
    "signature",
    "token",
];

/// Per-request correlation id (12 bytes / ~16 chars base64url) used in the
/// `X-Arkret-Request-Id` header so admin actions can be traced across
/// proxy + coauth + coland logs.
pub fn generate_request_id() -> String {
    random_token(12)
}

/// Idempotency key for mutating admin operations. The protocol requires
/// strong uniqueness so retries collapse on the server side; 16 random
/// bytes (~22 base64url chars) gives ~128 bits of entropy.
pub fn generate_idempotency_key() -> String {
    format!("codmin-{}", random_token(16))
}

pub fn json_body<T: serde::Serialize + ?Sized>(value: &T) -> Result<String, HttpError> {
    serde_json::to_string(value)
        .map_err(|err| HttpError::message(format!("failed to serialize request body: {err}")))
}

async fn raw_fetch<T>(
    url: &str,
    method: &str,
    body: Option<String>,
    success: &Success<T>,
    idempotency_key: Option<&str>,
) -> Result<T, HttpError> {
    let start_time = js_sys::Date::now();

    reject_query_credentials(url)?;

    let rid_value = generate_request_id();
    let rid = Some(rid_value.clone());
    let abort_controller = AbortController::new().map_err(|e| HttpError {
        message: format!("failed to create request abort controller: {e:?}"),
        status: 0,
        body: None,
        request_id: rid.clone(),
        retry_after_ms: None,
    })?;
    let abort_signal = abort_controller.signal();

    // S5 token hardening: every admin API call rides the httpOnly
    // session cookie. There is no `Authorization: Bearer <token>`
    // header from the SPA — the cookie is sent automatically by the
    // browser when `credentials: "include"` is set on the request.
    let normalized_method = method.to_ascii_uppercase();
    let mut builder: RequestBuilder = match normalized_method.as_str() {
        "POST" => Request::post(url),
        "PUT" => Request::put(url),
        "PATCH" => Request::patch(url),
        "DELETE" => Request::delete(url),
        "GET" => Request::get(url),
        _ => {
            return Err(HttpError {
                message: format!("unsupported HTTP method: {method}"),
                status: 0,
                body: None,
                request_id: rid.clone(),
                retry_after_ms: None,
            });
        }
    }
    .header("Accept", "application/json")
    .header(HEADER_REQUEST_ID, &rid_value)
    .credentials(RequestCredentials::Include)
    .abort_signal(Some(&abort_signal));

    if let Some(key) = idempotency_key {
        builder = builder.header(HEADER_IDEMPOTENCY_KEY, key);
    }

    if body.is_some() {
        builder = builder.header("Content-Type", "application/json");
    }

    let request = if let Some(body) = body {
        builder.body(body).map_err(|e| HttpError {
            message: e.to_string(),
            status: 0,
            body: None,
            request_id: rid.clone(),
            retry_after_ms: None,
        })?
    } else {
        builder.build().map_err(|e| HttpError {
            message: e.to_string(),
            status: 0,
            body: None,
            request_id: rid.clone(),
            retry_after_ms: None,
        })?
    };

    let timed_out = Rc::new(Cell::new(false));
    let timed_out_for_timer = timed_out.clone();
    let timeout = gloo_timers::callback::Timeout::new(REQUEST_TIMEOUT_MS, move || {
        timed_out_for_timer.set(true);
        abort_controller.abort();
    });

    let response = request.send().await.map_err(|e| HttpError {
        message: fetch_error_message(&e.to_string(), timed_out.get()),
        status: 0,
        body: None,
        request_id: rid.clone(),
        retry_after_ms: None,
    })?;

    let status = response.status();
    let response_request_id = header_value(response.headers(), HEADER_REQUEST_ID);
    let response_rid = response_request_id.or(rid.clone());
    let retry_after_ms = retry_after_ms(response.headers());
    let duration_ms = js_sys::Date::now() - start_time;
    perf::record_api_call(duration_ms);

    let text = response.text().await.map_err(|e| HttpError {
        message: fetch_error_message(&e.to_string(), timed_out.get()),
        status,
        body: None,
        request_id: response_rid.clone(),
        retry_after_ms,
    })?;
    drop(timeout);

    if !(200..300).contains(&status) {
        let (message, error_body) = format_admin_error(status, &text, retry_after_ms);
        let err = HttpError {
            message,
            status,
            body: error_body,
            request_id: response_rid,
            retry_after_ms,
        };
        // Fire-and-forget opt-in telemetry. Internal no-op when
        // disabled / endpoint unset; never blocks the caller.
        crate::utils::net::telemetry::report_http_error(url, &err);
        return Err(err);
    }

    success.parse(status, &text, response_rid, retry_after_ms)
}

pub fn format_admin_error(
    status: u16,
    text: &str,
    retry_after_ms: Option<u64>,
) -> (String, Option<AdminProblemView>) {
    let mut error_body: Option<AdminProblemView> = AdminProblemView::from_wire(text);
    if let Some(ref mut body) = error_body
        && body.retry_after_ms.is_none()
    {
        body.retry_after_ms = retry_after_ms;
    }
    let mut message = if let Some(ref eb) = error_body {
        display_error(&eb.code, status, eb.detail.as_deref().unwrap_or(""))
    } else {
        // Non-envelope body (opaque proxy error, HTML 5xx, etc.) — synthesize
        // a local, non-wire code so it is never mistaken for a registry code.
        display_error("codmin.http_status", status, text)
    };
    let retry_after_ms = error_body
        .as_ref()
        .and_then(|body| body.retry_after_ms)
        .or(retry_after_ms);
    if let Some(retry_after_ms) = retry_after_ms {
        message.push_str(&format!(" Retry after {}s.", retry_after_ms / 1000));
    }
    (message, error_body)
}

async fn with_refresh<T>(
    idempotency_key: Option<String>,
    send: impl AsyncFn(Option<&str>) -> Result<T, HttpError>,
    refresh: impl AsyncFnOnce() -> bool,
) -> Result<T, HttpError> {
    let result = send(idempotency_key.as_deref()).await;
    if let Err(error) = &result
        && error.status == 401
        && refresh().await
    {
        return send(idempotency_key.as_deref()).await;
    }
    result
}

async fn request<T, B: Serialize>(
    url: &str,
    method: &str,
    body: Option<B>,
    success: Success<T>,
) -> Result<T, HttpError> {
    if url.starts_with("/_coauth/") && !crate::utils::net::session::has_coauth() {
        return Err(HttpError::message(crate::utils::i18n::t(
            "hardening.coauth_not_configured",
        )));
    }
    let body = body.as_ref().map(json_body).transpose()?;
    crate::api::auth::refresh_if_expiring_soon().await;
    let key = is_mutation_method(method).then(generate_idempotency_key);
    with_refresh(
        key,
        async |key| raw_fetch(url, method, body.clone(), &success, key).await,
        async || crate::api::auth::handle_unauthorized().await,
    )
    .await
}

/// Read a required HTTP 200 JSON result.
pub async fn api_client<T: DeserializeOwned, B: Serialize>(
    url: &str,
    method: &str,
    body: Option<B>,
) -> Result<T, HttpError> {
    request(url, method, body, Success::json(200)).await
}

/// Read the resource returned by a creation endpoint.
pub async fn api_created<T: DeserializeOwned, B: Serialize>(
    url: &str,
    body: Option<B>,
) -> Result<T, HttpError> {
    request(url, "POST", body, Success::json(201)).await
}

/// Check an operation-specific confirmation when the server has no shared
/// response model for the admin handler.
pub async fn api_confirm<B: Serialize>(
    url: &str,
    method: &str,
    body: Option<B>,
    accepts: fn(&serde_json::Value) -> bool,
) -> Result<(), HttpError> {
    let success = Success {
        accepts,
        ..Success::json(200)
    };
    request(url, method, body, success).await.map(|_| ())
}

/// The upstream provider and link deletion handlers return HTTP 204.
pub async fn delete_no_content(url: &str) -> Result<(), HttpError> {
    request(url, "DELETE", NO_BODY, NO_CONTENT).await
}

pub fn build_url(path: &str, parameters: &[(&str, &str)]) -> Result<String, HttpError> {
    reject_query_credentials(path)?;
    for (key, _) in parameters {
        reject_query_key(key)?;
    }

    let mut url = path.to_string();

    let query_params: Vec<String> = parameters
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect();

    if !query_params.is_empty() {
        url.push('?');
        url.push_str(&query_params.join("&"));
    }

    Ok(url)
}

fn is_mutation_method(method: &str) -> bool {
    matches!(
        method.to_ascii_uppercase().as_str(),
        "POST" | "PUT" | "PATCH" | "DELETE"
    )
}

fn fetch_error_message(error: &str, timed_out: bool) -> String {
    if timed_out {
        format!("request timed out after {REQUEST_TIMEOUT_MS}ms")
    } else {
        error.to_string()
    }
}

fn header_value(headers: Headers, name: &str) -> Option<String> {
    headers.get(name).filter(|value| !value.trim().is_empty())
}

fn retry_after_ms(headers: Headers) -> Option<u64> {
    let value = header_value(headers, "Retry-After")?;
    let trimmed = value.trim();
    if let Some(ms) = trimmed
        .parse::<u64>()
        .ok()
        .and_then(|seconds| seconds.checked_mul(1000))
    {
        return Some(ms);
    }

    let target_ms = js_sys::Date::parse(trimmed);
    if target_ms.is_nan() {
        return None;
    }
    let wait_ms = target_ms - js_sys::Date::now();
    Some(wait_ms.max(0.0) as u64)
}

fn reject_query_credentials(url: &str) -> Result<(), HttpError> {
    let Some(query) = url
        .split_once('?')
        .map(|(_, rest)| rest.split('#').next().unwrap_or(rest))
    else {
        return Ok(());
    };
    for pair in query.split('&') {
        let key = pair.split_once('=').map(|(key, _)| key).unwrap_or(pair);
        reject_query_key(key)?;
    }
    Ok(())
}

fn reject_query_key(key: &str) -> Result<(), HttpError> {
    let decoded = urlencoding::decode(key).unwrap_or_else(|_| key.into());
    if is_sensitive_query_key(&decoded) {
        return Err(HttpError::message(
            "query string authentication material is not allowed",
        ));
    }
    Ok(())
}

fn is_sensitive_query_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SENSITIVE_QUERY_KEYS
        .iter()
        .any(|sensitive| key.contains(sensitive))
}

#[cfg(test)]
mod tests {
    use super::{build_url, format_admin_error, is_mutation_method};

    #[test]
    fn response_contract_rejects_missing_json_even_for_permissive_types() {
        use super::{NO_CONTENT, Success};
        #[derive(Debug, serde::Deserialize)]
        struct Required {
            #[serde(rename = "id")]
            _id: String,
        }
        #[derive(Debug, serde::Deserialize)]
        struct Optional {
            #[serde(rename = "id")]
            _id: Option<String>,
        }
        for error in [
            Success::<Optional>::json(200)
                .parse(204, "", Some("rid".into()), None)
                .unwrap_err(),
            Success::<Required>::json(200)
                .parse(204, "", Some("rid".into()), None)
                .unwrap_err(),
        ] {
            assert_eq!(error.request_id.as_deref(), Some("rid"));
            assert_eq!(error.status, 204);
            assert!(error.message.contains("expected HTTP 200"));
        }
        assert!(NO_CONTENT.parse(204, "", None, None).is_ok());
        assert!(NO_CONTENT.parse(200, "{}", None, None).is_err());
        assert!(NO_CONTENT.parse(204, "null", None, None).is_err());
        let created = Success::<Optional>::json(201);
        assert!(created.parse(201, "{}", None, None).is_ok());
        assert!(created.parse(200, "{}", None, None).is_err());
        assert!(created.parse(201, " ", None, None).is_err());
    }

    #[test]
    fn refresh_replays_exactly_once_with_the_original_mutation_key() {
        use futures_util::FutureExt;
        let keys = std::cell::RefCell::new(Vec::new());
        let result = super::with_refresh(
            Some("original".into()),
            async |key: Option<&str>| {
                keys.borrow_mut().push(key.unwrap().to_owned());
                let mut error = super::HttpError::message("denied");
                error.status = 401;
                Err::<(), _>(error)
            },
            async || true,
        )
        .now_or_never()
        .unwrap();
        assert_eq!(result.unwrap_err().status, 401);
        assert_eq!(*keys.borrow(), ["original", "original"]);
    }

    #[test]
    fn build_url_rejects_query_credentials() {
        assert!(build_url("/_coland/admin/actors", &[("access_token", "secret")]).is_err());
        assert!(build_url("/_coland/admin/actors?token=secret", &[]).is_err());
        assert!(build_url("/_coland/admin/actors?client_secret=secret", &[]).is_err());
        assert!(build_url("/_coland/admin/actors?oauth_code=secret", &[]).is_err());
    }

    #[test]
    fn build_url_appends_query_params() {
        assert_eq!(
            build_url("/_coland/admin/actors", &[("cursor", "c1")]).unwrap(),
            "/_coland/admin/actors?cursor=c1"
        );
    }

    #[test]
    fn mutation_methods_get_idempotency_keys() {
        assert!(is_mutation_method("POST"));
        assert!(is_mutation_method("delete"));
        assert!(!is_mutation_method("GET"));
    }

    #[test]
    fn admin_error_preserves_retry_after() {
        // Canonical Problem Details body; retry_after falls back to the Retry-After
        // header when absent in the body.
        let (_, body) = format_admin_error(
            429,
            r#"{"type":"https://arkret.org/problems/rate_limited","title":"Rate limited","status":429,"detail":"slow down","instance":"r"}"#,
            Some(2000),
        );

        assert_eq!(body.unwrap().retry_after_ms, Some(2000));
    }

    #[test]
    fn admin_error_reads_canonical_code() {
        let (_, body) = format_admin_error(
            403,
            r#"{"type":"https://arkret.org/problems/capability_denied","title":"Capability denied","status":403,"detail":"no","instance":"r"}"#,
            None,
        );
        assert_eq!(body.unwrap().code, "capability_denied");
    }
}
