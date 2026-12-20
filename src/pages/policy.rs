use glory::prelude::*;

use crate::components::ui::{self, Danger, Field, Resource, View};
use crate::pages::{presentation as p, station};
use crate::types::policy::{AdminPolicy, AdminPolicyListOutcome, CreatePolicyRequest};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

pub fn page(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let filters = scope.cage(crate::api::policy::PolicyListFilter::default());
    let data = ui::resource(scope, move || {
        let filter = filters.get();
        async move { crate::api::policy::list_policies(filter).await }
    });
    let filter_reload = data.clone();
    let edit_reload = data.clone();
    let body_theme = theme.clone();
    col().class("station-page").fill((
        ui::heading(t("policy.title")),
        p::description("policy.subtitle"),
        ui::action_form(
            scope,
            theme.clone(),
            "Apply policy filters",
            vec![
                Field::new("scope", t("policy.scope"), ""),
                Field::new("subject", t("policy.subject_reference"), ""),
                Field::new("inactive", t("policy.include_inactive"), "false").boolean(),
            ],
            None,
            move |values| async move {
                let include_inactive = values["inactive"]
                    .trim()
                    .parse::<bool>()
                    .map_err(|_| HttpError::message(t("policy.include_bool")))?;
                filters.revise(|value| {
                    *value = crate::api::policy::PolicyListFilter {
                        scope: values["scope"].clone(),
                        subject_ref: values["subject"].clone(),
                        include_inactive,
                    }
                });
                Ok(())
            },
            move || filter_reload.reload(),
        ),
        ui::compact_action(
            theme.clone(),
            t("common.create"),
            editor(scope, theme.clone(), None, data.clone()),
        ),
        ui::resource_view(scope, theme, data, move |scope, response| {
            let rows = response
                .data
                .into_iter()
                .map(|policy| {
                    let guardrails = p::stack(vec![
                        p::badge(
                            body_theme.clone(),
                            format!(
                                "{} {}",
                                policy.guardrails.obligations.len(),
                                t("policy.obligations")
                            ),
                            "neutral",
                        ),
                        if policy.safety.read_only {
                            p::badge(body_theme.clone(), t("policy.read_only"), "neutral")
                        } else {
                            p::plain(t("policy.guardrails_none"))
                        },
                    ]);
                    let mut actions = Vec::<View>::new();
                    if policy.safety.read_only {
                        actions.push(ui::compact_action(
                            body_theme.clone(),
                            t("common.view"),
                            p::stack(vec![
                                p::plain(
                                    policy
                                        .safety
                                        .read_only_reason
                                        .clone()
                                        .unwrap_or_else(|| t("policy.read_only")),
                                ),
                                p::plain(t("policy.typed_evidence_unavailable")),
                            ]),
                        ));
                    } else {
                        actions.push(ui::compact_action(
                            body_theme.clone(),
                            t("common.edit"),
                            editor(
                                scope,
                                body_theme.clone(),
                                Some(policy.clone()),
                                edit_reload.clone(),
                            ),
                        ));
                        let id = policy.id.clone();
                        let reload = edit_reload.clone();
                        actions.push(ui::compact_action(
                            body_theme.clone(),
                            t("common.delete"),
                            ui::action_form(
                                scope,
                                body_theme.clone(),
                                t("common.delete"),
                                vec![],
                                Some(
                                    Danger::new(station::suffix(&id))
                                        .context(&id, "impact.policy_delete", "recovery.recreate")
                                        .without_reason(),
                                ),
                                move |_| {
                                    let id = id.clone();
                                    async move { crate::api::policy::delete_policy(&id).await }
                                },
                                move || reload.reload(),
                            ),
                        ));
                    }
                    vec![
                        p::plain(&policy.id),
                        p::plain(&policy.name),
                        p::plain(p::optional(policy.policy_kind.as_ref())),
                        p::plain(p::optional(policy.scope.as_ref())),
                        p::mono(p::optional(policy.subject_ref.as_ref())),
                        p::badge(
                            body_theme.clone(),
                            p::yes(policy.is_enabled),
                            if policy.is_enabled {
                                "success"
                            } else {
                                "neutral"
                            },
                        ),
                        p::plain(policy.priority),
                        guardrails,
                        p::plain(p::optional(policy.updated_at.as_ref())),
                        p::stack(actions),
                    ]
                })
                .collect();
            p::table(
                body_theme.clone(),
                &[
                    "policy.id",
                    "policy.name",
                    "policy.policy_kind",
                    "policy.scope",
                    "policy.subject",
                    "policy.enabled",
                    "policy.priority",
                    "policy.guardrails",
                    "policy.updated_at",
                    "common.actions",
                ],
                rows,
                "policy.no_policies",
            )
        }),
    ))
}
fn editor(
    scope: &Scope,
    theme: sapid::Theme,
    existing: Option<AdminPolicy>,
    reload: Resource<AdminPolicyListOutcome>,
) -> View {
    let initial = existing.clone();
    let field = |get: fn(&AdminPolicy) -> String, default: &str| {
        initial
            .as_ref()
            .map(get)
            .unwrap_or_else(|| default.to_owned())
    };
    let rules = initial
        .as_ref()
        .and_then(|policy| policy.rules.as_ref())
        .map(|rules| rules.as_value());
    let rule = |key: &str| rules.and_then(|value| value.get(key));
    let mut fields = vec![
        Field::new(
            "kind",
            "Policy kind",
            field(|p| p.policy_kind.clone().unwrap_or_default(), ""),
        ),
        Field::new(
            "scope",
            t("policy.scope"),
            field(|p| p.scope.clone().unwrap_or_default(), "*"),
        )
        .hint(t("policy.wildcard_help"))
        .wildcard_reference(),
        Field::new(
            "subject",
            t("policy.subject_reference"),
            field(|p| p.subject_ref.clone().unwrap_or_default(), "*"),
        )
        .hint(t("policy.subject_wildcard_help"))
        .wildcard_reference(),
        Field::new(
            "enabled",
            t("policy.enabled"),
            field(|p| p.is_enabled.to_string(), "true"),
        )
        .boolean(),
        Field::new(
            "effect",
            t("policy.effect_input"),
            rule("effect")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(""),
        ),
        Field::new(
            "actions",
            t("policy.actions_input"),
            rule("actions").map(ToString::to_string).unwrap_or_default(),
        )
        .json_array(),
        Field::new(
            "obligations",
            t("policy.obligations_input"),
            rule("obligations")
                .map(ToString::to_string)
                .unwrap_or_else(|| "[]".to_owned()),
        )
        .json_array(),
    ];
    if initial.is_none() {
        fields.extend([
            Field::new("name", t("policy.name_input"), ""),
            Field::new("description", t("policy.description_input"), ""),
            Field::new("priority", t("policy.priority"), "0").integer(
                i32::MIN.into(),
                i32::MAX.into(),
                false,
            ),
        ]);
    }
    let title = if existing.is_some() {
        t("common.save")
    } else {
        t("common.create")
    };
    ui::action_form(
        scope,
        theme,
        title,
        fields,
        None,
        move |values| {
            let existing = existing.clone();
            async move {
                if existing
                    .as_ref()
                    .is_some_and(|policy| policy.safety.read_only)
                {
                    return Err(HttpError::message(t("policy.read_only_message")));
                }
                let optional = |key: &str| {
                    let value = values[key].trim();
                    (!value.is_empty()).then(|| value.to_owned())
                };
                let invalid = || HttpError::message(t("policy.invalid_rules"));
                let actions: Vec<String> =
                    serde_json::from_str(&values["actions"]).map_err(|_| invalid())?;
                let obligations: Vec<serde_json::Value> =
                    serde_json::from_str(&values["obligations"]).map_err(|_| invalid())?;
                let (name, description, priority) = match existing.as_ref() {
                    Some(policy) => (policy.name.clone(), None, 0),
                    None => (
                        values["name"].trim().to_owned(),
                        optional("description"),
                        values["priority"]
                            .trim()
                            .parse()
                            .map_err(|_| HttpError::message(t("policy.signed_priority")))?,
                    ),
                };
                let request = CreatePolicyRequest {
                    name,
                    policy_kind: optional("kind"),
                    description,
                    scope: optional("scope"),
                    subject_ref: optional("subject"),
                    rules: Some(
                        serde_json::json!({
                            "effect": values["effect"].trim(),
                            "actions": actions,
                            "obligations": obligations,
                        })
                        .into(),
                    ),
                    is_enabled: values["enabled"]
                        .trim()
                        .parse()
                        .map_err(|_| HttpError::message(t("policy.enabled_bool")))?,
                    priority,
                };
                if request.name.is_empty() {
                    return Err(HttpError::message(t("policy.required_name")));
                }
                if crate::api::policy::request_targets_pin_policy(&request) {
                    return Err(HttpError::message(t("policy.pin_edit_unavailable")));
                }
                match existing {
                    Some(policy) => crate::api::policy::update_policy(&policy, &request)
                        .await
                        .map(|_| ()),
                    None => crate::api::policy::create_policy(&request)
                        .await
                        .map(|_| ()),
                }
            }
        },
        move || reload.reload(),
    )
}
