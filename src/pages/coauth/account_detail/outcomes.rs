use super::*;

pub(super) fn current_fields(value: &coauth_admin_types::AccountRiskActionCurrentOutcome) -> View {
    common::attributes(
        vec![
            (
                "risk_action_panel.detail_lifecycle_state",
                value.lifecycle_state.clone(),
            ),
            (
                "risk_action_panel.detail_state_record_id",
                common::optional(value.state_record_id.clone()),
            ),
            (
                "risk_action_panel.detail_proposal_id",
                common::optional(value.proposal_id.clone()),
            ),
            (
                "risk_action_panel.detail_action",
                common::optional(value.action.clone()),
            ),
            (
                "risk_action_panel.detail_last_operation",
                common::optional(value.last_operation.clone()),
            ),
            (
                "risk_action_panel.detail_transition_kind",
                common::optional(value.transition_kind.clone()),
            ),
            (
                "risk_action_panel.detail_previous_state",
                common::optional(value.previous_state.clone()),
            ),
            (
                "risk_action_panel.detail_state_revision",
                value
                    .state_revision
                    .map_or_else(|| "—".into(), |n| n.to_string()),
            ),
            (
                "risk_action_panel.detail_allowed_next",
                value.allowed_next_transitions.join(", "),
            ),
            (
                "risk_action_panel.detail_ticket",
                common::optional(value.ticket.clone()),
            ),
            (
                "risk_action_panel.detail_recorded_at",
                value
                    .recorded_at
                    .map(|value| value.format_rfc3339(false))
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "risk_action_panel.detail_recorded_by",
                value
                    .recorded_by
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "risk_action_panel.detail_recorded_by_handle",
                common::optional(value.recorded_by_handle.clone()),
            ),
        ],
        "coauth-attributes-two",
    )
}
pub(super) fn history_fields(
    value: &coauth_admin_types::AccountRiskActionTransitionRecord,
) -> View {
    common::attributes(
        vec![
            (
                "risk_action_panel.label_state_record_id",
                common::optional(value.state_record_id.clone()),
            ),
            (
                "risk_action_panel.label_proposal_id",
                common::optional(value.proposal_id.clone()),
            ),
            (
                "risk_action_panel.label_action",
                common::optional(value.action.clone()),
            ),
            (
                "risk_action_panel.label_transition",
                value.transition_kind.clone(),
            ),
            (
                "risk_action_panel.label_previous_state",
                common::optional(value.previous_state.clone()),
            ),
            (
                "risk_action_panel.label_next_state",
                value.next_state.clone(),
            ),
            (
                "risk_action_panel.label_state_revision",
                value
                    .state_revision
                    .map_or_else(|| "—".into(), |n| n.to_string()),
            ),
            (
                "risk_action_panel.label_ticket",
                common::optional(value.ticket.clone()),
            ),
            (
                "risk_action_panel.label_recorded_at",
                value
                    .recorded_at
                    .map(|value| value.format_rfc3339(false))
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "risk_action_panel.label_recorded_by",
                value
                    .recorded_by
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "—".into()),
            ),
            (
                "risk_action_panel.label_recorded_by_handle",
                common::optional(value.recorded_by_handle.clone()),
            ),
            (
                "risk_action_panel.label_approval_note",
                common::optional(value.approval_note.clone()),
            ),
            (
                "risk_action_panel.label_execution_note",
                common::optional(value.execution_note.clone()),
            ),
        ],
        "coauth-attributes-two",
    )
}
