use super::*;

pub(super) fn risk_panel(
    detail_theme: sapid::Theme,
    current: ui::Resource<coauth_admin_types::AccountRiskActionCurrentOutcome>,
    account_id: String,
    changed: ui::Resource<coauth::CoauthAccountSummary>,
) -> View {
    common::resource_body(detail_theme.clone(), current, move |scope, current| {
        let mutations = ui::MutationController::new(scope);
        let mut risk: Vec<View> = vec![];
        if current.lifecycle_state == "idle" {
            risk.push(common::muted(t("risk_action_panel.no_state_recorded")));
        } else {
            risk.push(current_fields(&current));
        }
        let allowed = |name: &str| {
            current
                .allowed_next_transitions
                .iter()
                .any(|value| value.eq_ignore_ascii_case(name))
        };
        let allowed_summary = if current.allowed_next_transitions.is_empty() {
            t("risk_action_panel.allowed_none")
        } else {
            current.allowed_next_transitions.join(", ")
        };
        risk.push(Box::new(
            view().class("risk-workflow-summary").fill((
                text()
                    .class("section-heading")
                    .content(t("risk_action_panel.state_machine_title")),
                common::fields(vec![
                    (
                        "risk_action_panel.state_machine_lifecycle",
                        current.lifecycle_state.clone(),
                    ),
                    (
                        "risk_action_panel.state_machine_allowed_next",
                        allowed_summary,
                    ),
                ]),
                common::muted(t("risk_action_panel.state_machine_help")),
                text()
                    .class("text-warning")
                    .content(t("risk_action_panel.signing_unavailable")),
            )),
        ));
        let mut actions: Vec<View> = vec![];
        if current.lifecycle_state == "idle" && allowed("proposal_requested") {
            for action in ["lock", "disable", "reset_recovery", "erase"] {
                let account = account_id.clone();
                let changed = changed.clone();
                let label = t(&format!("risk_action_panel.queue_{action}"));
                let form = ui::action_form_controlled(
                    scope,
                    &mutations,
                    format!("risk:{}", account_id),
                    detail_theme.clone(),
                    label.clone(),
                    vec![Field::new(
                        "ticket",
                        t("risk_action_panel.ticket_label"),
                        "",
                    )],
                    Some(
                        Danger::new(format!("QUEUE {}", action.to_uppercase())).context(
                            &account_id,
                            "impact.queue",
                            "recovery.workflow",
                        ),
                    ),
                    move |values| {
                        let account = account.clone();
                        async move {
                            if values["ticket"].trim().is_empty() {
                                return Err(HttpError::message(t(
                                    "risk_action_panel.ticket_required",
                                )));
                            }
                            coauth::submit_account_risk_action(
                                &account,
                                &coauth::AccountRiskActionProposalRequestBody {
                                    action: action.into(),
                                    reason: Some(values["reason"].clone()),
                                    ticket: Some(values["ticket"].trim().into()),
                                    approved_by: None,
                                },
                            )
                            .await
                            .map(|_| ())
                        }
                    },
                    move || changed.reload(),
                );
                actions.push(ui::compact_action(detail_theme.clone(), label, form));
            }
        }
        if allowed("proposal_approved") || allowed("approve") {
            actions.push(Box::new(
                sapid::button()
                    .theme(detail_theme.clone())
                    .label(t("risk_action_panel.approve_last"))
                    .enabled(false),
            ));
        }
        if current.lifecycle_state == "approved"
            && allowed("proposal_executed")
            && let (Some(proposal), Some(action)) =
                (current.proposal_id.clone(), current.action.clone())
            && !proposal.trim().is_empty()
            && !action.trim().is_empty()
        {
            let account = account_id.clone();
            let changed = changed.clone();
            let ticket = current.ticket.clone();
            let form = ui::action_form_controlled(
                scope,
                &mutations,
                format!("risk:{}", account_id),
                detail_theme.clone(),
                t("risk_action_panel.execute_approved"),
                vec![],
                Some(
                    Danger::new(format!("EXECUTE {}", action.to_uppercase())).context(
                        &account_id,
                        "impact.execute",
                        "recovery.workflow",
                    ),
                ),
                move |values| {
                    let account = account.clone();
                    let proposal = proposal.clone();
                    let action = action.clone();
                    let ticket = ticket.clone();
                    async move {
                        coauth::execute_account_risk_action(
                            &account,
                            &proposal,
                            &coauth::AccountRiskActionExecuteRequestBody {
                                action,
                                ticket,
                                execution_note: Some(values["reason"].clone()),
                            },
                        )
                        .await
                        .map(|_| ())
                    }
                },
                move || changed.reload(),
            );
            actions.push(ui::compact_action(
                detail_theme.clone(),
                t("risk_action_panel.execute_approved"),
                form,
            ));
        }
        risk.push(common::group(actions));
        common::stack(detail_theme.clone(), risk)
    })
}

pub(super) fn history_panel(scope: &Scope, theme: sapid::Theme, account: String) -> View {
    deferred(
        scope,
        theme.clone(),
        "account-history",
        "risk_action_panel.history_title",
        move |scope| {
            let source = account_resource(scope, &account, coauth::get_account_risk_history);
            let theme = theme.clone();
            common::resource_body(theme.clone(), source, move |_, history| {
                let mut risk = Vec::new();
                if history.is_empty() {
                    risk.push(common::muted(t("risk_action_panel.history_empty")));
                }
                for entry in &history {
                    risk.push(Box::new(
                        view()
                            .class("coauth-inline-record risk-history-entry")
                            .fill(history_fields(entry)),
                    ));
                }
                common::stack(theme.clone(), risk)
            })
        },
    )
}
