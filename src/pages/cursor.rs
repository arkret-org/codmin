use std::future::Future;

use glory::prelude::*;

use crate::components::ui::{self, Resource, View};
use crate::types::CursorPage;
use crate::utils::i18n::{t, t_str};
use crate::utils::net::error::HttpError;

#[derive(Clone, Copy)]
pub struct PageHistory(Cage<Vec<(Option<String>, usize)>>);
impl PageHistory {
    pub fn new(scope: &Scope) -> Self {
        Self(scope.cage(vec![(None, 0)]))
    }
    pub fn reset(self) {
        self.0.revise(|history| history.truncate(1));
    }
}

pub(super) fn page_navigation(
    next: crate::types::pagination::NextPage,
) -> (Option<String>, String) {
    use crate::types::pagination::NextPage;
    match next {
        NextPage::Cursor(cursor) => (Some(cursor), t("coauth_accounts.page_more")),
        NextPage::End => (None, t("coauth_accounts.page_last")),
        NextPage::Invalid => (None, t("coauth_accounts.page_invalid")),
    }
}

pub fn table<T, F, Fut, R>(
    scope: &Scope,
    theme: sapid::Theme,
    headers: &'static [&'static str],
    empty: &'static str,
    fetch: F,
    render: R,
    history: PageHistory,
) -> (View, Resource<CursorPage<T>>)
where
    T: Clone + 'static,
    F: Fn(Option<String>) -> Fut + 'static,
    Fut: Future<Output = std::result::Result<CursorPage<T>, HttpError>> + 'static,
    R: Fn(&Scope, T, Resource<CursorPage<T>>, ui::MutationController) -> Vec<View> + 'static,
{
    let mutations = ui::MutationController::new(scope);
    let cursors = history.0;
    let data = ui::resource(scope, move || {
        fetch(cursors.get().last().and_then(|(cursor, _)| cursor.clone()))
    });
    let current = data.clone();
    let body = ui::resource_content(scope, theme.clone(), data.clone(), move |scope, page| {
        let history = cursors.get_untracked();
        let start = history.last().map_or(0, |(_, offset)| *offset);
        let end = start + page.data.len();
        let range = if start == end {
            String::new()
        } else {
            format!(" · {}–{end}", start + 1)
        };
        let rows = page
            .data
            .into_iter()
            .map(|row| render(scope, row, current.clone(), mutations.clone()))
            .collect();
        let previous_data = current.clone();
        let next_data = current.clone();
        let (next, page_status) = page_navigation(
            page.next
                .checked(history.iter().filter_map(|(cursor, _)| cursor.as_deref())),
        );
        let paging = Box::new(
            view().class("table-pagination").fill((
                text().class("text-muted").content(format!(
                    "{}{}{}{range}",
                    t_str("coauth_accounts.page_prefix"),
                    history.len(),
                    page_status
                )),
                view().class("pagination-actions").fill((
                    sapid::button()
                        .theme(theme.clone())
                        .size(sapid::Size::Small)
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.previous"))
                        .enabled(history.len() > 1)
                        .on_press(move || {
                            if previous_data.data.get_untracked().is_none()
                                || cursors.get_untracked().len() <= 1
                            {
                                return;
                            }
                            previous_data.data.revise(|value| *value = None);
                            cursors.revise(|value| {
                                value.pop();
                            });
                        }),
                    sapid::button()
                        .theme(theme.clone())
                        .size(sapid::Size::Small)
                        .variant(sapid::ButtonVariant::Secondary)
                        .label(t("common.next"))
                        .enabled(next.is_some())
                        .on_press(move || {
                            if next_data.data.get_untracked().is_none() {
                                return;
                            }
                            if let Some(next) = next.clone() {
                                next_data.data.revise(|value| *value = None);
                                cursors.revise(|value| value.push((Some(next), end)));
                            }
                        }),
                )),
            )),
        ) as View;
        Box::new(view().class("table-panel").fill((
            super::presentation::table(theme.clone(), headers, rows, empty),
            paging,
        )))
    });
    (Box::new(view().class("coauth-list").fill(body)), data)
}
