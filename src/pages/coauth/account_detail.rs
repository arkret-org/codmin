use glory::prelude::*;

use super::common;
use crate::api::coauth;
use crate::components::ui::{self, Danger, Field, View};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

pub fn page(scope: &Scope, theme: sapid::Theme, account_id: String) -> impl Widget + use<> {
    let data = account_resource(scope, &account_id, coauth::get_account);
    let dids = account_resource(scope, &account_id, coauth::get_account_dids);
    let current = account_resource(scope, &account_id, coauth::get_account_risk_state);
    let revision = data.revision;
    let refresh_dids = dids.clone();
    let refresh_risk = current.clone();
    scope.effect(move || {
        if revision.get() != 0 {
            refresh_dids.reload();
            refresh_risk.reload();
        }
    });
    let changed = data.clone();
    let detail_theme = theme.clone();
    let body = common::resource_body(theme.clone(), data.clone(), move |scope, summary| {
        let display_name = summary
            .display_name
            .clone()
            .unwrap_or_else(|| summary.id.clone());
        let summary_panel = common::panel(
            detail_theme.clone(),
            t("coauth_account_detail.account_summary"),
            common::fields(vec![
                ("coauth_account_detail.account_id", summary.id.clone()),
                (
                    "coauth_account_detail.handle",
                    common::optional(summary.username.clone()),
                ),
                (
                    "coauth_account_detail.primary_principal_id",
                    summary
                        .primary_principal_id
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| "—".into()),
                ),
            ]),
        );
        let lifecycle = common::panel(
            detail_theme.clone(),
            t("coauth_account_detail.lifecycle"),
            common::fields(vec![
                (
                    "coauth_account_detail.status",
                    summary.lifecycle_label().into(),
                ),
                (
                    "coauth_account_detail.locked",
                    t(if summary.is_locked {
                        "common.yes"
                    } else {
                        "common.no"
                    }),
                ),
                (
                    "coauth_account_detail.deactivated",
                    t(if summary.is_deactivated {
                        "common.yes"
                    } else {
                        "common.no"
                    }),
                ),
                (
                    "coauth_account_detail.created_at",
                    common::optional(summary.created_at.clone()),
                ),
                (
                    "coauth_account_detail.updated_at",
                    common::optional(summary.updated_at.clone()),
                ),
            ]),
        );
        let children: Vec<View> = vec![
            Box::new(
                sapid::card()
                    .theme(detail_theme.clone())
                    .class("account-identity")
                    .fill((
                        text().class("account-display-name").content(display_name),
                        common::muted(t("coauth_account_detail.bridge_description")),
                    )),
            ),
            common::panel(
                detail_theme.clone(),
                t("detail.current_state"),
                Box::new(col().fill((
                    common::fields(vec![(
                        "coauth_account_detail.status",
                        summary.lifecycle_label().into(),
                    )]),
                    summary_field(&dids, "detail.bindings", |bindings| {
                        bindings.data.len().to_string()
                    }),
                    summary_field(&current, "detail.risk", |risk| risk.lifecycle_state),
                ))),
            ),
            common::panel(
                detail_theme.clone(),
                t("detail.sessions"),
                common::stack(
                    detail_theme.clone(),
                    vec![
                        common::muted(t("detail.sessions_not_reported")),
                        crate::pages::presentation::link(
                            detail_theme.clone(),
                            t("detail.oauth_sessions"),
                            "/coauth/oauth2-sessions",
                        ),
                        crate::pages::presentation::link(
                            detail_theme.clone(),
                            t("detail.personal_sessions"),
                            "/coauth/personal-sessions",
                        ),
                    ],
                ),
            ),
            Box::new(
                view()
                    .class("coauth-detail-grid")
                    .fill((summary_panel, lifecycle)),
            ),
            common::panel(
                detail_theme.clone(),
                t("did_binding_panel.title"),
                bindings_panel(
                    detail_theme.clone(),
                    dids.clone(),
                    account_id.clone(),
                    changed.clone(),
                ),
            ),
            common::panel(
                detail_theme.clone(),
                t("risk_action_panel.current_state_title"),
                risk_panel(
                    detail_theme.clone(),
                    current.clone(),
                    account_id.clone(),
                    changed.clone(),
                ),
            ),
            claims_panel(scope, detail_theme.clone(), account_id.clone()),
            history_panel(scope, detail_theme.clone(), account_id.clone()),
            service_info(scope, detail_theme.clone()),
            ui::technical_details(detail_theme.clone(), "account-technical", summary),
        ];
        common::stack(detail_theme.clone(), children)
    });
    common::page(
        "coauth_account_detail.title",
        "coauth_account_detail.description",
        vec![
            Box::new(
                link()
                    .class("table-link")
                    .target("/coauth/accounts")
                    .label(t("coauth_account_detail.back")),
            ),
            common::refresh(theme, data),
        ],
        vec![body],
    )
}

fn account_resource<T: Clone + 'static>(
    scope: &Scope,
    account_id: &str,
    load: impl AsyncFn(&str) -> Result<T, HttpError> + Copy + 'static,
) -> ui::Resource<T> {
    let account = account_id.to_owned();
    ui::resource(scope, move || {
        let account = account.clone();
        async move { load(&account).await }
    })
}

fn summary_field<T: Clone + 'static>(
    source: &ui::Resource<T>,
    label: &'static str,
    value: impl Fn(T) -> String + 'static,
) -> View {
    ui::reactive(source.data, move |_, result| {
        let content = match result {
            Some(Ok(data)) => value(data),
            Some(Err(_)) => t("common.unknown"),
            None => t("common.loading"),
        };
        common::fields(vec![(label, content)])
    })
}

// The authenticated document owns the resources. Mount once on the first
// disclosure; closing a panel must not restart a successful or pending load.
fn deferred(
    scope: &Scope,
    theme: sapid::Theme,
    key: &'static str,
    title: &'static str,
    render: impl Fn(&Scope) -> View + Clone + 'static,
) -> View {
    let requested = scope.cage(false);
    Box::new(
        sapid::collapsible(key)
            .theme(theme)
            .class("technical-details")
            .label(t(title))
            .content_policy(sapid::ContentPolicy::KeepMounted)
            .on_open_change(move |open| {
                if open && !requested.get_untracked() {
                    requested.revise(|value| *value = true);
                }
            })
            .content(move || {
                let render = render.clone();
                ui::reactive(requested, move |scope, ready| {
                    if ready {
                        render(scope)
                    } else {
                        Box::new(view())
                    }
                })
            }),
    )
}

fn bindings_panel(
    detail_theme: sapid::Theme,
    dids: ui::Resource<coauth_admin_types::AdminAccountDidBindingsOutcome>,
    account_id: String,
    changed: ui::Resource<coauth::CoauthAccountSummary>,
) -> View {
    common::resource_body(detail_theme.clone(), dids, move |scope, outcome| {
        let mutations = ui::MutationController::new(scope);
        let mut bindings: Vec<View> = Vec::new();
        for binding in outcome.data {
            let did = binding.did.clone();
            let account = account_id.clone();
            let changed = changed.clone();
            let action = if outcome.meta.supports_write_operations
                && binding.active
                && binding.state == coauth_admin_types::DidBindingState::Active
                && !did.trim().is_empty()
            {
                let form = ui::action_form_controlled(
                    scope,
                    &mutations,
                    format!("did:{}", binding.did),
                    detail_theme.clone(),
                    t("did_binding_panel.remove"),
                    vec![],
                    Some(
                        Danger::new(common::suffix(&did))
                            .context(&did, "impact.did_binding", "recovery.none")
                            .without_reason(),
                    ),
                    move |_| {
                        let did = did.clone();
                        let account = account.clone();
                        async move { coauth::remove_account_did_binding(&account, &did).await }
                    },
                    move || changed.reload(),
                );
                ui::compact_action(detail_theme.clone(), t("did_binding_panel.remove"), form)
            } else {
                common::muted(t("policy.read_only"))
            };
            bindings.push(Box::new(view().class("coauth-inline-record").fill((
                view().class("record-header").fill((
                    text().class("mono record-title").content(binding.did),
                    action,
                )),
                common::attributes(
                    vec![
                        ("did_binding_panel.label_kind", binding.kind.label().into()),
                        (
                            "did_binding_panel.label_state",
                            binding.state.label().into(),
                        ),
                        (
                            "did_binding_panel.label_verification",
                            binding.verification_status.label().into(),
                        ),
                        (
                            "did_binding_panel.label_primary",
                            t(if binding.primary {
                                "did_binding_panel.primary_yes"
                            } else {
                                "did_binding_panel.primary_no"
                            }),
                        ),
                        (
                            "did_binding_panel.label_last_verified",
                            common::optional(
                                binding.last_verified_at.map(|stamp| stamp.format_rfc3339(false)),
                            ),
                        ),
                    ],
                    "coauth-attributes-five",
                ),
            ))));
        }
        if bindings.is_empty() {
            bindings.push(common::muted(t("did_binding_panel.empty")));
        }
        common::stack(detail_theme.clone(), bindings)
    })
}

fn claims_panel(scope: &Scope, theme: sapid::Theme, account: String) -> View {
    deferred(
        scope,
        theme.clone(),
        "account-claims",
        "claims_panel.title",
        move |scope| {
            let changed = account_resource(scope, &account, coauth::get_account_claims);
            let detail_theme = theme.clone();
            let account_id = account.clone();
            common::resource_body(theme.clone(), changed.clone(), move |scope, outcome| {
                let mutations = ui::MutationController::new(scope);
                let mut claims: Vec<View> = Vec::new();
                for claim in outcome.data {
                    let action = if claim.state == "revoked" {
                        common::muted(t("claims_panel.already_revoked"))
                    } else if claim.state != "active"
                        || claim.account_id.as_deref() != Some(&account_id)
                        || claim.id.trim().is_empty()
                    {
                        common::muted(t("policy.read_only"))
                    } else {
                        let id = claim.id.clone();
                        let changed = changed.clone();
                        let form = ui::action_form_controlled(
                            scope,
                            &mutations,
                            format!("claim:{}", claim.id),
                            detail_theme.clone(),
                            t("common.revoke"),
                            vec![],
                            Some(Danger::new(common::suffix(&id)).context(
                                &id,
                                "impact.claim",
                                "recovery.none",
                            )),
                            move |values| {
                                let id = id.clone();
                                async move { coauth::revoke_account_claim(&id, &values["reason"]).await }
                            },
                            move || changed.reload(),
                        );
                        ui::compact_action(detail_theme.clone(), t("common.revoke"), form)
                    };
                    claims.push(Box::new(view().class("coauth-inline-record").fill((
                        view().class("record-header").fill((
                            text().class("record-title").content(claim.claim_kind),
                            action,
                        )),
                        common::attributes(
                            vec![
                                ("claims_panel.label_value", common::optional(claim.value)),
                                ("claims_panel.label_state", claim.state),
                                ("claims_panel.label_source", claim.source),
                            ],
                            "coauth-attributes-three",
                        ),
                    ))));
                }
                if claims.is_empty() {
                    claims.push(common::muted(t("claims_panel.empty")));
                }
                common::stack(detail_theme.clone(), claims)
            })
        },
    )
}

mod risk;
use risk::{history_panel, risk_panel};
mod service;
use service::service_info;
mod outcomes;
use outcomes::{current_fields, history_fields};
