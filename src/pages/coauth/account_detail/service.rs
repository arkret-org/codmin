use super::*;

pub(super) fn service_info(scope: &Scope, theme: sapid::Theme) -> View {
    deferred(
        scope,
        theme.clone(),
        "account-service",
        "coauth_account_detail.integration_manifest",
        move |scope| {
            let manifest = ui::resource(scope, coauth::describe_integration);
            let bridge = ui::resource(scope, coauth::describe_admin_bridge);
            let bridge_theme = theme.clone();
            common::stack(
                theme.clone(),
                vec![
                    common::resource_body(theme.clone(), manifest, move |_, manifest| {
                        let dependencies = if manifest.dependencies.is_empty() {
                            t("coauth_account_detail.none")
                        } else {
                            manifest
                                .dependencies
                                .iter()
                                .map(|value| {
                                    format!(
                                        "{}:{}@{}",
                                        value.service, value.purpose, value.discovery_path
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" | ")
                        };
                        let surfaces = if manifest.surfaces.is_empty() {
                            t("coauth_account_detail.none")
                        } else {
                            manifest
                                .surfaces
                                .iter()
                                .map(|value| {
                                    format!("{} {} {}", value.method, value.path, value.contract)
                                })
                                .collect::<Vec<_>>()
                                .join(" | ")
                        };
                        common::fields(vec![
                            ("coauth_account_detail.contract", manifest.contract.clone()),
                            ("coauth_account_detail.service", manifest.service.clone()),
                            ("coauth_account_detail.kind", manifest.service_kind.clone()),
                            (
                                "coauth_account_detail.describe_path",
                                manifest.describe_path.clone(),
                            ),
                            ("coauth_account_detail.dependencies", dependencies),
                            ("coauth_account_detail.surfaces", surfaces),
                        ])
                    }),
                    common::panel(
                        theme.clone(),
                        t("coauth_account_detail.admin_bridge_contract"),
                        common::resource_body(theme.clone(), bridge, move |_, bridge| {
                            let bridge_fields = common::fields(vec![
                                ("coauth_account_detail.contract", bridge.contract.clone()),
                                (
                                    "coauth_account_detail.api_base",
                                    bridge.api_base_path.clone(),
                                ),
                                (
                                    "coauth_account_detail.accounts",
                                    bridge.accounts_path.clone(),
                                ),
                                (
                                    "coauth_account_detail.account_detail_template",
                                    bridge.account_detail_path_template.clone(),
                                ),
                                (
                                    "coauth_account_detail.did_bindings_template",
                                    bridge.account_dids_path_template.clone(),
                                ),
                                (
                                    "coauth_account_detail.claims_template",
                                    bridge.account_claims_path_template.clone(),
                                ),
                            ]);
                            let mut risk = vec![bridge_fields];
                            risk.push(Box::new(
                                text()
                                    .class("section-heading")
                                    .kind(TextKind::Heading(3))
                                    .content(t("risk_action_panel.hook_title")),
                            ));
                            risk.push(common::fields(vec![
                                (
                                    "risk_action_panel.hook_approval_mode",
                                    bridge.risk_action_approval_mode.clone(),
                                ),
                                (
                                    "risk_action_panel.hook_endpoint",
                                    bridge.risk_action_path_template.clone(),
                                ),
                                (
                                    "risk_action_panel.hook_current_template",
                                    bridge.risk_action_current_path_template.clone(),
                                ),
                                (
                                    "risk_action_panel.hook_history_template",
                                    bridge.risk_action_history_path_template.clone(),
                                ),
                                (
                                    "risk_action_panel.hook_approve_template",
                                    bridge.risk_action_approve_path_template.clone(),
                                ),
                                (
                                    "risk_action_panel.hook_execute_template",
                                    bridge.risk_action_execute_path_template.clone(),
                                ),
                            ]));
                            let examples = common::fields(vec![
                                (
                                    "risk_action_panel.hook_proposal_example",
                                    serde_json::to_string(
                                        &bridge.risk_action_examples.proposal_request,
                                    )
                                    .unwrap_or_default(),
                                ),
                                (
                                    "risk_action_panel.hook_approve_example",
                                    serde_json::to_string(
                                        &bridge.risk_action_examples.approve_request,
                                    )
                                    .unwrap_or_default(),
                                ),
                                (
                                    "risk_action_panel.hook_execute_example",
                                    serde_json::to_string(
                                        &bridge.risk_action_examples.execute_request,
                                    )
                                    .unwrap_or_default(),
                                ),
                            ]);
                            risk.push(examples);
                            common::stack(bridge_theme.clone(), risk)
                        }),
                    ),
                ],
            )
        },
    )
}
