use glory::prelude::*;

use crate::components::ui::{self, Danger, Field, Resource, View};
use crate::pages::{presentation as p, station};
use crate::types::policy::{AdminPolicy, AdminPolicyListOutcome, CreatePolicyRequest};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

pub fn page(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let filters = scope.cage(crate::api::policy::PolicyListFilter::default());
    let history = super::cursor::PageHistory::new(scope);
    let body_theme = theme.clone();
    let (table, data) = super::cursor::table(
        scope,
        theme.clone(),
        &[
            "policy.id",
            "policy.policy_kind",
            "policy.scope",
            "policy.subject",
            "policy.enabled",
            "policy.guardrails",
            "policy.updated_at",
            "common.actions",
        ],
        "policy.no_policies",
        move |cursor| crate::api::policy::list_policies(filters.get(), cursor),
        move |scope, policy, reload, mutations| {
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
                        &mutations,
                        reload.clone(),
                    ),
                ));
                let id = policy.id.clone();
                let reload = reload.clone();
                actions.push(ui::compact_action(
                    body_theme.clone(),
                    t("common.delete"),
                    ui::action_form_controlled(
                        scope,
                        &mutations,
                        format!("delete-{id}"),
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
                guardrails,
                p::plain(p::optional(policy.updated_at.as_ref())),
                p::stack(actions),
            ]
        },
        history,
    );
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
            move || history.reset(),
        ),
        ui::compact_action(
            theme.clone(),
            t("common.create"),
            editor(
                scope,
                theme.clone(),
                None,
                &ui::MutationController::new(scope),
                data,
            ),
        ),
        table,
    ))
}
fn editor(
    scope: &Scope,
    theme: sapid::Theme,
    existing: Option<AdminPolicy>,
    mutations: &ui::MutationController,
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
    let fields = vec![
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
    let title = if existing.is_some() {
        t("common.save")
    } else {
        t("common.create")
    };
    ui::action_form_controlled(
        scope,
        mutations,
        existing
            .as_ref()
            .map_or_else(|| "create".to_owned(), |p| format!("edit-{}", p.id)),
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
                let request = CreatePolicyRequest {
                    policy_kind: optional("kind"),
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
                };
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
