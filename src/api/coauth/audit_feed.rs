//! coauth admin audit feed.

use coauth_admin_types::{AuditEntry, AuditFeedOutcome};

use crate::api::client::{NO_BODY, api_client, build_url};
use crate::types::CursorPage;
use crate::utils::net::error::HttpError;

const AUDIT_FEED_PATH: &str = "/_coauth/admin/audit-feed";

/// Filters supported by `/_coauth/admin/audit-feed`. Empty fields are dropped
/// before encoding.
#[derive(Debug, Clone, Default)]
pub struct AuditFeedFilter {
    pub actor_user_id: Option<String>,
    pub target_type: Option<String>,
}

impl AuditFeedFilter {
    fn into_query(self) -> Vec<(&'static str, String)> {
        [
            ("admin_user_id", self.actor_user_id),
            ("resource_type", self.target_type),
        ]
        .into_iter()
        .filter_map(|(k, v)| {
            v.map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(|s| (k, s))
        })
        .collect()
    }
}

fn audit_url(cursor: Option<&str>, filter: AuditFeedFilter) -> Result<String, HttpError> {
    let query = filter.into_query();
    let mut parameters = vec![("limit", "25")];
    if let Some(cursor) = cursor {
        parameters.push(("cursor", cursor));
    }
    parameters.extend(query.iter().map(|(key, value)| (*key, value.as_str())));
    build_url(AUDIT_FEED_PATH, &parameters)
}

pub async fn list_audit_feed(
    cursor: Option<&str>,
    filter: AuditFeedFilter,
) -> Result<CursorPage<AuditEntry>, HttpError> {
    let url = audit_url(cursor, filter)?;
    let resp: AuditFeedOutcome = api_client(&url, "GET", NO_BODY).await?;
    Ok(CursorPage {
        data: resp.data,
        next: resp
            .next_cursor
            .map(crate::types::pagination::NextPage::Cursor)
            .unwrap_or_default(),
        total: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_pages_keep_the_exact_filter_and_escape_the_opaque_cursor() {
        let filter = AuditFeedFilter {
            actor_user_id: Some(" actor ".into()),
            target_type: Some("account".into()),
        };
        let first = audit_url(None, filter.clone()).unwrap();
        let next = audit_url(Some("a+/="), filter).unwrap();
        assert_eq!(
            first,
            "/_coauth/admin/audit-feed?limit=25&admin_user_id=actor&resource_type=account"
        );
        assert_eq!(
            next,
            "/_coauth/admin/audit-feed?limit=25&cursor=a%2B%2F%3D&admin_user_id=actor&resource_type=account"
        );
    }
}
