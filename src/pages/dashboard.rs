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
    let (version, online) = version_metric(
        info.map(|i| i.server_version.as_str()),
        data.status.as_ref().ok().map(AdminServerStatus::is_ok),
    );
    let (average, count) = crate::utils::net::perf::header_latency();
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
                reachability(online),
                "server",
                online,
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
                average.map(|avg| format!("{avg:.0} ms")).unwrap_or_else(|| "—".into()),
                t("dashboard.api_latency"),
                t("dashboard.header_samples").replace("{count}", &count.to_string()),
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
                .map(|p| p.profile.clone())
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
            (t("dashboard.reachability"), reachability(online)),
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
    describe.extra_str(&["x_coland", "profile_status", "conformance"])
}

/// `GET /_coland/admin/server/status` is a reachability probe: it answers
/// `ok` or it fails the request. It runs no component health checks, so the
/// dashboard reports reachability and never invents a component roll-up.
fn version_metric(version: Option<&str>, probe: Option<bool>) -> (String, bool) {
    (version.unwrap_or("—").to_string(), probe == Some(true))
}

fn reachability(online: bool) -> String {
    if online {
        t("dashboard.server_online")
    } else {
        t("common.unknown")
    }
}

#[cfg(test)]
#[test]
fn only_the_status_probe_can_confirm_reachability() {
    for info in [None, Some("1.0")] {
        for probe in [None, Some(false), Some(true)] {
            let (version, online) = version_metric(info, probe);
            assert_eq!(version, info.unwrap_or("—"));
            assert_eq!(online, probe == Some(true));
            assert_eq!(
                reachability(online) == t("dashboard.server_online"),
                probe == Some(true)
            );
        }
    }
}
