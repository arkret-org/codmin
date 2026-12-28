use gloo_net::http::{Headers, Request, RequestBuilder};
use serde::Serialize;
use serde::de::DeserializeOwned;
use web_sys::RequestCredentials;

use crate::utils::net::deadline::RequestDeadline;
use crate::utils::net::error::{HttpError, display_error, parse_admin_problem};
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
        retry_after_header: Option<String>,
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
                retry_hint: arkret_wire::RetryHint::Absent,
                retry_after_header,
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
    let deadline = RequestDeadline::new(REQUEST_TIMEOUT_MS).map_err(|e| HttpError {
        message: format!("failed to create request abort controller: {e:?}"),
        status: 0,
        body: None,
        request_id: rid.clone(),
        retry_hint: arkret_wire::RetryHint::Absent,
        retry_after_header: None,
    })?;
    let abort_signal = deadline.signal();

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
                retry_hint: arkret_wire::RetryHint::Absent,
                retry_after_header: None,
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
            retry_hint: arkret_wire::RetryHint::Absent,
            retry_after_header: None,
        })?
    } else {
        builder.build().map_err(|e| HttpError {
            message: e.to_string(),
            status: 0,
            body: None,
            request_id: rid.clone(),
            retry_hint: arkret_wire::RetryHint::Absent,
            retry_after_header: None,
        })?
    };

    let response = request.send().await.map_err(|e| HttpError {
        message: fetch_error_message(&e.to_string(), abort_signal.aborted()),
        status: 0,
        body: None,
        request_id: rid.clone(),
        retry_hint: arkret_wire::RetryHint::Absent,
        retry_after_header: None,
    })?;

    let status = response.status();
    let response_request_id = header_value(response.headers(), HEADER_REQUEST_ID);
    let response_rid = response_request_id.or(rid.clone());
    let retry_after_header = response.headers().get("Retry-After");
    let received_at = arkret_canonical::Timestamp::now();
    perf::record_header_latency(js_sys::Date::now() - start_time);

    let text = response.text().await.map_err(|e| {
        let mut err =
            HttpError::message(fetch_error_message(&e.to_string(), abort_signal.aborted()));
        err.status = status;
        err.request_id = response_rid.clone();
        with_retry_hint(err, retry_after_header.clone(), None, received_at)
    })?;
    drop(deadline);

    if !(200..300).contains(&status) {
        let err = format_admin_error(status, &text, response_rid, retry_after_header, received_at);
        crate::utils::net::telemetry::report_http_error(url, &err);
        return Err(err);
    }

    success.parse(status, &text, response_rid, retry_after_header)
}

fn with_retry_hint(
    mut error: HttpError,
    header: Option<String>,
    problem: Option<&arkret_wire::Problem>,
    received_at: arkret_canonical::Timestamp,
) -> HttpError {
    error.retry_hint = arkret_wire::RetryHint::from_http(
        error.status,
        header.as_deref().map(str::as_bytes),
        problem,
        received_at,
    );
    error.retry_after_header = header;
    if let arkret_wire::RetryHint::FloorMs(ms) = error.retry_hint
        && ms > 0
    {
        error.message.push(' ');
        error.message.push_str(
            &crate::utils::i18n::t("common.retry_after")
                .replace("{seconds}", &ms.div_ceil(1000).to_string()),
        );
    }
    error
}

fn format_admin_error(
    status: u16,
    text: &str,
    request_id: Option<String>,
    header: Option<String>,
    received_at: arkret_canonical::Timestamp,
) -> HttpError {
    let problem = parse_admin_problem(text);
    let message = match &problem {
        Some(body) => display_error(body.code(), status, &body.detail),
        None => display_error("codmin.http_status", status, text),
    };
    let mut error = HttpError::message(message);
    error.status = status;
    error.request_id = request_id;
    let mut error = with_retry_hint(error, header, problem.as_ref(), received_at);
    error.body = problem.map(Box::new);
    error
}

pub(super) async fn with_refresh<T>(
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
    let round = crate::api::auth::RefreshRound::before_request().await?;
    let key = is_mutation_method(method).then(generate_idempotency_key);
    with_refresh(
        key,
        async |key| raw_fetch(url, method, body.clone(), &success, key).await,
        async || round.handle_unauthorized().await,
    )
    .await
}

/// Only an explicit sign-in can establish a new browser session.
pub(super) async fn initial_viewer<T: DeserializeOwned>(url: &str) -> Result<T, HttpError> {
    raw_fetch(url, "GET", None, &Success::json(200), None).await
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
mod tests;
