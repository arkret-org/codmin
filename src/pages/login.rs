use glory::prelude::*;

use crate::api::auth;
use crate::components::ui::{self, View};
use crate::utils::i18n::t;
use crate::utils::net::error::HttpError;

pub fn configured(
    scope: &Scope,
    theme: sapid::Theme,
    require_oauth: bool,
    render: impl Fn(&Scope) -> View + 'static,
) -> View {
    let config = ui::resource(scope, move || async move {
        crate::utils::net::config::load_runtime_config(require_oauth)
            .await
            .map_err(|error| HttpError::message(error.to_string()))
    });
    let reload = config.clone();
    ui::reactive(config.data, move |scope, result| {
        if let Some(Err(error)) = result.as_ref() {
            let reload = reload.clone();
            return ui::auth_frame(
                512.0,
                vec![
                    ui::auth_brand(
                        theme.clone(),
                        t("config.error.title"),
                        t("config.error.subtitle"),
                        true,
                    ),
                    Box::new(
                        sapid::alert("config-error")
                            .theme(theme.clone())
                            .severity(sapid::AlertSeverity::Danger)
                            .class("auth-error-card")
                            .content(error.message.clone()),
                    ),
                    Box::new(
                        sapid::card()
                            .theme(theme.clone())
                            .class("auth-checklist")
                            .style(Style::new().padding(Edges::all(16.0)))
                            .fill((
                                sapid::text()
                                    .theme(theme.clone())
                                    .weight(500.0)
                                    .content(t("config.error.hint_title")),
                                text().content(t("config.error.hint_serve_path")),
                                text().content(t("config.error.hint_required_fields")),
                                text().content(t("config.error.hint_check_proxy")),
                            )),
                    ),
                    Box::new(
                        sapid::button()
                            .theme(theme.clone())
                            .label(t("common.retry"))
                            .on_press(move || reload.reload()),
                    ),
                ],
            );
        }
        if result.is_some() {
            render(scope)
        } else {
            Box::new(text().content(t("common.loading")))
        }
    })
}

pub fn page(scope: &Scope, theme: sapid::Theme) -> View {
    let warning = query("logout_warning")
        .as_deref()
        .and_then(logout_warning_message);
    let mut card: Vec<View> = Vec::new();
    if let Some(warning) = warning.as_ref() {
        card.push(Box::new(
            sapid::alert("logout-warning")
                .theme(theme.clone())
                .severity(sapid::AlertSeverity::Warning)
                .content(warning.clone()),
        ));
    }
    card.push(Box::new(
        sapid::text()
            .theme(theme.clone())
            .class("auth-oauth-hint")
            .variant(sapid::TextVariant::Muted)
            .font_size(14.0)
            .content(t("auth.oauth_hint")),
    ));
    card.push(ui::action_form(
        scope,
        theme.clone(),
        t("auth.sign_in"),
        vec![],
        None,
        |_| async { auth::start_oauth_login().await },
        || {},
    ));
    ui::auth_frame(
        448.0,
        vec![
            ui::auth_brand(
                theme.clone(),
                "Arkret Admin".into(),
                t("auth.sign_in_subtitle"),
                false,
            ),
            Box::new(
                sapid::card()
                    .theme(theme.clone())
                    .class("auth-login-card")
                    .shadow(sapid::ShadowSize::Small)
                    .style(Style::new().padding(Edges::all(24.0)).gap(16.0))
                    .fill(card),
            ),
            Box::new(
                sapid::text()
                    .theme(theme.clone())
                    .class("auth-footer")
                    .variant(sapid::TextVariant::Muted)
                    .font_size(12.0)
                    .line_height(16.0)
                    .content(t("auth.footer")),
            ),
        ],
    )
}
pub(super) fn query(name: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search)
        .ok()?
        .get(name)
}

fn logout_warning_message(code: &str) -> Option<String> {
    let stages: Vec<_> = code
        .split(',')
        .filter_map(|item| match item {
            "principal_logout" => Some(t("logout.station_stage")),
            "oauth_revoke" => Some(t("logout.oauth_stage")),
            _ => None,
        })
        .collect();
    (!stages.is_empty()).then(|| format!("{} {}", t("logout.remote_warning"), stages.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::logout_warning_message;
    #[test]
    fn logout_warning_codes_are_fixed_and_non_sensitive() {
        let message = logout_warning_message("principal_logout,oauth_revoke").unwrap();
        assert!(message.contains("Station session cleanup"));
        assert!(message.contains("OAuth token revocation"));
        assert!(logout_warning_message("server body here").is_none());
    }
}
