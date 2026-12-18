//! coauth admin user-registration tokens.

use serde::Serialize;

use super::pagination::get_jsonapi_cursor_page;
use crate::api::client::api_client;
use crate::types::CursorPage;
use crate::utils::net::error::HttpError;

const USER_REGISTRATION_TOKENS_PATH: &str = "/_coauth/admin/user-registration-tokens";

#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct CoauthRegistrationToken {
    pub id: String,
    pub token: Option<String>,
    pub uses_allowed: Option<u64>,
    pub uses_completed: u64,
    pub uses_pending: u64,
    pub expires_at: Option<String>,
    pub created_at: Option<String>,
    pub is_revoked: bool,
}

#[derive(Debug, Clone, Serialize)]
struct CreateRegistrationTokenBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    usage_limit: Option<u32>,
}

pub async fn list_registration_tokens(
    after: Option<&str>,
    per_page: u64,
) -> Result<CursorPage<CoauthRegistrationToken>, HttpError> {
    get_jsonapi_cursor_page(
        USER_REGISTRATION_TOKENS_PATH,
        after,
        per_page,
        map_registration_token,
    )
    .await
}

pub async fn create_registration_token(uses_allowed: Option<u64>) -> Result<String, HttpError> {
    let body = CreateRegistrationTokenBody {
        usage_limit: uses_allowed.map(|value| value.min(u32::MAX as u64) as u32),
    };
    let resp: Result<
        coauth_admin_types::SingleOutcome<coauth_admin_types::UserRegistrationToken>,
        _,
    > = crate::api::client::api_created(USER_REGISTRATION_TOKENS_PATH, Some(&body)).await;
    super::created_token(
        resp.map(|r| Some(r.data.attributes.token)),
        "coauth.registration_tokens.incomplete",
    )
}

pub async fn revoke_registration_token(id: &str) -> Result<(), HttpError> {
    let url = format!(
        "/_coauth/admin/user-registration-tokens/{}/revoke",
        urlencoding::encode(id)
    );
    api_client::<coauth_admin_types::SingleOutcome<coauth_admin_types::UserRegistrationToken>, _>(
        &url, "POST", None::<()>,
    )
    .await
    .map(|_| ())
}

fn map_registration_token(
    resource: coauth_admin_types::SingleResource<coauth_admin_types::UserRegistrationToken>,
) -> CoauthRegistrationToken {
    let attrs = resource.attributes;
    let uses_allowed = attrs.usage_limit.map(u64::from);
    let uses_completed = u64::from(attrs.times_used);
    let uses_pending = uses_allowed
        .map(|limit| limit.saturating_sub(uses_completed))
        .unwrap_or_default();
    CoauthRegistrationToken {
        id: resource.id,
        token: Some(attrs.token).filter(|token| !token.is_empty()),
        uses_allowed,
        uses_completed,
        uses_pending,
        expires_at: attrs.expires_at.map(|value| value.format_rfc3339(false)),
        created_at: Some(attrs.created_at.format_rfc3339(false)),
        is_revoked: attrs.revoked_at.is_some(),
    }
}
