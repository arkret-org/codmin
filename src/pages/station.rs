//! Shared presentation for the Station's typed administrative reads.
use std::collections::{BTreeSet, HashSet};
use std::future::Future;
use std::rc::Rc;
use std::result::Result;

use glory::prelude::*;
use serde::Serialize;
use serde_json::Value;

use crate::components::ui::{self, View};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

// Each request keeps the history for its own filters. Normal navigation
// mutates the unique history in place once the request has finished.
#[derive(Clone, Default)]
struct CursorHistory {
    trail: Vec<Rc<str>>,
    seen: HashSet<Rc<str>>,
}

impl CursorHistory {
    fn accepts(&self, next: &str) -> bool {
        crate::types::pagination::NextPage::valid_cursor(next, |key| self.seen.contains(key))
    }

    fn push(&mut self, cursor: String) {
        let cursor: Rc<str> = cursor.into();
        self.seen.insert(cursor.clone());
        self.trail.push(cursor);
    }

    fn pop(&mut self) {
        if let Some(cursor) = self.trail.pop() {
            self.seen.remove(&cursor);
        }
    }
}

#[derive(Clone, Default)]
pub struct Query {
    pub fields: Vec<String>,
    pub page: u64,
    cursors: Rc<CursorHistory>,
}
impl Query {
    pub fn field(&self, index: usize) -> &str {
        self.fields.get(index).map(String::as_str).unwrap_or("")
    }
    pub fn cursor(&self) -> Option<&str> {
        self.cursors.trail.last().map(AsRef::as_ref)
    }
}

type Section = Rc<dyn Fn() -> Result<Value, HttpError>>;
type DocumentView = Rc<dyn Fn(&Scope, sapid::Theme) -> View>;

#[derive(Clone, Default)]
pub struct Document {
    sections: Vec<(String, Section)>,
    pub next_cursor: Option<String>,
    pub numeric: Option<NumericPagination>,
    pub view: Option<DocumentView>,
}
#[derive(Clone, Copy)]
pub struct NumericPagination {
    pub page: u64,
    pub per_page: u64,
    pub total: Option<u64>,
}
impl NumericPagination {
    fn last_page(self) -> Option<u64> {
        self.total
            .map(|total| total.div_ceil(self.per_page.max(1)).max(1))
    }
}
impl Document {
    pub fn view(mut self, render: impl Fn(&Scope, sapid::Theme) -> View + 'static) -> Self {
        self.view = Some(Rc::new(render));
        self
    }
    pub fn section(
        mut self,
        title: impl Into<String>,
        rows: &Rc<impl Serialize + 'static>,
    ) -> Self {
        let rows = rows.clone();
        self.sections.push((
            title.into(),
            Rc::new(move || {
                serde_json::to_value(rows.as_ref()).map_err(|e| HttpError::message(e.to_string()))
            }),
        ));
        self
    }
    pub fn next(mut self, value: Option<String>) -> Self {
        self.next_cursor = value;
        self
    }
    pub fn numeric(mut self, page: u64, per_page: u64, total: Option<u64>) -> Self {
        self.numeric = Some(NumericPagination {
            page,
            per_page: per_page.max(1),
            total,
        });
        self
    }
}

fn jump_to(
    query: Cage<Query>,
    data: Cage<Option<Result<Document, HttpError>>>,
    raw: &str,
) -> Result<bool, String> {
    let target = raw
        .trim()
        .parse::<u64>()
        .map_err(|_| "Enter a positive page number".to_owned())?;
    let numeric = data.with_untracked(|value| {
        value
            .as_ref()
            .and_then(|value| value.as_ref().ok())
            .and_then(|document| document.numeric)
    });
    let Some(numeric) = numeric else {
        return Ok(false);
    };
    let last = numeric
        .last_page()
        .ok_or_else(|| "Direct page selection requires a known total".to_owned())?;
    if !(1..=last).contains(&target) {
        return Err(format!("Page must be between 1 and {last}"));
    }
    if query.with_untracked(|query| query.page == target) {
        return Ok(false);
    }
    data.revise(|value| *value = None);
    query.revise(|query| {
        query.page = target;
        query.cursors = Default::default();
    });
    Ok(true)
}

pub fn path(base: &str, id: &str) -> String {
    format!("{base}/{}", urlencoding::encode(id))
}

/// Preserve structured data as fields and tables, including nested contract fields.
mod document;
use document::export_section;
pub use document::render;

pub fn browse<F, Fut>(
    scope: &Scope,
    theme: sapid::Theme,
    title: String,
    filters: Vec<(&str, &str)>,
    loader: F,
) -> View
where
    F: Fn(Query) -> Fut + 'static,
    Fut: Future<Output = Result<Document, HttpError>> + 'static,
{
    let page_description = description(&title);
    browse_with_description(scope, theme, title, page_description, filters, loader)
}

pub fn browse_with_description<F, Fut>(
    scope: &Scope,
    theme: sapid::Theme,
    title: String,
    page_description: String,
    filters: Vec<(&str, &str)>,
    loader: F,
) -> View
where
    F: Fn(Query) -> Fut + 'static,
    Fut: Future<Output = Result<Document, HttpError>> + 'static,
{
    let has_filters = !filters.is_empty();
    let storage_key = if title == t("nav.realms") {
        Some("codmin.realms.autorefresh")
    } else if title == t("nav.devices") {
        Some("codmin.devices.autorefresh")
    } else {
        None
    };
    let refresh_key = format!(
        "station-refresh-{}",
        filters
            .first()
            .map(|(name, _)| *name)
            .unwrap_or("inventory")
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase()
    );
    let query = scope.cage(Query {
        fields: filters.iter().map(|(_, value)| value.to_string()).collect(),
        page: 1,
        cursors: Default::default(),
    });
    let drafts: Vec<_> = filters
        .iter()
        .map(|(_, value)| scope.cage(value.to_string()))
        .collect();
    let data = ui::resource(scope, move || {
        let state = query.get();
        let history = state.cursors.clone();
        let request = loader(state);
        async move {
            let document = request.await?;
            if let Some(cursor) = &document.next_cursor
                && !history.accepts(cursor)
            {
                return Err(HttpError::message(t("common.invalid_cursor")));
            }
            Ok(document)
        }
    });
    let refresh = data.clone();
    let next_data = data.clone();
    let previous_data = data.clone();
    let export_data = data.clone();
    let render_theme = theme.clone();
    let fields = filters
        .into_iter()
        .zip(drafts.iter().copied())
        .map(|((label, _), value)| {
            col().fill((
                text().class("field-label").content(t(label)),
                sapid::text_field()
                    .theme(theme.clone())
                    .name(t(label))
                    .value(value)
                    .on_value_change(move |next| value.revise(|value| *value = next)),
            ))
        })
        .collect::<Vec<_>>();
    let stored = storage_key
        .and_then(crate::utils::storage::get_item)
        .filter(|value| matches!(value.as_str(), "off" | "30s" | "1m" | "5m"))
        .unwrap_or_else(|| "off".into());
    let refresh_interval = scope.cage(Some(stored));
    #[cfg(target_arch = "wasm32")]
    {
        use std::cell::RefCell;
        use std::rc::Rc;
        let automatic = data.clone();
        let active = Rc::new(RefCell::new(None::<glory::core::TaskToken>));
        let weak = scope.downgrade();
        scope.effect(move || {
            if let Some(token) = active.borrow_mut().take() {
                token.cancel();
            }
            let milliseconds = match refresh_interval.get().as_deref() {
                Some("30s") => 30_000,
                Some("1m") => 60_000,
                Some("5m") => 300_000,
                _ => return,
            };
            let Some(scope) = weak.upgrade() else {
                return;
            };
            let reload = automatic.clone();
            if let Ok(token) = scope.owner().spawn(async move {
                loop {
                    gloo_timers::future::TimeoutFuture::new(milliseconds).await;
                    reload.reload();
                }
            }) {
                *active.borrow_mut() = Some(token);
            }
        });
    }
    let previous_ready = data.data;
    let previous_enabled =
        scope.bond(move || query.get().page > 1 && previous_ready.with(Option::is_some));
    let next_enabled = data.data.map(|data| {
        data.as_ref().is_some_and(|result| {
            result.as_ref().is_ok_and(|value| {
                match value.numeric.and_then(NumericPagination::last_page) {
                    Some(last) => value.numeric.is_some_and(|numeric| numeric.page < last),
                    None => value.next_cursor.is_some(),
                }
            })
        })
    });
    let page_data = data.data;
    let jump = scope.cage(String::new());
    let jump_error = scope.cage(String::new());
    let numeric_available = page_data.map(|value| {
        value.as_ref().is_some_and(|result| {
            result
                .as_ref()
                .is_ok_and(|document| document.numeric.is_some())
        })
    });
    let numeric_status = page_data.map(|value| {
        value
            .as_ref()
            .and_then(|value| value.as_ref().ok())
            .and_then(|document| document.numeric)
            .map_or_else(String::new, |numeric| {
                match (numeric.total, numeric.last_page()) {
                    (Some(total), Some(last)) => format!(
                        "Total: {total}; page {} of {last}; {} per page",
                        numeric.page, numeric.per_page
                    ),
                    _ => format!(
                        "Page {}; total unavailable; {} per page",
                        numeric.page, numeric.per_page
                    ),
                }
            })
    });
    let jump_enabled = page_data.map(|value| {
        value.as_ref().is_some_and(|value| {
            value.as_ref().is_ok_and(|document| {
                document
                    .numeric
                    .and_then(NumericPagination::last_page)
                    .is_some()
            })
        })
    });
    let jump_theme = theme.clone();
    let numeric_controls = when(numeric_available, move || {
        row().class("numeric-pagination").fill((
            text().content(numeric_status),
            sapid::text_field()
                .theme(jump_theme.clone())
                .name("Page number")
                .value(jump)
                .on_value_change(move |value| jump.revise(|old| *old = value)),
            sapid::button()
                .theme(jump_theme.clone())
                .label("Go to page")
                .enabled(jump_enabled)
                .on_press(
                    move || match jump_to(query, page_data, &jump.get_untracked()) {
                        Ok(_) => jump_error.revise(String::clear),
                        Err(error) => jump_error.revise(|value| *value = error),
                    },
                ),
            text().content(jump_error),
        ))
    });
    let filter_action: View = if has_filters {
        Box::new(
            sapid::button()
                .theme(theme.clone())
                .label("Apply filters")
                .on_press(move || {
                    query.revise(|query| {
                        query.fields = drafts.iter().map(|value| value.get()).collect();
                        query.page = 1;
                        query.cursors = Default::default();
                    });
                }),
        )
    } else {
        Box::new(group())
    };
    Box::new(
        col().class("station-page").fill((
            col().class("page-header").fill((
                ui::heading(title),
                text().class("page-description").content(page_description),
            )),
            row().class("list-toolbar").fill((
                row().class("filter-fields").fill(fields),
                row().class("toolbar-actions").fill((
                    filter_action,
                    sapid::button()
                        .theme(theme.clone())
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.refresh"))
                        .on_press(move || refresh.reload()),
                    sapid::button()
                        .theme(theme.clone())
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.export_csv"))
                        .on_press(move || {
                            if let Some(Ok(document)) = export_data.data.get_untracked() {
                                for (name, section) in document.sections {
                                    match section() {
                                        Ok(value) => export_section(&name, value),
                                        Err(error) => export_data
                                            .refresh_error
                                            .revise(|msg| *msg = error.message),
                                    }
                                }
                            }
                        }),
                    sapid::native_select(refresh_key)
                        .theme(theme.clone())
                        .label(t("common.auto_refresh"))
                        .value(refresh_interval)
                        .options([
                            sapid::select_option("off", "Off"),
                            sapid::select_option("30s", "30s"),
                            sapid::select_option("1m", "1m"),
                            sapid::select_option("5m", "5m"),
                        ])
                        .on_value_change(move |value| {
                            let value = value
                                .filter(|value| {
                                    matches!(value.as_str(), "off" | "30s" | "1m" | "5m")
                                })
                                .unwrap_or_else(|| "off".into());
                            if let Some(key) = storage_key {
                                crate::utils::storage::set_item(key, &value);
                            }
                            refresh_interval.revise(|current| *current = Some(value));
                        }),
                )),
            )),
            ui::resource_content(scope, theme.clone(), data.clone(), move |_, document| {
                render(render_theme.clone(), document)
            }),
            row().class("table-pagination").fill((
                numeric_controls,
                row().class("pagination-actions").fill((
                    sapid::button()
                        .theme(theme.clone())
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.previous"))
                        .enabled(previous_enabled)
                        .on_press(move || {
                            if query.with_untracked(|query| query.page <= 1)
                                || !previous_data.data.with_untracked(Option::is_some)
                            {
                                return;
                            }
                            previous_data.data.revise(|value| *value = None);
                            query.revise(|query| {
                                query.page -= 1;
                                Rc::make_mut(&mut query.cursors).pop();
                            });
                        }),
                    text().content(query.map(|query| format!("Page {}", query.page))),
                    sapid::button()
                        .theme(theme)
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.next"))
                        .enabled(next_enabled)
                        .on_press(move || {
                            let next = next_data.data.with_untracked(|value| {
                                let document = value.as_ref()?.as_ref().ok()?;
                                if let Some(numeric) = document.numeric {
                                    if numeric.last_page().is_some_and(|last| numeric.page >= last)
                                    {
                                        return None;
                                    }
                                    if numeric.last_page().is_none()
                                        && document.next_cursor.is_none()
                                    {
                                        return None;
                                    }
                                    Some(None)
                                } else {
                                    document.next_cursor.clone().map(Some)
                                }
                            });
                            if let Some(next) = next {
                                next_data.data.revise(|value| *value = None);
                                query.revise(|query| {
                                    query.page += 1;
                                    if let Some(cursor) = next {
                                        Rc::make_mut(&mut query.cursors).push(cursor);
                                    } else {
                                        query.cursors = Default::default();
                                    }
                                });
                            }
                        }),
                )),
            )),
        )),
    )
}

fn description(title: &str) -> String {
    for (key, description) in [
        ("nav.actors", "actors.description"),
        ("nav.devices", "devices.subtitle"),
        ("nav.realms", "realms.description"),
        ("nav.spaces", "spaces.description"),
        ("nav.federation", "federation.subtitle"),
        ("federation.title", "federation.subtitle"),
        ("handles.title", "handles.description"),
        ("nav.invite_tokens", "invite_tokens.description"),
    ] {
        if title == t(key) {
            let value = t(description);
            return if value == description {
                String::new()
            } else {
                value
            };
        }
    }
    String::new()
}
pub fn selection(title: &str) -> View {
    Box::new(
        col().class("selection-required").fill((
            crate::appearance::icon("layers"),
            ui::heading(t("selection_required.title").replace("{kind}", title)),
            text()
                .class("page-description")
                .content(t("selection_required.description").replace("{kind}", title)),
        )),
    )
}
pub fn placeholder(id: &str) -> bool {
    id.trim().is_empty() || matches!(id, "selected" | "select" | "_" | ":realm_id")
}

pub fn suffix(id: &str) -> String {
    let mut chars = id.chars().rev().take(4).collect::<Vec<_>>();
    chars.reverse();
    chars.into_iter().collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
