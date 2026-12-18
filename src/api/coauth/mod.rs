//! coauth admin API client surface.
//!
//! Wire shapes that already live in the shared `coauth-admin-types`
//! crate are imported / re-exported from there. Anything still defined
//! inline here is on the migration list — when the corresponding coauth
//! admin handler graduates to a typed response, lift the struct into
//! `coauth-admin-types` and turn the local copy into a re-export.
//!
//! This module is the public facade; domain submodules remain private and
//! their public items are re-exported here as `crate::api::coauth::X`.

mod accounts;
mod audit_feed;
mod connector_health;
mod notifications;
mod pagination;
mod registration;
mod sessions;
mod upstream;
mod viewer;

pub use accounts::{
    AccountRiskActionExecuteRequestBody, AccountRiskActionProposalRequestBody,
    CoauthAccountSummary, describe_admin_bridge, describe_integration, execute_account_risk_action,
    get_account, get_account_claims, get_account_dids, get_account_risk_history,
    get_account_risk_state, list_accounts_cursor, remove_account_did_binding, revoke_account_claim,
    submit_account_risk_action,
};
pub use audit_feed::{AuditFeedFilter, list_audit_feed};
pub use connector_health::get_connector_health;
pub use notifications::{list_notification_channels, list_notification_templates};
pub use registration::{
    create_registration_token, list_registration_tokens, revoke_registration_token,
};
pub use sessions::{
    create_personal_session, finish_oauth2_session, list_oauth2_sessions, list_personal_sessions,
    regenerate_personal_session, revoke_personal_session,
};
pub use upstream::{
    CreateUpstreamProviderRequest, create_upstream_provider, delete_upstream_link,
    delete_upstream_provider, list_upstream_links, list_upstream_providers,
    toggle_upstream_provider,
};
pub use viewer::get_viewer;

/// A successful POST may already have rotated a credential. Never retry it
/// to recover a missing secret, including when decoding a 201 body failed.
fn created_token(
    result: Result<Option<String>, crate::utils::net::error::HttpError>,
    recovery_key: &str,
) -> Result<String, crate::utils::net::error::HttpError> {
    let mut error = match result {
        Ok(Some(token)) if !token.trim().is_empty() => return Ok(token),
        Ok(_) => crate::utils::net::error::HttpError::message(""),
        Err(error) if error.status == 201 => error,
        Err(error) => return Err(error),
    };
    error.status = 201;
    error.message = crate::utils::i18n::t(recovery_key);
    Err(error)
}

#[cfg(test)]
mod credential_tests {
    use super::created_token;
    use crate::utils::net::error::HttpError;

    #[test]
    fn incomplete_created_responses_never_reveal_or_report_success() {
        for key in [
            "coauth.personal_sessions.incomplete",
            "coauth.registration_tokens.incomplete",
        ] {
            let mut malformed = HttpError::message("decode failed");
            malformed.status = 201;
            for result in [
                Ok(None),
                Ok(Some(String::new())),
                Ok(Some("  ".into())),
                Err(malformed),
            ] {
                let err = created_token(result, key).unwrap_err();
                assert_eq!(err.status, 201);
                assert_ne!(err.message, key);
            }
            assert_eq!(
                created_token(Ok(Some("valid".into())), key).unwrap(),
                "valid"
            );
            let err = created_token(Err(HttpError::message("offline")), key).unwrap_err();
            assert_eq!(err.message, "offline");
        }
    }
}
