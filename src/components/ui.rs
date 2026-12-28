//! Shared semantic widgets and owner-bound asynchronous admin operations.
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;

use glory::prelude::*;
use glory::ui::Mounted;

use crate::utils::destructive_reason::destructive_reason_error;
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

pub type View = Box<dyn Widget>;

pub struct Resource<T: Clone + 'static> {
    pub data: Cage<Option<std::result::Result<T, HttpError>>>,
    pub revision: Cage<u64>,
    pub loading: Cage<bool>,
    pub refresh_error: Cage<String>,
}
impl<T: Clone + 'static> Clone for Resource<T> {
    fn clone(&self) -> Self {
        Self {
            data: self.data,
            revision: self.revision,
            loading: self.loading,
            refresh_error: self.refresh_error,
        }
    }
}
impl<T: Clone + 'static> Resource<T> {
    pub fn reload(&self) {
        self.revision.revise(|n| *n = n.wrapping_add(1));
    }
}

pub fn resource<T, F, Fut>(scope: &Scope, loader: F) -> Resource<T>
where
    T: Clone + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = std::result::Result<T, HttpError>> + 'static,
{
    resource_with_retention(scope, loader, false)
}

pub fn resource_retaining<T, F, Fut>(scope: &Scope, loader: F) -> Resource<T>
where
    T: Clone + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = std::result::Result<T, HttpError>> + 'static,
{
    resource_with_retention(scope, loader, true)
}

fn resource_with_retention<T, F, Fut>(scope: &Scope, loader: F, retain: bool) -> Resource<T>
where
    T: Clone + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = std::result::Result<T, HttpError>> + 'static,
{
    let data: Cage<Option<std::result::Result<T, HttpError>>> = scope.cage(None);
    let loading = scope.cage(false);
    let refresh_error = scope.cage(String::new());
    let revision = scope.cage(0u64);
    let generation = Rc::new(Cell::new(0u64));
    let active = Rc::new(RefCell::new(None::<glory::core::TaskToken>));
    let weak = scope.downgrade();
    scope.effect(move || {
        let _ = revision.get();
        if let Some(task) = active.borrow_mut().take() {
            task.cancel();
        }
        let Some(scope) = weak.upgrade() else {
            return;
        };
        let serial = generation.get().wrapping_add(1);
        generation.set(serial);
        loading.revise(|value| *value = true);
        refresh_error.revise(String::clear);
        if !retain {
            data.revise(|value| *value = None);
        }
        let future = loader();
        let generation = generation.clone();
        let weak = scope.downgrade();
        match scope.owner().spawn(async move {
            let result = future.await;
            if weak.upgrade().is_some() && generation.get() == serial {
                loading.revise(|value| *value = false);
                match result {
                    Err(error) if retain && matches!(data.get_untracked(), Some(Ok(_))) => {
                        refresh_error.revise(|value| *value = error_text(&error));
                    }
                    result => data.revise(|value| *value = Some(result)),
                }
            }
        }) {
            Ok(token) => *active.borrow_mut() = Some(token),
            Err(error) => {
                loading.revise(|value| *value = false);
                if retain && matches!(data.get_untracked(), Some(Ok(_))) {
                    refresh_error.revise(|value| *value = error.to_string());
                } else {
                    data.revise(|value| *value = Some(Err(HttpError::message(error.to_string()))))
                }
            }
        }
    });
    Resource {
        data,
        revision,
        loading,
        refresh_error,
    }
}

/// Rebuild only this owned region; fields outside it keep their identity.
pub fn reactive<T: Clone + 'static>(
    source: Cage<T>,
    render: impl Fn(&Scope, T) -> View + 'static,
) -> View {
    let render = Rc::new(render);
    Box::new(
        view()
            .class("admin-reactive-region")
            .style(Style::new().min_width(Length::Px(0.0)))
            .fill(widget(move |scope| {
                let mounted = Rc::new(RefCell::new(None::<Mounted>));
                scope.retain(mounted.clone())?;
                let weak = scope.downgrade();
                let render = render.clone();
                scope.effect(move || {
                    let value = source.get();
                    let Some(parent) = weak.upgrade() else {
                        return;
                    };
                    mounted.borrow_mut().take();
                    let render = render.clone();
                    let next = parent.mount_with(|| {
                        widget(move |child| render(child, value.clone()).build(child))
                    });
                    match next {
                        Ok(next) => *mounted.borrow_mut() = Some(next),
                        Err(error) => log::error!("admin region render failed: {error}"),
                    }
                });
                Ok(())
            })),
    )
}

pub fn resource_view<T: Clone + 'static>(
    _scope: &Scope,
    theme: sapid::Theme,
    source: Resource<T>,
    render: impl Fn(&Scope, T) -> View + 'static,
) -> View {
    let refresh = source.clone();
    let refresh_theme = theme.clone();
    let body = resource_content(_scope, theme, source, render);
    Box::new(
        col().class("resource-panel").fill((
            sapid::button()
                .theme(refresh_theme)
                .label(t("common.refresh"))
                .on_press(move || refresh.reload()),
            body,
        )),
    )
}

pub fn resource_content<T: Clone + 'static>(
    _scope: &Scope,
    theme: sapid::Theme,
    source: Resource<T>,
    render: impl Fn(&Scope, T) -> View + 'static,
) -> View {
    reactive(source.data, move |scope, result| match result {
        None => Box::new(
            view()
                .role(Role::Status)
                .class("loading")
                .fill(text().content(t("common.loading"))),
        ),
        Some(Ok(value)) => render(scope, value),
        Some(Err(error)) => {
            let reload = source.clone();
            Box::new(
                col().class("resource-error").fill((
                    sapid::alert("resource-error")
                        .theme(theme.clone())
                        .severity(sapid::AlertSeverity::Danger)
                        .content(error_text(&error)),
                    sapid::button()
                        .theme(theme.clone())
                        .label(t("common.retry"))
                        .on_press(move || reload.reload()),
                )),
            )
        }
    })
}

pub fn heading(title: impl Into<String>) -> View {
    Box::new(
        text()
            .kind(TextKind::Heading(1))
            .class("admin-page-title")
            .style(
                Style::new()
                    .font_size(24.0)
                    .line_height(32.0)
                    .font_weight(700.0)
                    .margin(Edges::all(0.0)),
            )
            .content(title.into()),
    )
}

pub fn auth_frame(max_width: f64, children: Vec<View>) -> View {
    Box::new(
        view()
            .role(Role::Main)
            .class("auth-page")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .width(Length::Percent(100.0))
                    .max_width(Limit::None)
                    .align(Align::Center)
                    .justify(Justify::Center)
                    .padding(Edges::all(16.0))
                    .margin(Edges::all(0.0)),
            )
            .fill(
                col()
                    .class("auth-content")
                    .style(
                        Style::new()
                            .display(Display::Flex)
                            .flex_direction(FlexDirection::Column)
                            .width(Length::Percent(100.0))
                            .max_width(Limit::Px(max_width))
                            .gap(24.0),
                    )
                    .fill(children),
            ),
    )
}

pub fn auth_brand(theme: sapid::Theme, title: String, subtitle: String, warning: bool) -> View {
    use glory::render::{
        GraphicPoint as Point, GraphicProps, GraphicStroke, PathCommand as Path, StrokeCap,
    };
    let ink = if warning { theme.danger } else { theme.accent };
    let commands = if warning {
        vec![
            Path::Move(Point::new(12., 3.)),
            Path::Line(Point::new(22., 21.)),
            Path::Line(Point::new(2., 21.)),
            Path::Close,
            Path::Move(Point::new(12., 8.)),
            Path::Line(Point::new(12., 14.)),
            Path::Move(Point::new(12., 17.)),
            Path::Line(Point::new(12., 18.)),
        ]
    } else {
        vec![
            Path::Move(Point::new(12., 3.)),
            Path::Line(Point::new(21., 7.)),
            Path::Line(Point::new(20., 14.)),
            Path::Cubic {
                first: Point::new(19., 18.),
                second: Point::new(15., 21.),
                end: Point::new(12., 22.),
            },
            Path::Cubic {
                first: Point::new(9., 21.),
                second: Point::new(5., 18.),
                end: Point::new(4., 14.),
            },
            Path::Line(Point::new(3., 7.)),
            Path::Close,
        ]
    };
    Box::new(
        col()
            .class("auth-brand")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .align(Align::Center)
                    .gap(8.0),
            )
            .fill((
                view()
                    .class("auth-brand-icon")
                    .style(
                        Style::new()
                            .display(Display::Flex)
                            .align(Align::Center)
                            .justify(Justify::Center)
                            .width(Length::Px(64.0))
                            .height(Length::Px(64.0))
                            .radius(32.0)
                            .background(if warning {
                                theme.danger_soft
                            } else {
                                theme.accent_soft
                            }),
                    )
                    .fill(
                        glory::ui::graphic()
                            .style(
                                Style::new()
                                    .width(Length::Px(32.0))
                                    .height(Length::Px(32.0)),
                            )
                            .drawing(GraphicProps {
                                width: 24.,
                                height: 24.,
                                commands,
                                stroke: Some(GraphicStroke {
                                    color: ink,
                                    width: 2.,
                                    cap: StrokeCap::Round,
                                }),
                                ..GraphicProps::default()
                            }),
                    ),
                sapid::title(1)
                    .theme(theme.clone())
                    .class("auth-title")
                    .font_size(24.0)
                    .line_height(32.0)
                    .weight(700.0)
                    .content(title),
                sapid::text()
                    .theme(theme)
                    .class("auth-subtitle")
                    .font_size(14.0)
                    .line_height(20.0)
                    .variant(sapid::TextVariant::Muted)
                    .content(subtitle),
            )),
    )
}

fn error_text(error: &HttpError) -> String {
    let mut parts = vec![error.message.clone()];
    if error.status != 0 {
        parts.push(format!("HTTP {}", error.status));
    }
    if let Some(body) = error.body.as_ref() {
        parts.push(body.code().to_owned());
    }
    if let Some(id) = error.request_id.as_ref() {
        parts.push(format!("request_id: {id}"));
    }
    if let arkret_wire::RetryHint::FloorMs(delay) = error.retry_hint {
        parts.push(format!("retry_after_ms: {delay}"));
    }
    parts.join(" · ")
}

pub fn technical_details(
    theme: sapid::Theme,
    key: impl Into<String>,
    value: &impl serde::Serialize,
) -> View {
    let json = match serde_json::to_string_pretty(value) {
        Ok(value) => value,
        Err(error) => return Box::new(text().content(error.to_string())),
    };
    Box::new(
        sapid::collapsible(key.into())
            .theme(theme.clone())
            .class("technical-details")
            .label(t("detail.technical"))
            .default_open(false)
            .content_policy(sapid::ContentPolicy::KeepMounted)
            .content(move || {
                let copy: View = if json.len() <= glory::render::MAX_CLIPBOARD_BYTES {
                    Box::new(
                        sapid::copy_button()
                            .theme(theme.clone())
                            .label(t("detail.copy_json"))
                            .copied_label(t("detail.copied"))
                            .failed_label(t("detail.copy_failed"))
                            .source(json.clone()),
                    )
                } else {
                    Box::new(text().content(t("detail.manual_copy")))
                };
                col().class("technical-details-body").fill((
                    copy,
                    sapid::text_field()
                        .theme(theme.clone())
                        .class("technical-json")
                        .name(t("detail.complete_json"))
                        .multiline(true)
                        .readonly(true)
                        .value(json.clone()),
                ))
            }),
    )
}

pub fn details(values: Vec<(String, String)>) -> View {
    Box::new(
        col()
            .class("admin-details")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .gap(12.0)
                    .min_width(Length::Px(0.0)),
            )
            .fill(
                values
                    .into_iter()
                    .map(|(label, value)| {
                        row()
                            .class("admin-detail")
                            .style(
                                Style::new()
                                    .display(Display::Flex)
                                    .flex_direction(FlexDirection::Row)
                                    .gap(16.0)
                                    .align(Align::Start),
                            )
                            .fill((
                                text()
                                    .class("detail-label")
                                    .style(
                                        Style::new()
                                            .width(Length::Px(180.0))
                                            .shrink(0.0)
                                            .font_size(14.0)
                                            .line_height(20.0),
                                    )
                                    .content(label),
                                text()
                                    .class("detail-value")
                                    .style(
                                        Style::new()
                                            .min_width(Length::Px(0.0))
                                            .grow(1.0)
                                            .font_size(14.0)
                                            .line_height(20.0)
                                            .white_space(WhiteSpace::PreWrap),
                                    )
                                    .content(value),
                            ))
                    })
                    .collect::<Vec<_>>(),
            ),
    )
}

mod tables;
pub use tables::{compact_action, table, table_widgets};
mod forms;
pub use forms::{Danger, Field, MutationController, action_form, action_form_controlled};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
