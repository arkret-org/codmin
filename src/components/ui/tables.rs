use super::*;

pub fn table(theme: sapid::Theme, headers: Vec<String>, rows: Vec<Vec<String>>) -> View {
    table_content(
        theme,
        headers,
        rows.into_iter().map(|cells| (cells, None)).collect(),
    )
}

pub fn table_widgets(theme: sapid::Theme, headers: Vec<String>, rows: Vec<Vec<View>>) -> View {
    let mut content = Some((theme, headers, rows));
    Box::new(widget(move |scope| {
        let Some((theme, headers, rows)) = content.take() else {
            return Ok(());
        };
        let head =
            sapid::table_head().row(sapid::table_row("head").cells(
                headers.into_iter().enumerate().map(|(index, label)| {
                    sapid::table_header_cell(format!("h{index}")).text(label)
                }),
            ));
        let body = sapid::table_body().rows(rows.into_iter().enumerate().map(|(index, cells)| {
            sapid::table_row(format!("r{index}")).cells(cells.into_iter().enumerate().map(
                |(column, cell)| {
                    let mut cell = Some(cell);
                    sapid::table_cell(format!("c{column}"))
                        .content(move || cell.take().unwrap_or_else(|| Box::new(group())))
                },
            ))
        }));
        view()
            .class("admin-table-scroll")
            .focus(FocusMode::TabStop)
            .style(
                Style::new()
                    .overflow_x(Overflow::Auto)
                    .min_width(Length::Px(0.0)),
            )
            .fill(
                sapid::table(format!("admin-table-{}", scope.id().slot()))
                    .theme(theme)
                    .class("admin-table")
                    .head(head)
                    .body(body),
            )
            .show_in(scope)
    }))
}

fn table_content(
    theme: sapid::Theme,
    headers: Vec<String>,
    rows: Vec<(Vec<String>, Option<View>)>,
) -> View {
    let mut content = Some((theme, headers, rows));
    Box::new(widget(move |scope| {
        let Some((theme, headers, rows)) = content.take() else {
            return Ok(());
        };
        let head = sapid::table_head().row(
            sapid::table_row("head").cells(
                headers
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| sapid::table_header_cell(format!("h{i}")).text(label)),
            ),
        );
        let body =
            sapid::table_body().rows(rows.into_iter().enumerate().map(|(i, (cells, actions))| {
                let mut row = sapid::table_row(format!("r{i}")).cells(
                    cells.into_iter().enumerate().map(|(j, value)| {
                        sapid::table_cell(format!("c{j}"))
                            .content(move || text().content(value.clone()))
                    }),
                );
                if let Some(actions) = actions {
                    let mut actions = Some(actions);
                    row = row.cell(
                        sapid::table_cell("actions")
                            .content(move || actions.take().unwrap_or_else(|| Box::new(group()))),
                    );
                }
                row
            }));
        view()
            .class("admin-table-scroll")
            .focus(FocusMode::TabStop)
            .style(
                Style::new()
                    .overflow_x(Overflow::Auto)
                    .min_width(Length::Px(0.0)),
            )
            .fill(
                sapid::table(format!("admin-table-{}", scope.id().slot()))
                    .theme(theme)
                    .class("admin-table")
                    .head(head)
                    .body(body)
                    .striped(false),
            )
            .show_in(scope)
    }))
}

/// Keep mounted editors stable while giving dense tables a compact action trigger.
pub fn compact_action(theme: sapid::Theme, label: impl Into<String>, content: View) -> View {
    let label = label.into();
    let mut content = Some(content);
    Box::new(widget(move |scope| {
        let Some(content) = content.take() else {
            return Ok(());
        };
        let requested = scope.cage(false);
        let mut content = Some(content);
        view()
            .class("admin-compact-action")
            .fill(
                sapid::dialog(format!("action-{}", scope.id().slot()))
                    .unstyled()
                    .theme(theme.clone())
                    .class("admin-action-dialog")
                    .label(label.clone())
                    .title(label.clone())
                    .close_label(t("common.close"))
                    .content_policy(sapid::ContentPolicy::KeepMounted)
                    .on_open_change(move |open| {
                        if open && !requested.get_untracked() {
                            requested.revise(|ready| *ready = true);
                        }
                    })
                    .content(move || {
                        let editor = RefCell::new(content.take());
                        reactive(requested, move |_, ready| {
                            if ready {
                                editor
                                    .borrow_mut()
                                    .take()
                                    .unwrap_or_else(|| Box::new(group()))
                            } else {
                                Box::new(group())
                            }
                        })
                    }),
            )
            .show_in(scope)
    }))
}
