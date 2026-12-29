//! Typed Realm organization control API client.

use std::collections::BTreeSet;

use arkret_models_kernel::governance::realm_governance::RealmOrganizationRelationshipList;
use coauth_admin_types::organization_admin::OrganizationControlView;
use futures_util::{StreamExt, stream};

use crate::api::client::{NO_BODY, api_client};
use crate::utils::net::error::HttpError;

#[derive(Clone, Debug)]
pub struct RealmOrganizationAdminView {
    pub relationships: RealmOrganizationRelationshipList,
    pub controls: Vec<OrganizationControlView>,
    /// Organizations that are valid relationship/hint rows but are not
    /// governed by this deployment's Account Authority.
    pub unavailable_control_ids: Vec<String>,
}

pub async fn get_realm_organization_admin_view(
    realm_id: &str,
) -> Result<RealmOrganizationAdminView, HttpError> {
    let relationship_path = format!(
        "/_coland/admin/realms/{}/organizations",
        urlencoding::encode(realm_id)
    );
    let relationships: RealmOrganizationRelationshipList =
        api_client(&relationship_path, "GET", NO_BODY).await?;
    if relationships.realm_id.to_string() != realm_id {
        return Err(HttpError::message(
            "realm organization response did not match the requested realm",
        ));
    }

    let organization_ids: BTreeSet<String> = relationships
        .relationships
        .iter()
        .map(|row| row.organization_id.to_string())
        .collect();

    let mut controls = Vec::new();
    let mut unavailable_control_ids = Vec::new();
    let configured = crate::utils::net::session::has_coauth();
    let mut results = stream::iter(organization_ids)
        .map(|organization_id| async move {
            let result = if configured {
                let path = format!(
                    "/_coauth/admin/organizations/{}",
                    urlencoding::encode(&organization_id)
                );
                Some(api_client::<OrganizationControlView, _>(&path, "GET", NO_BODY).await)
            } else {
                None
            };
            (organization_id, result)
        })
        .buffered(4);
    while let Some((organization_id, result)) = results.next().await {
        let Some(result) = result else {
            unavailable_control_ids.push(organization_id);
            continue;
        };
        match result {
            Ok(view) => controls.push(view),
            Err(error) if error.status == 404 => unavailable_control_ids.push(organization_id),
            Err(error) => return Err(error),
        }
    }

    Ok(RealmOrganizationAdminView {
        relationships,
        controls,
        unavailable_control_ids,
    })
}
