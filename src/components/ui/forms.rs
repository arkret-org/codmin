use super::*;

mod fields;
pub use fields::Field;
use fields::FieldKind;

#[derive(Clone)]
pub struct Danger {
    pub phrase: String,
    pub target: String,
    pub impact: String,
    pub recovery: String,
    pub required_reason: bool,
    pub show_reason: bool,
}

/// A mutation belongs to the page, while its editor may belong to a refreshed row.
#[derive(Clone)]
pub struct MutationController {
    owner: glory::ui::WeakScope,
    states: Rc<RefCell<std::collections::BTreeMap<String, MutationState>>>,
}
#[derive(Clone)]
struct MutationState {
    owner: glory::ui::WeakScope,
    busy: Cage<bool>,
    message: Cage<String>,
}
impl MutationController {
    pub fn new(page: &Scope) -> Self {
        Self {
            owner: page.downgrade(),
            states: Rc::default(),
        }
    }
    fn state(&self, key: String) -> MutationState {
        let mut states = self.states.borrow_mut();
        states
            .entry(key)
            .or_insert_with(|| {
                let owner = self.owner.upgrade().expect("mutation page is alive");
                MutationState {
                    owner: self.owner.clone(),
                    busy: owner.cage(false),
                    message: owner.cage(String::new()),
                }
            })
            .clone()
    }
}
impl Danger {
    pub fn new(phrase: impl Into<String>) -> Self {
        Self {
            phrase: phrase.into(),
            target: String::new(),
            impact: t("dangerous_action.review_impact"),
            recovery: t("dangerous_action.review_recovery"),
            required_reason: true,
            show_reason: true,
        }
    }
    pub fn context(
        mut self,
        target: impl Into<String>,
        impact_key: &str,
        recovery_key: &str,
    ) -> Self {
        self.target = target.into();
        self.impact = t(impact_key);
        self.recovery = t(recovery_key);
        self
    }
    pub fn without_reason(mut self) -> Self {
        self.required_reason = false;
        self.show_reason = false;
        self
    }
}

pub fn action_form<F, Fut>(
    scope: &Scope,
    theme: sapid::Theme,
    label: impl Into<String>,
    fields: Vec<Field>,
    danger: Option<Danger>,
    submit: F,
    on_success: impl Fn() + 'static,
) -> View
where
    F: Fn(std::collections::BTreeMap<&'static str, String>) -> Fut + 'static,
    Fut: Future<Output = std::result::Result<(), HttpError>> + 'static,
{
    action_form_controlled(
        scope,
        &MutationController::new(scope),
        "action",
        theme,
        label,
        fields,
        danger,
        submit,
        on_success,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "Row and page ownership stay explicit beside the typed form callbacks"
)]
pub fn action_form_controlled<F, Fut>(
    _scope: &Scope,
    controller: &MutationController,
    key: impl Into<String>,
    theme: sapid::Theme,
    label: impl Into<String>,
    fields: Vec<Field>,
    danger: Option<Danger>,
    submit: F,
    on_success: impl Fn() + 'static,
) -> View
where
    F: Fn(std::collections::BTreeMap<&'static str, String>) -> Fut + 'static,
    Fut: Future<Output = std::result::Result<(), HttpError>> + 'static,
{
    let controller = controller.clone();
    let mut inputs = Some((
        key.into(),
        theme,
        label.into(),
        fields,
        danger,
        submit,
        on_success,
    ));
    Box::new(widget(move |scope| {
        let (key, theme, label, fields, danger, submit, on_success) =
            inputs.take().ok_or(glory::ui::Error::Gone)?;
        mount_form(
            scope,
            controller.state(key),
            theme,
            label,
            fields,
            danger,
            submit,
            on_success,
        )
        .show_in(scope)
    }))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Form inputs are consumed once at first mount"
)]
fn mount_form<F, Fut>(
    scope: &Scope,
    state: MutationState,
    theme: sapid::Theme,
    label: String,
    fields: Vec<Field>,
    danger: Option<Danger>,
    submit: F,
    on_success: impl Fn() + 'static,
) -> View
where
    F: Fn(std::collections::BTreeMap<&'static str, String>) -> Fut + 'static,
    Fut: Future<Output = std::result::Result<(), HttpError>> + 'static,
{
    static NEXT_FORM: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let instance = NEXT_FORM.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let values: Vec<_> = fields
        .iter()
        .map(|field| scope.cage(field.initial.clone()))
        .collect();
    let phrase = scope.cage(String::new());
    let reason = scope.cage(String::new());
    let wildcard_values: Vec<_> = fields
        .iter()
        .zip(&values)
        .filter(|(field, _)| field.wildcard_reference)
        .map(|(_, value)| *value)
        .collect();
    let reviewed = scope.cage(false);
    let selectors = wildcard_values.clone();
    scope.effect(move || {
        for value in &selectors {
            let _ = value.get();
        }
        reviewed.revise(|v| *v = false);
    });
    let selectors = wildcard_values.clone();
    let review_required = scope.bond(move || {
        selectors.iter().any(|v| {
            let value = v.get();
            value.trim().is_empty() || value.trim() == "*"
        })
    });
    let busy = state.busy;
    let message = state.message;
    let baseline = scope.cage(
        values
            .iter()
            .map(|value| value.get_untracked())
            .collect::<Vec<_>>(),
    );
    let tracked_values = values.clone();
    crate::utils::drafts::track(scope, move || {
        use crate::utils::drafts::State;
        if busy.get_untracked() {
            return State::Busy;
        }
        if tracked_values
            .iter()
            .map(|value| value.get_untracked())
            .collect::<Vec<_>>()
            != baseline.get_untracked()
            || !phrase.get_untracked().is_empty()
            || !reason.get_untracked().is_empty()
            || reviewed.get_untracked()
        {
            State::Unsaved
        } else {
            State::Clean
        }
    });
    let keys: Vec<_> = fields.iter().map(|field| field.key).collect();
    assert!(
        !keys.contains(&"reason")
            && keys.iter().collect::<std::collections::HashSet<_>>().len() == keys.len(),
        "duplicate or reserved form key"
    );
    let kinds: Vec<_> = fields.iter().map(|field| field.kind).collect();
    let children: Vec<View> = fields
        .into_iter()
        .zip(values.iter().copied())
        .enumerate()
        .map(|(index, (field, value))| {
            let label = field.label.clone();
            let field_theme = theme.clone();
            let validation = field.kind;
            Box::new(
                sapid::field(format!("action-field-{instance:x}-{index}"))
                    .theme(theme.clone())
                    .class("admin-field")
                    .style(
                        Style::new()
                            .display(Display::Flex)
                            .flex_direction(FlexDirection::Column)
                            .width(Length::Px(240.0))
                            .max_width(Limit::Percent(100.0))
                            .grow(1.0)
                            .min_width(Length::Px(0.0))
                            .gap(6.0),
                    )
                    .label(field.label)
                    .description(field.hint)
                    .error(value.map(move |current| validation.error(current)))
                    .control(move |control| -> View {
                        match field.kind {
                            FieldKind::Boolean => Box::new(
                                sapid::checkbox()
                                    .theme(field_theme.clone())
                                    .field(control)
                                    .checked(value.map(|v| v == "true"))
                                    .on_checked_change(move |next| {
                                        value.revise(|v| *v = next.to_string())
                                    }),
                            ),
                            FieldKind::Integer { min, max, .. } => Box::new(
                                sapid::number_input()
                                    .theme(field_theme.clone())
                                    .field(control)
                                    .min(Some(
                                        sapid::Decimal::new(min.into(), 0).expect("integer bound"),
                                    ))
                                    .max(Some(
                                        sapid::Decimal::new(max.into(), 0).expect("integer bound"),
                                    ))
                                    .step(sapid::Decimal::new(1, 0).expect("integer step"))
                                    .clamp_behavior(sapid::NumberClampBehavior::None)
                                    .value(value.map(|v| {
                                        if v.is_empty() {
                                            sapid::NumberValue::Empty
                                        } else {
                                            sapid::NumberValue::Text(v.clone())
                                        }
                                    }))
                                    .on_value_change(move |next| {
                                        if let Ok(next) =
                                            next.text(sapid::NumberLocale::EnUs, false)
                                        {
                                            value.revise(|v| *v = next);
                                        }
                                    }),
                            ),
                            FieldKind::Text | FieldKind::JsonArray => Box::new(
                                sapid::text_field()
                                    .theme(field_theme.clone())
                                    .field(control)
                                    .name(label.clone())
                                    .value(value)
                                    .on_value_change(move |new| value.revise(|old| *old = new)),
                            ),
                        }
                    }),
            ) as View
        })
        .collect();
    let field_grid = row()
        .class("admin-form-fields")
        .style(
            Style::new()
                .display(Display::Flex)
                .flex_direction(FlexDirection::Row)
                .flex_wrap(glory::style::FlexWrap::Wrap)
                .gap(16.0)
                .min_width(Length::Px(0.0)),
        )
        .fill(children);
    let mut children: Vec<View> = vec![Box::new(field_grid)];
    if !wildcard_values.is_empty() {
        let review_theme = theme.clone();
        children.push(Box::new(glory::ui::when(review_required, move || {
            sapid::checkbox()
                .theme(review_theme.clone())
                .label(t("policy.review_wildcard"))
                .checked(reviewed)
                .on_checked_change(move |next| reviewed.revise(|v| *v = next))
        })));
    }
    if let Some(danger) = danger.as_ref() {
        children.push(details(vec![
            (t("dangerous_action.target"), danger.target.clone()),
            (t("dangerous_action.impact"), danger.impact.clone()),
            (t("dangerous_action.recovery"), danger.recovery.clone()),
        ]));
        children.push(Box::new(text().content(format!(
            "{}{}{}",
            t("dangerous_action.type_prefix"),
            danger.phrase,
            t("dangerous_action.type_suffix")
        ))));
        children.push(Box::new(
            sapid::text_field()
                .theme(theme.clone())
                .name(t("dangerous_action.confirmation"))
                .value(phrase)
                .on_value_change(move |new| phrase.revise(|old| *old = new)),
        ));
        if danger.show_reason {
            let required = danger.required_reason;
            children.push(Box::new(
                sapid::text_field()
                    .theme(theme.clone())
                    .name(t("dangerous_action.reason_label"))
                    .value(reason)
                    .on_value_change(move |new| reason.revise(|old| *old = new)),
            ));
            children.push(Box::new(text().content(t("dangerous_action.reason_help"))));
            children.push(Box::new(text().class("reason-error").content(reason.map(
                move |value| {
                    destructive_reason_error(value, required)
                        .map(t)
                        .unwrap_or_default()
                },
            ))));
        }
    }
    let valid_danger = danger.clone();
    let valid_values = values.clone();
    let valid_kinds = kinds.clone();
    let guarded_selectors = wildcard_values.clone();
    let enabled = scope.bond(move || {
        !busy.get()
            && (reviewed.get()
                || !guarded_selectors.iter().any(|v| {
                    let value = v.get();
                    value.trim().is_empty() || value.trim() == "*"
                }))
            && valid_values
                .iter()
                .zip(&valid_kinds)
                .all(|(v, kind)| kind.error(&v.get()).is_empty())
            && valid_danger.as_ref().is_none_or(|gate| {
                phrase.get().trim() == gate.phrase.trim()
                    && (!gate.show_reason
                        || destructive_reason_error(&reason.get(), gate.required_reason).is_none())
            })
    });
    let on_success = Rc::new(on_success);
    let submit = Rc::new(submit);
    let weak = state.owner;
    let row_owner = scope.downgrade();
    let variant = if danger.is_some() {
        sapid::ButtonVariant::Danger
    } else {
        sapid::ButtonVariant::Primary
    };
    let cancel_confirmation = danger.is_some();
    let submit_button = sapid::button()
        .theme(theme.clone())
        .label(label)
        .variant(variant)
        .loading(busy)
        .enabled(enabled)
        .on_press(move || {
            if busy.get_untracked() {
                return;
            }
            if !reviewed.get_untracked()
                && wildcard_values.iter().any(|v| {
                    let value = v.get_untracked();
                    value.trim().is_empty() || value.trim() == "*"
                })
            {
                return;
            }
            if let Some(gate) = danger.as_ref() {
                if phrase.get_untracked().trim() != gate.phrase.trim() {
                    return;
                }
                if gate.show_reason
                    && let Some(key) =
                        destructive_reason_error(&reason.get_untracked(), gate.required_reason)
                {
                    message.revise(|value| *value = t(key));
                    return;
                }
            }
            let snapshot: Vec<_> = values.iter().map(|value| value.get_untracked()).collect();
            if let Some(error) = snapshot
                .iter()
                .zip(&kinds)
                .map(|(v, kind)| kind.error(v))
                .find(|error| !error.is_empty())
            {
                message.revise(|value| *value = error);
                return;
            }
            let accepted_fields = snapshot;
            let mut submitted: std::collections::BTreeMap<_, _> = keys
                .iter()
                .copied()
                .zip(accepted_fields.iter().cloned())
                .collect();
            if danger.as_ref().is_some_and(|gate| gate.show_reason) {
                submitted.insert("reason", reason.get_untracked().trim().to_string());
            }
            let Some(scope) = weak.upgrade() else {
                return;
            };
            busy.revise(|value| *value = true);
            message.revise(|value| value.clear());
            let future = submit(submitted);
            let success = on_success.clone();
            let weak = weak.clone();
            let row_owner = row_owner.clone();
            let result = scope.owner().spawn(async move {
                let result = future.await;
                if weak.upgrade().is_none() {
                    return;
                }
                busy.revise(|value| *value = false);
                match result {
                    Ok(()) => {
                        if row_owner.upgrade().is_some() {
                            baseline.revise(|value| *value = accepted_fields);
                            reviewed.revise(|value| *value = false);
                            phrase.revise(|value| value.clear());
                            reason.revise(|value| value.clear());
                        }
                        message.revise(|value| *value = t("common.completed"));
                        success();
                    }
                    Err(error) => message.revise(|value| *value = error_text(&error)),
                }
            });
            if let Err(error) = result {
                busy.revise(|value| *value = false);
                message.revise(|value| *value = error.to_string());
            }
        });
    let mut actions: Vec<View> = vec![];
    if cancel_confirmation {
        actions.push(Box::new(
            sapid::button()
                .theme(theme)
                .variant(sapid::ButtonVariant::Secondary)
                .label(t("dangerous_action.cancel_confirmation"))
                .enabled(scope.bond(move || !busy.get()))
                .on_press(move || {
                    if busy.get_untracked() {
                        return;
                    }
                    phrase.revise(String::clear);
                    reason.revise(String::clear);
                    message.revise(String::clear);
                }),
        ));
    }
    actions.push(Box::new(submit_button));
    children.push(Box::new(
        row()
            .class("admin-form-actions")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Row)
                    .gap(8.0)
                    .align(Align::Center)
                    .justify(Justify::End),
            )
            .fill(actions),
    ));
    children.push(Box::new(text().class("action-message").content(message)));
    Box::new(
        col()
            .class("admin-action-form")
            .style(
                Style::new()
                    .display(Display::Flex)
                    .flex_direction(FlexDirection::Column)
                    .gap(16.0)
                    .min_width(Length::Px(0.0)),
            )
            .fill(children),
    )
}
