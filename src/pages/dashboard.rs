use glory::prelude::*;

use crate::api::server;
use crate::components::ui::{self, View};
use crate::types::{AdminServerInfo, AdminServerStats, AdminServerStatus, ServerDescribeDocument};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;
#[derive(Clone)]
struct DashboardData {
    stats: std::result::Result<AdminServerStats, HttpError>,
    info: std::result::Result<AdminServerInfo, HttpError>,
    describe: std::result::Result<ServerDescribeDocument, HttpError>,
    status: std::result::Result<AdminServerStatus, HttpError>,
}
pub fn page(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let data = ui::resource(scope, || async {
        let (stats, info, describe, status) = futures_util::future::join4(
            server::get_server_stats(),
            server::get_server_info(),
            server::get_server_describe(),
            server::get_server_status(),
        )
        .await;
        Ok(DashboardData {
            stats,
            info,
            describe,
            status,
        })
    });
    let refresh = data.clone();
    let theme_content = theme.clone();
    col().class("admin-page dashboard-page").fill((
        row().class("page-header").fill((
            col().class("page-heading").fill((
                ui::heading(t("dashboard.title")),
                text()
                    .class("page-description")
                    .content(t("dashboard.welcome")),
            )),
            sapid::button()
                .theme(theme.clone())
                .variant(sapid::ButtonVariant::Secondary)
                .size(sapid::Size::Small)
                .label(t("common.refresh"))
                .on_press(move || refresh.reload()),
        )),
        ui::resource_content(scope, theme.clone(), data, move |_, data| {
            dashboard_content(theme_content.clone(), data)
        }),
    ))
}
fn metric(value: String, title: String, subtitle: String, icon: &str, online: bool) -> View {
    Box::new(
        col().class("stat-cell").fill((
            row()
                .class("stat-heading")
                .fill((text().content(title), crate::appearance::icon(icon))),
            text().class("stat-value").content(value),
            text()
                .class(if online {
                    "stat-caption online"
                } else {
                    "stat-caption"
                })
                .content(subtitle),
        )),
    )
}
fn dashboard_content(theme: sapid::Theme, data: DashboardData) -> View {
    let stats = data.stats.as_ref().ok();
    let info = data.info.as_ref().ok();
    let describe = data.describe.as_ref().ok();
    let version = info
        .map(|i| i.server_version.clone())
        .unwrap_or_else(|| "—".into());
    let avg = crate::utils::net::perf::average_latency();
    let mut children: Vec<View> = vec![];
    for (id, error) in [
        ("dashboard-stats-error", data.stats.as_ref().err()),
        ("dashboard-info-error", data.info.as_ref().err()),
        ("dashboard-describe-error", data.describe.as_ref().err()),
        ("dashboard-status-error", data.status.as_ref().err()),
    ] {
        let Some(error) = error else { continue };
        children.push(Box::new(
            sapid::alert(id)
                .theme(theme.clone())
                .severity(sapid::AlertSeverity::Danger)
                .content(error.message.clone()),
        ));
    }
    if describe.is_some_and(|d| d.development_mode) {
        children.push(Box::new(
            sapid::alert("dashboard-development")
                .theme(theme.clone())
                .severity(sapid::AlertSeverity::Warning)
                .content(t("server_status.dev_banner_dashboard")),
        ));
    }
    children.push(Box::new(view().class("dashboard-stats").fill(vec![
            metric(
                version.clone(),
                t("server.version"),
                t("dashboard.server_online"),
                "server",
                info.is_some(),
            ),
            metric(
                stats
                    .map(|s| s.actor_count.to_string())
                    .unwrap_or_else(|| "—".into()),
                t("nav.actors"),
                t("dashboard.total_actors"),
                "users",
                false,
            ),
            metric(
                stats
                    .map(|s| s.realm_count.to_string())
                    .unwrap_or_else(|| "—".into()),
                t("nav.realms"),
                t("dashboard.total_realms"),
                "shield",
                false,
            ),
            metric(
                stats
                    .map(|s| s.active_actor_count.to_string())
                    .unwrap_or_else(|| "—".into()),
                t("dashboard.active_users"),
                t("dashboard.active_actors"),
                "users",
                false,
            ),
            metric(
                stats
                    .map(|s| s.federation_peer_count.to_string())
                    .unwrap_or_else(|| "—".into()),
                t("nav.federation"),
                t("dashboard.federation_peers"),
                "globe",
                false,
            ),
            metric(
                if avg > 0. {
                    format!("{avg:.0}ms")
                } else {
                    "—".into()
                },
                t("dashboard.api_latency"),
                t("dashboard.avg_api_response"),
                "activity",
                false,
            ),
        ])));
    if let Some(info) = info {
        children.push(card(
            theme.clone(),
            t("dashboard.server_info"),
            None,
            vec![
                (t("server.version"), version),
                (
                    t("dashboard.protocol_version"),
                    describe
                        .map(|d| d.protocol_version.to_string())
                        .or_else(|| info.protocol_version.clone())
                        .unwrap_or_else(|| "—".into()),
                ),
                (
                    t("dashboard.server_name"),
                    info.server_name.clone().unwrap_or_else(|| "—".into()),
                ),
            ],
            "metadata-grid three-columns server-summary-grid",
        ));
    }
    let authority = describe.and_then(|d| d.authentication_metadata.account_authority.as_ref());
    let known = |value: Option<String>| value.unwrap_or_else(|| "—".into());
    children.push(card(
        theme.clone(),
        t("server.features"),
        Some(t("dashboard.discovery_source")),
        vec![
            (
                t("dashboard.station_did"),
                known(describe.map(|d| d.service_resolution.did.to_string())),
            ),
            (
                t("dashboard.account_origin"),
                known(authority.map(|a| a.origin.to_string())),
            ),
            (
                t("dashboard.gate_account"),
                known(authority.map(|a| a.gate_account_base_url.clone())),
            ),
            (
                t("dashboard.delegated_resolver"),
                known(describe.map(|d| join_or_dash(&d.delegated_resolvers()))),
            ),
            (
                t("dashboard.supported_profiles"),
                known(describe.map(|d| join_or_dash(&d.supported_profiles))),
            ),
        ],
        "metadata-grid four-columns",
    ));
    let verified = describe
        .map(|d| {
            d.verified_profiles
                .iter()
                .map(|p| p.profile_id.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let interop = describe
        .map(|d| {
            d.interop_surfaces
                .iter()
                .map(|p| p.name.clone())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    children.push(card(
        theme,
        t("dashboard.conformance_status"),
        Some(t("dashboard.conformance_desc")),
        vec![
            (
                t("dashboard.overall_conformance"),
                known(describe.and_then(conformance_level)),
            ),
            (
                t("dashboard.health"),
                health_summary(data.status.as_ref().ok()),
            ),
            (t("dashboard.verified_profiles"), join_or_dash(&verified)),
            (
                t("dashboard.claimed_profiles"),
                describe
                    .map(|d| join_or_dash(&d.supported_profiles))
                    .unwrap_or_else(|| "—".into()),
            ),
            (t("dashboard.interop_surfaces"), join_or_dash(&interop)),
        ],
        "metadata-grid conformance-grid",
    ));
    Box::new(col().class("dashboard-content").fill(children))
}
fn card(
    theme: sapid::Theme,
    title: String,
    description: Option<String>,
    values: Vec<(String, String)>,
    class: &str,
) -> View {
    let mut children: Vec<View> = vec![];
    if let Some(description) = description {
        children.push(Box::new(
            text().class("page-description").content(description),
        ));
    }
    children.push(Box::new(
        view().class(class.to_owned()).fill(
            values
                .into_iter()
                .map(|(label, value)| {
                    col().class("metadata-cell").fill((
                        text().class("metadata-label").content(label),
                        text().class("metadata-value").content(value),
                    ))
                })
                .collect::<Vec<_>>(),
        ),
    ));
    Box::new(
        sapid::card()
            .theme(theme)
            .class("dashboard-card")
            .title(title)
            .fill(children),
    )
}
fn join_or_dash(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_string()
    } else {
        items.join(", ")
    }
}

fn conformance_level(describe: &ServerDescribeDocument) -> Option<String> {
    serde_json::to_value(&describe.limits)
        .ok()
        .and_then(|limits| json_string(&limits, &["profile_status", "conformance"]))
}

/// `GET /_coland/admin/server/status` is a reachability probe: it answers
/// `ok` or it fails the request. It runs no component health checks, so the
/// dashboard reports reachability and never invents a component roll-up.
fn health_summary(status: Option<&AdminServerStatus>) -> String {
    match status {
        Some(status) if status.is_ok() => t("dashboard.health_healthy"),
        Some(_) => t("dashboard.health_issues_detected"),
        None => t("common.unknown"),
    }
}

fn json_string(value: &serde_json::Value, path: &[&str]) -> Option<String> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    current.as_str().map(ToOwned::to_owned)
}
