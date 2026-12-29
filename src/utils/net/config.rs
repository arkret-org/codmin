pub const DEFAULT_OAUTH_CLIENT_ID: &str = "01GFWR28C4KNE04WG3HKXB7C9R";

fn default_oauth_client_id() -> String {
    DEFAULT_OAUTH_CLIENT_ID.into()
}

static DEPLOYMENT: std::sync::OnceLock<RuntimeConfig> = std::sync::OnceLock::new();

pub fn deployment() -> Option<&'static RuntimeConfig> {
    DEPLOYMENT.get()
}

fn public_origin(raw: &str) -> Option<String> {
    let raw = raw.strip_suffix('/').unwrap_or(raw);
    let (scheme, authority) = raw.split_once("://")?;
    if authority.is_empty()
        || authority.ends_with(':')
        || !authority
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b))
    {
        return None;
    }
    let url = url::Url::parse(raw).ok()?;
    if url.port() == Some(0) {
        return None;
    }
    let host = url.host_str()?;
    if host.is_empty() || host.contains("..") || host.starts_with('.') {
        return None;
    }
    match scheme {
        "https" => {}
        "http" if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => {}
        _ => return None,
    }
    Some(url.origin().ascii_serialization())
}

#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    pub coauth_public_url: String,
    /// Public OAuth client registered at Coauth (a ULID, never a client name).
    #[serde(default = "default_oauth_client_id")]
    pub oauth_client_id: String,
    /// Optional opt-in browser-error telemetry endpoint. When set
    /// AND the operator has flipped `codmin_telemetry_opt_in` in
    /// localStorage, `utils::net::telemetry::report_http_error` posts
    /// structured (no-PII) error events here.
    #[serde(default)]
    pub telemetry_endpoint: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_client_id_defaults_and_overrides_match_coauth_ulids() {
        let cfg: RuntimeConfig =
            serde_json::from_value(serde_json::json!({"coauth_public_url":""})).unwrap();
        assert_eq!(cfg.oauth_client_id, DEFAULT_OAUTH_CLIENT_ID);
        assert!(valid_oauth_client_id(&cfg.oauth_client_id));
        assert!(!valid_oauth_client_id("codmin"));
        assert!(!valid_oauth_client_id("ZZZZZZZZZZZZZZZZZZZZZZZZZZ"));
        let configured = "01KMQE9VZQ33VQT9GP1WA4265X";
        let cfg: RuntimeConfig = serde_json::from_value(
            serde_json::json!({"coauth_public_url":"", "oauth_client_id": configured}),
        )
        .unwrap();
        assert_eq!(cfg.oauth_client_id, configured);
    }

    #[test]
    fn oauth_redirects_require_a_public_origin_or_loopback() {
        for invalid in [
            "javascript:x",
            "http://auth.example",
            "https://user@auth",
            "https://auth/path",
            "https://auth?x",
            "https://auth#x",
            "https://auth:0",
            "https://auth:65536",
            "https://auth\\evil",
            "https:///auth",
        ] {
            assert!(public_origin(invalid).is_none(), "{invalid}");
        }
        for valid in [
            "https://auth.example",
            "http://localhost:8080",
            "http://127.0.0.1",
            "http://[::1]:80",
        ] {
            assert!(public_origin(valid).is_some(), "{valid}");
        }
        assert_eq!(
            public_origin("https://auth.example/").as_deref(),
            Some("https://auth.example")
        );
    }

    #[test]
    fn runtime_config_rejects_misspelled_security_relevant_keys() {
        let error = serde_json::from_value::<RuntimeConfig>(serde_json::json!({
            "coauth_public_url": "https://auth.example",
            "telemetery_endpoint": "https://collector.example"
        }))
        .expect_err("unknown deployment keys must not be silently ignored");
        assert!(error.to_string().contains("telemetery_endpoint"));
    }
}

/// Why `/config.json` could not be turned into a usable runtime config.
/// Surfaced verbatim by the login page so deployment operators see the
/// concrete failure (HTTP, JSON shape, missing field) instead of an
/// empty form that silently fails on the OAuth redirect.
#[derive(Debug, Clone)]
pub enum ConfigLoadError {
    /// `/config.json` did not respond (network error, 404, 5xx).
    Fetch(String),
    /// The response body was not valid JSON or missed required fields.
    Parse(String),
    InvalidCoauthUrl,
    InvalidOAuthClientId,
}

impl std::fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidOAuthClientId => {
                f.write_str("/config.json oauth_client_id must be a ULID")
            }
            Self::Fetch(msg) => write!(f, "Failed to fetch /config.json: {msg}"),
            Self::Parse(msg) => write!(f, "Failed to parse /config.json: {msg}"),
            Self::InvalidCoauthUrl => f.write_str(
                "/config.json requires an HTTPS coauth_public_url origin (HTTP only for loopback)",
            ),
        }
    }
}

pub async fn load_runtime_config(require_oauth: bool) -> Result<(), ConfigLoadError> {
    let deadline = super::deadline::RequestDeadline::new(5_000).map_err(ConfigLoadError::Fetch)?;
    let response = gloo_net::http::Request::get("/config.json")
        .abort_signal(Some(&deadline.signal()))
        .send()
        .await
        .map_err(|e| ConfigLoadError::Fetch(e.to_string()))?;

    if !response.ok() {
        return Err(ConfigLoadError::Fetch(format!(
            "HTTP {}",
            response.status()
        )));
    }

    let mut cfg = response
        .json::<RuntimeConfig>()
        .await
        .map_err(|e| ConfigLoadError::Parse(e.to_string()))?;

    if !cfg.coauth_public_url.is_empty() {
        cfg.coauth_public_url =
            public_origin(&cfg.coauth_public_url).ok_or(ConfigLoadError::InvalidCoauthUrl)?;
    } else if require_oauth {
        return Err(ConfigLoadError::InvalidCoauthUrl);
    }

    if !valid_oauth_client_id(&cfg.oauth_client_id) {
        return Err(ConfigLoadError::InvalidOAuthClientId);
    }

    DEPLOYMENT.get_or_init(|| cfg);
    Ok(())
}

fn valid_oauth_client_id(value: &str) -> bool {
    value.len() == 26
        && value.as_bytes()[0] <= b'7'
        && value
            .bytes()
            .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
}
