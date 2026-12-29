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

type DescribeFuture =
    futures_util::future::LocalBoxFuture<'static, Result<ServerDescribeDocument, HttpError>>;
type Describe = futures_util::future::Shared<DescribeFuture>;

pub async fn get_server_describe() -> Result<ServerDescribeDocument, HttpError> {
    use futures_util::FutureExt;
    thread_local! {
        static IN_FLIGHT: std::cell::RefCell<Option<futures_util::future::WeakShared<DescribeFuture>>> = const {std::cell::RefCell::new(None)};
    }
    let request: Describe = IN_FLIGHT.with_borrow_mut(|slot| {
        if let Some(request) = slot.as_ref().and_then(|weak| weak.upgrade()) {
            return request;
        }
        let request = fetch_describe().boxed_local().shared();
        *slot = request.downgrade();
        request
    });
    request.await
}

async fn fetch_describe() -> Result<ServerDescribeDocument, HttpError> {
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
    let report: coland_contracts::admin::HealthReport =
        api_client("/_codmin/upstreams/coland/health", "GET", NO_BODY).await?;
    Ok(report.hardening)
}

pub async fn get_coauth_health() -> Result<coauth_admin_types::health::AuthorityHealth, HttpError> {
    api_client("/_codmin/upstreams/coauth/health", "GET", NO_BODY).await
}
