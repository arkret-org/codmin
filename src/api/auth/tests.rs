#[test]
fn only_explicit_server_admin_grants_access() {
    assert!(!super::has_admin_access(None));
    assert!(!super::has_admin_access(Some(false)));
    assert!(super::has_admin_access(Some(true)));
}

use super::{
    LogoutReport, LogoutStepStatus, SESSION_ACTIVE_KEY, TextResponse, build_oauth_scope,
    classify_cookie_logout, classify_oauth_revoke, classify_principal_logout,
    extract_unsigned_id_token_nonce,
};
use crate::utils::net::error::HttpError;
use crate::utils::security::crypto::base64url_encode;

#[test]
fn oauth_scope_contains_admin_scopes() {
    let scope = build_oauth_scope();
    assert!(scope.contains("urn:coauth:admin"));
    assert!(scope.contains("urn:arkret:admin:*"));
    assert!(!scope.contains("urn:ak:admin"));
}

#[test]
fn session_marker_key_is_non_secret_namespace() {
    assert_eq!(SESSION_ACTIVE_KEY, "session_active");
    assert_ne!(SESSION_ACTIVE_KEY, "access_token");
    assert_ne!(SESSION_ACTIVE_KEY, "refresh_token");
}

#[test]
fn unsigned_id_token_nonce_decoder_reads_the_exchange_binding() {
    let payload = base64url_encode(br#"{"nonce":"n-123"}"#);
    let token = format!("header.{payload}.signature");
    assert_eq!(
        extract_unsigned_id_token_nonce(&token),
        Some("n-123".to_string())
    );
}

#[test]
fn oauth_revoke_failure_is_not_swallowed() {
    let status = classify_oauth_revoke(Ok(TextResponse {
        status: 503,
        text: String::new(),
    }));
    assert_eq!(
        status,
        LogoutStepStatus::Failed("OAuth revoke returned HTTP 503".to_owned())
    );

    let transport = classify_oauth_revoke(Err(HttpError::message("offline")));
    assert!(matches!(transport, LogoutStepStatus::Failed(_)));
}

#[test]
fn principal_logout_requires_explicit_revocation_confirmation() {
    let not_revoked = classify_principal_logout(Ok(TextResponse {
        status: 200,
        text: r#"{"revoked":false}"#.to_owned(),
    }));
    assert!(matches!(not_revoked, LogoutStepStatus::Failed(_)));

    let confirmed = classify_principal_logout(Ok(TextResponse {
        status: 200,
        text: r#"{"revoked":true}"#.to_owned(),
    }));
    assert_eq!(confirmed, LogoutStepStatus::Confirmed);
}

#[test]
fn cookie_logout_requires_typed_success_confirmation() {
    let malformed = classify_cookie_logout(Ok(TextResponse {
        status: 200,
        text: "{}".to_owned(),
    }));
    assert!(matches!(malformed, LogoutStepStatus::Failed(_)));

    let rejected = classify_cookie_logout(Ok(TextResponse {
        status: 200,
        text: r#"{"status":"failed"}"#.to_owned(),
    }));
    assert!(matches!(rejected, LogoutStepStatus::Failed(_)));

    let confirmed = classify_cookie_logout(Ok(TextResponse {
        status: 200,
        text: r#"{"status":"success"}"#.to_owned(),
    }));
    assert_eq!(confirmed, LogoutStepStatus::Confirmed);
}

#[test]
fn unconfirmed_cookie_keeps_marker_gate_closed_and_exposes_retry() {
    let report = LogoutReport {
        principal_logout: LogoutStepStatus::Confirmed,
        oauth_revoke: LogoutStepStatus::Confirmed,
        cookie_logout: LogoutStepStatus::Failed(
            "Browser cookie logout returned HTTP 502".to_owned(),
        ),
    };
    assert!(!report.local_cookie_cleared());
    assert!(report.login_warning_code().is_none());
    assert!(report.retry_message().contains("Retry sign-out"));
    assert!(!super::finalize_logout_report(&report));
}

#[test]
fn confirmed_cookie_allows_local_logout_but_preserves_upstream_warning() {
    let report = LogoutReport {
        principal_logout: LogoutStepStatus::Failed("Station logout returned HTTP 503".to_owned()),
        oauth_revoke: LogoutStepStatus::Failed("OAuth revoke returned HTTP 503".to_owned()),
        cookie_logout: LogoutStepStatus::Confirmed,
    };
    assert!(report.local_cookie_cleared());
    assert_eq!(
        report.login_warning_code().as_deref(),
        Some("principal_logout,oauth_revoke")
    );
}
