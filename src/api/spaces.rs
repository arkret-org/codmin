use crate::api::client::{NO_BODY, api_client, build_url};
use crate::types::api::ListResponse;
use crate::types::spaces::{AdminSpaceView, SpaceHierarchy};
use crate::utils::net::error::HttpError;

#[derive(Debug, Clone, Default)]
pub struct AdminSpacePage {
    pub data: Vec<AdminSpaceView>,
    pub next_cursor: Option<String>,
    pub total_count: Option<u64>,
}

pub async fn list_spaces(
    cursor: Option<&str>,
    limit: u64,
    search: &str,
) -> Result<AdminSpacePage, HttpError> {
    let limit_str = limit.max(1).to_string();
    let mut parameters: Vec<(&str, &str)> = vec![("limit", limit_str.as_str())];
    if let Some(cursor) = cursor.filter(|c| !c.is_empty()) {
        parameters.push(("cursor", cursor));
    }
    if !search.trim().is_empty() {
        parameters.push(("search", search.trim()));
    }
    let url = build_url("/_coland/admin/spaces", &parameters)?;
    let resp: ListResponse<AdminSpaceView> = api_client(&url, "GET", NO_BODY).await?;
    Ok(AdminSpacePage {
        data: resp.data,
        next_cursor: resp.next_cursor,
        total_count: resp.total,
    })
}

pub async fn get_space(space_id: &str) -> Result<SpaceHierarchy, HttpError> {
    let path = format!("/_coland/admin/spaces/{}", urlencoding::encode(space_id));
    let tree: SpaceHierarchy = api_client(&path, "GET", NO_BODY).await?;
    if tree.space_id != space_id {
        return Err(HttpError::message(
            "Space hierarchy does not match the selected space",
        ));
    }
    Ok(tree)
}
