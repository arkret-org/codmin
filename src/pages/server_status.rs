use glory::prelude::*;

use crate::api::server;
use crate::components::ui::{self, View};
use crate::types::ServerDescribeDocument;
use crate::utils::i18n::t;

pub fn page(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let info = ui::resource(scope, || async { server::get_server_info().await });
    let describe = ui::resource(scope, || async { server::get_server_describe().await });
    let status = ui::resource(scope, || async { server::get_server_status().await });
    let (refresh_info, refresh_describe, refresh_status) =
        (info.clone(), describe.clone(), status.clone());
    let info_theme = theme.clone();
    let describe_theme = theme.clone();
    let probe_theme = theme.clone();
    col()
        .class("admin-page server-status-page")
        .style(
            Style::new()
                .display(Display::Flex)
                .flex_direction(FlexDirection::Column)
                .gap(24.0),
        )
        .fill((
            row()
                .class("page-header")
                .style(
                    Style::new()
                        .display(Display::Flex)
                        .flex_direction(FlexDirection::Row)
                        .justify(Justify::Between)
                        .align(Align::Start)
                        .gap(16.0),
                )
                .fill((
                    col()
                        .class("page-heading")
                        .style(
                            Style::new()
                                .display(Display::Flex)
                                .flex_direction(FlexDirection::Column)
                                .gap(6.0),
                        )
                        .fill((
                            ui::heading(t("server_status.title")),
                            sapid::text()
                                .theme(theme.clone())
                                .variant(sapid::TextVariant::Muted)
                                .content(t("server_status.subtitle")),
                        )),
                    sapid::button()
                        .theme(theme.clone())
                        .class("page-actions")
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.refresh"))
                        .on_press(move || {
                            refresh_info.reload();
                            refresh_describe.reload();
                            refresh_status.reload();
                        }),
                )),
            ui::resource_content(scope, theme.clone(), info, move |_, info| {
                Box::new(
                    sapid::card()
                        .theme(info_theme.clone())
                        .class("server-info-card")
                        .title(t("server_status.server_info"))
                        .fill(info_grid(
                            info_theme.clone(),
                            vec![
                                (t("server_status.version"), info.server_version),
                                (
                                    t("server_status.protocol_version"),
                                    info.protocol_version.unwrap_or_else(|| "-".into()),
                                ),
                                (
                                    t("server_status.server_name"),
                                    info.server_name.unwrap_or_else(|| "-".into()),
                                ),
                                (
                                    t("server_status.uptime"),
                                    info.uptime
                                        .map(|value| format!("{value}s"))
                                        .unwrap_or_else(|| "-".into()),
                                ),
                            ],
                            "server-info-grid",
                            4,
                        )),
                )
            }),
            col()
                .class("service-descriptions")
                .style(
                    Style::new()
                        .display(Display::Flex)
                        .flex_direction(FlexDirection::Column)
                        .gap(16.0),
                )
                .fill((
                    sapid::title(2)
                        .theme(theme.clone())
                        .font_size(20.0)
                        .weight(600.0)
                        .content(t("server_status.services_title")),
                    ui::resource_content(scope, theme.clone(), describe, move |_, describe| {
                        describe_card(describe_theme.clone(), &describe)
                    }),
                )),
            col()
                .class("node-probe")
                .style(
                    Style::new()
                        .display(Display::Flex)
                        .flex_direction(FlexDirection::Column)
                        .gap(16.0),
                )
                .fill((
                    sapid::title(2)
                        .theme(theme.clone())
                        .font_size(20.0)
                        .weight(600.0)
                        .content(t("server_status.probe_title")),
                    ui::resource_content(scope, theme, status, move |_, status| {
                        Box::new(
                            col()
                                .style(
                                    Style::new()
                                        .display(Display::Flex)
                                        .flex_direction(FlexDirection::Column)
                                        .gap(16.0),
                                )
                                .fill((
                                    row()
                                        .class("server-probe-status-row")
                                        .style(
                                            Style::new()
                                                .display(Display::Flex)
                                                .flex_direction(FlexDirection::Row)
                                                .flex_wrap(glory::style::FlexWrap::Wrap)
                                                .gap(16.0)
                                                .align(Align::Center)
                                                .min_width(Length::Px(0.0)),
                                        )
                                        .fill((
                                            status_badge(
                                                probe_theme.clone(),
                                                if status.is_ok() {
                                                    t("server_status.reachable")
                                                } else {
                                                    t("server_status.unreachable")
                                                },
                                                status.is_ok(),
                                            ),
                                            sapid::text()
                                                .theme(probe_theme.clone())
                                                .variant(sapid::TextVariant::Muted)
                                                .font_size(12.0)
                                                .content(t("server_status.probe_hint")),
                                        )),
                                    info_grid(
                                        probe_theme.clone(),
                                        vec![
                                            (
                                                t("server_status.probe_service_id"),
                                                status.service_id.to_string(),
                                            ),
                                            (t("server_status.probe_storage"), status.storage),
                                            (
                                                t("server_status.probe_checked_by"),
                                                status.checked_by.to_string(),
                                            ),
                                            (
                                                t("server_status.probe_generated_at"),
                                                status.generated_at,
                                            ),
                                            (
                                                t("server_status.probe_realms"),
                                                status.counts.realms.to_string(),
                                            ),
                                            (
                                                t("server_status.probe_accounts"),
                                                status
                                                    .counts
                                                    .accounts
                                                    .map(|value| value.to_string())
                                                    .unwrap_or_else(|| "-".into()),
                                            ),
                                            (
                                                t("server_status.probe_devices"),
                                                status
                                                    .counts
                                                    .devices
                                                    .map(|value| value.to_string())
                                                    .unwrap_or_else(|| "-".into()),
                                            ),
                                        ],
                                        "server-probe-grid",
                                        3,
                                    ),
                                )),
                        )
                    }),
                )),
        ))
}

pub(crate) fn info_grid(
    theme: sapid::Theme,
    values: Vec<(String, String)>,
    class: &str,
    columns: usize,
) -> View {
    Box::new(
        view()
            .class(class.to_string())
            .style(
                Style::new()
                    .display(Display::Grid)
                    .grid_columns(glory::style::GridTracks::Tracks(
                        vec![glory::style::GridTrack::Fr(1.0); columns],
                    ))
                    .gap(16.0)
                    .min_width(Length::Px(0.0)),
            )
            .fill(
                values
                    .into_iter()
                    .map(|(label, value)| {
                        col()
                            .class("server-info-cell")
                            .style(
                                Style::new()
                                    .display(Display::Flex)
                                    .flex_direction(FlexDirection::Column)
                                    .gap(4.0)
                                    .min_width(Length::Px(0.0)),
                            )
                            .fill((
                                sapid::text()
                                    .theme(theme.clone())
                                    .variant(sapid::TextVariant::Muted)
                                    .font_size(12.0)
                                    .content(label),
                                sapid::text()
                                    .theme(theme.clone())
                                    .font_size(14.0)
                                    .weight(600.0)
                                    .class("server-info-value")
                                    .content(value),
                            ))
                    })
                    .collect::<Vec<_>>(),
            ),
    )
}
pub(crate) fn status_badge(theme: sapid::Theme, label: String, ok: bool) -> View {
    Box::new(
        sapid::badge()
            .theme(theme.clone())
            .style(
                Style::new()
                    .color(if ok { theme.success } else { theme.danger })
                    .background(if ok {
                        theme.success_soft
                    } else {
                        theme.danger_soft
                    }),
            )
            .content(label),
    )
}
fn chips(theme: sapid::Theme, label: String, items: Vec<String>, tone: Option<bool>) -> View {
    let chips: Vec<View> = if items.is_empty() {
        vec![Box::new(text().content("-"))]
    } else {
        items
            .into_iter()
            .map(|item| {
                if let Some(ok) = tone {
                    status_badge(theme.clone(), item, ok)
                } else {
                    Box::new(sapid::badge().theme(theme.clone()).content(item)) as View
                }
            })
            .collect()
    };
    Box::new(
        col()
            .class("service-chip-section")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .gap(6.0),
            )
            .fill((
                sapid::text()
                    .theme(theme)
                    .variant(sapid::TextVariant::Muted)
                    .font_size(12.0)
                    .weight(600.0)
                    .content(label),
                row()
                    .style(
                        Style::new()
                            .display(Display::Flex)
                            .flex_direction(FlexDirection::Row)
                            .flex_wrap(glory::style::FlexWrap::Wrap)
                            .gap(6.0),
                    )
                    .fill(chips),
            )),
    )
}
mod discovery;
pub(crate) use discovery::describe_card;
