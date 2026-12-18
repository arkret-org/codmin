//! coauth admin accounts: summary/detail, managed DID bindings, claims,
//! session grants and the risk-action lifecycle.

use arkret_identifiers::DidCoreId;
use coauth_admin_types::{
    AdminAccountAttributes, AdminAccountClaimsOutcome, AdminAccountDidBindingsOutcome,
    AdminBridgeDescribe, IntegrationManifest, SingleOutcome, SingleResource,
};
use serde::{Deserialize, Serialize};

use super::pagination::get_jsonapi_cursor_page_with_query;
use crate::api::client::{NO_BODY, api_client};
use crate::types::CursorPage;
use crate::utils::net::error::HttpError;

const ACCOUNTS_PATH: &str = "/_coauth/admin/accounts";
const BRIDGE_DESCRIBE_PATH: &str = "/_coauth/admin/bridge/describe";
const COAUTH_INTEGRATION_DESCRIBE_PATH: &str = "/_coauth/account/integration/describe";

#[derive(Debug, Clone, Serialize)]
#[non_exhaustive]
pub struct CoauthAccountSummary {
    pub id: String,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub primary_principal_id: Option<DidCoreId>,
    pub is_locked: bool,
    pub is_deactivated: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl CoauthAccountSummary {
    pub fn lifecycle_label(&self) -> &'static str {
        if self.is_deactivated {
            "Deactivated"
        } else if self.is_locked {
            "Locked"
        } else {
            "Active"
        }
    }
}

pub use coauth_admin_types::{
    AccountRiskActionCurrentOutcome, AccountRiskActionExecuteRequestBody,
    AccountRiskActionHistoryOutcome, AccountRiskActionProposalOutcome,
    AccountRiskActionProposalRequestBody, AccountRiskActionTransitionRecord,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CoauthAccountRiskActionExecute {
    pub state_record_id: String,
    pub proposal_id: String,
    pub account_id: String,
    pub action: String,
    pub ticket: Option<String>,
    pub previous_state: String,
    pub execution_state: String,
    pub mutation_kind: String,
    pub state_revision: u64,
    pub transition_kind: String,
    pub executed_at: String,
    pub execution_note: Option<String>,
    pub account: coauth_admin_types::SingleOutcome<coauth_admin_types::AdminAccountAttributes>,
    pub allowed_next_transitions: Vec<String>,
}

/// Cursor-paginated account list. The caller passes back the opaque
/// `page[after]` value it received from the prior page's `links.next`.
///
/// `filter[search]` is the only free-text filter in coauth's account-list
/// contract. Pagination always goes through the shared JSON:API helper.
pub async fn list_accounts_cursor(
    cursor: Option<&str>,
    limit: u64,
    search: &str,
) -> Result<CursorPage<CoauthAccountSummary>, HttpError> {
    let search = search.trim();
    let query = [("filter[search]", search)];
    get_jsonapi_cursor_page_with_query(
        ACCOUNTS_PATH,
        cursor,
        limit,
        &query,
        map_admin_account_summary_resource,
    )
    .await
}

async fn account_get<T: serde::de::DeserializeOwned>(
    id: &str,
    suffix: &str,
) -> Result<T, HttpError> {
    let url = format!("{ACCOUNTS_PATH}/{}{suffix}", urlencoding::encode(id));
    api_client(&url, "GET", NO_BODY).await
}

fn check_account(matches: bool) -> Result<(), HttpError> {
    if matches {
        Ok(())
    } else {
        Err(HttpError::message(
            "Account response does not match the selected account",
        ))
    }
}

pub async fn get_account(id: &str) -> Result<CoauthAccountSummary, HttpError> {
    let summary: SingleOutcome<AdminAccountAttributes> = account_get(id, "").await?;
    check_account(summary.data.id == id)?;
    Ok(map_admin_account_summary_resource(summary.data))
}

pub async fn get_account_dids(id: &str) -> Result<AdminAccountDidBindingsOutcome, HttpError> {
    let bindings: AdminAccountDidBindingsOutcome = account_get(id, "/dids").await?;
    check_account(bindings.data.iter().all(|row| row.account_id == id))?;
    Ok(bindings)
}

pub async fn get_account_claims(id: &str) -> Result<AdminAccountClaimsOutcome, HttpError> {
    let claims: AdminAccountClaimsOutcome = account_get(id, "/claims").await?;
    check_account(
        claims
            .data
            .iter()
            .all(|row| row.account_id.as_deref().is_none_or(|owner| owner == id)),
    )?;
    Ok(claims)
}

pub async fn get_account_risk_state(
    id: &str,
) -> Result<AccountRiskActionCurrentOutcome, HttpError> {
    let current: SingleOutcome<AccountRiskActionCurrentOutcome> =
        account_get(id, "/risk-action/current").await?;
    let state = current.data.attributes;
    check_account(state.account_id == id)?;
    if state.lifecycle_state.trim().is_empty() {
        return Err(HttpError::message("Missing risk action lifecycle state"));
    }
    Ok(state)
}

pub async fn get_account_risk_history(
    id: &str,
) -> Result<Vec<AccountRiskActionTransitionRecord>, HttpError> {
    let history: AccountRiskActionHistoryOutcome = account_get(id, "/risk-action/history").await?;
    check_account(history.data.iter().all(|row| row.account_id == id))?;
    Ok(history.data)
}

pub async fn describe_admin_bridge() -> Result<AdminBridgeDescribe, HttpError> {
    api_client(BRIDGE_DESCRIBE_PATH, "GET", NO_BODY).await
}

pub async fn describe_integration() -> Result<IntegrationManifest, HttpError> {
    api_client(COAUTH_INTEGRATION_DESCRIBE_PATH, "GET", NO_BODY).await
}

/// Remove a managed DID binding from an account. The DID is part of the
/// path so the request body is empty.
pub async fn remove_account_did_binding(account_id: &str, did: &str) -> Result<(), HttpError> {
    let url = format!(
        "/_coauth/admin/accounts/{}/dids/{}",
        urlencoding::encode(account_id),
        urlencoding::encode(did),
    );
    api_client::<AdminAccountDidBindingsOutcome, _>(&url, "DELETE", NO_BODY)
        .await
        .map(|_| ())
}

/// Revoke a single claim by its record ULID.
pub async fn revoke_account_claim(claim_id: &str, reason: &str) -> Result<(), HttpError> {
    let url = format!(
        "/_coauth/admin/claims/{}/revoke",
        urlencoding::encode(claim_id),
    );
    if let Some(key) = crate::utils::destructive_reason::destructive_reason_error(reason, true) {
        return Err(HttpError::message(key));
    }
    let body = serde_json::json!({"reason":reason.trim()});
    crate::api::client::api_confirm(&url, "POST", Some(body), |value| {
        value["id"].is_string() && value["status"] == "revoked"
    })
    .await
}

pub async fn submit_account_risk_action(
    id: &str,
    draft: &AccountRiskActionProposalRequestBody,
) -> Result<AccountRiskActionProposalOutcome, HttpError> {
    let url = format!(
        "/_coauth/admin/accounts/{}/risk-action",
        urlencoding::encode(id)
    );
    // The draft is `coauth_admin_types`' own request-body type, so it is
    // already the exact shape coauth deserializes.
    api_client(&url, "POST", Some(draft)).await
}

pub async fn execute_account_risk_action(
    id: &str,
    proposal_id: &str,
    draft: &AccountRiskActionExecuteRequestBody,
) -> Result<CoauthAccountRiskActionExecute, HttpError> {
    let url = format!(
        "/_coauth/admin/accounts/{}/risk-action/{}/execute",
        urlencoding::encode(id),
        urlencoding::encode(proposal_id)
    );
    api_client(&url, "POST", Some(draft)).await
}

fn map_admin_account_summary_resource(
    resource: SingleResource<AdminAccountAttributes>,
) -> CoauthAccountSummary {
    let attributes = resource.attributes;
    let is_locked = attributes.status.is_locked();
    let is_deactivated = attributes.status.is_deactivated();
    let primary_principal_id = attributes.effective_primary_id().cloned();
    CoauthAccountSummary {
        id: resource.id,
        username: Some(attributes.handle),
        display_name: attributes.display_name,
        avatar_url: attributes.avatar_url,
        primary_principal_id,
        is_locked,
        is_deactivated,
        created_at: attributes.created_at.map(|t| t.format_rfc3339(false)),
        updated_at: attributes.updated_at.map(|t| t.format_rfc3339(false)),
    }
}
