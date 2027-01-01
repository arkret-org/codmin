use crate::api::client::{NO_BODY, api_client, build_url};
use crate::types::*;
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

const COLLECTION: &str = "/_coland/admin/federation";

/// Coland filters by operation or Realm before paging in ascending operation ID order.
pub async fn list_federation_operations(
    cursor: Option<&str>,
    limit: u64,
    search: &str,
) -> Result<ListResponse<AdminFederationOperation>, HttpError> {
    let limit_str = limit.max(1).to_string();
    let mut parameters = vec![("limit", limit_str.as_str())];
    if let Some(cursor) = cursor.filter(|c| !c.is_empty()) {
        parameters.push(("cursor", cursor));
    }
    if !search.trim().is_empty() {
        parameters.push(("search", search.trim()));
    }
    api_client(&build_url(COLLECTION, &parameters)?, "GET", NO_BODY).await
}

pub async fn get_federation_operation(
    operation_id: &str,
) -> Result<AdminFederationOperation, HttpError> {
    let operation_id = arkret_wire::LocalOperationId::new(operation_id)
        .map_err(|_| HttpError::message(t("federation.not_found")))?;
    let url = build_url(COLLECTION, &[("operation_id", operation_id.as_str())])?;
    let response: ListResponse<AdminFederationOperation> = api_client(&url, "GET", NO_BODY).await?;
    let mut rows = response.data.into_iter();
    match (
        rows.next(),
        rows.next(),
        response.total,
        response.next_cursor,
    ) {
        (Some(row), None, Some(1), None) if row.operation_id == operation_id => Ok(row),
        (None, None, Some(0), None) => Err(HttpError::message(t("federation.not_found"))),
        _ => Err(HttpError::message(t("federation.invalid_detail"))),
    }
}
