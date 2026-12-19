use crate::api::client::{NO_BODY, api_client};
use crate::types::*;
use crate::utils::net::error::HttpError;

const SERVER_INFO_PATH: &str = "/_coland/admin/server/info";
const SERVER_DESCRIBE_PATH: &str = "/_arkret/describe";
const SERVER_STATUS_PATH: &str = "/_coland/admin/server/status";
const SERVER_STATS_PATH: &str = "/_coland/admin/server/stats";

pub async fn get_server_info() -> Result<AdminServerInfo, HttpError> {
    api_client(SERVER_INFO_PATH, "GET", NO_BODY).await
}

pub async fn get_server_describe() -> Result<ServerDescribeDocument, HttpError> {
    let document: ServerDescribeDocument = api_client(SERVER_DESCRIBE_PATH, "GET", NO_BODY).await?;
    document
        .validate()
        .map_err(|error| HttpError::message(format!("invalid ServiceDescribe: {error}")))?;
    Ok(document)
}

pub async fn get_server_stats() -> Result<AdminServerStats, HttpError> {
    api_client(SERVER_STATS_PATH, "GET", NO_BODY).await
}

pub async fn get_server_status() -> Result<AdminServerStatus, HttpError> {
    api_client(SERVER_STATUS_PATH, "GET", NO_BODY).await
}

pub async fn get_coland_health() -> Result<HardeningStatus, HttpError> {
    #[derive(serde::Deserialize)]
    struct StationHealth {
        hardening: HardeningStatus,
    }
    let report: StationHealth =
        api_client("/_codmin/upstreams/coland/health", "GET", NO_BODY).await?;
    Ok(report.hardening)
}

pub async fn get_coauth_health() -> Result<coauth_admin_types::health::AuthorityHealth, HttpError> {
    api_client("/_codmin/upstreams/coauth/health", "GET", NO_BODY).await
}
