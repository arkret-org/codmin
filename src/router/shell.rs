use super::*;

pub(super) fn shell(theme: sapid::Theme, route: Route) -> impl Widget {
    widget(move |scope| {
        let collapsed = scope.cage(false);
        let shell_class = scope.bond(move || {
            if collapsed.get() {
                "codmin-shell sidebar-collapsed".to_owned()
            } else {
                "codmin-shell".to_owned()
            }
        });
        let nav_theme = theme.clone();
        let header_theme = theme.clone();
        let main_theme = theme.clone();
        let route = route.clone();
        sapid::app_shell("codmin")
            .theme(theme.clone())
            .class(shell_class)
            .sidebar(
                sapid::sidebar("primary")
                    .name(t("nav.dashboard"))
                    .width(256.)
                    .rail_width(64.)
                    .collapsed(collapsed)
                    .on_collapsed_change(move |value| collapsed.revise(|v| *v = value))
                    .content(move |context| {
                        navigation(
                            nav_theme.clone(),
                            route.page,
                            collapsed,
                            context.layout.mobile(),
                        )
                    }),
            )
            .header(move |_| header(header_theme.clone()))
            .main(move |_| content(main_theme.clone(), route.clone()))
            .show_in(scope)
    })
}
fn header(theme: sapid::Theme) -> impl Widget {
    widget(move |scope| {
        let show_help = scope.cage(false);
        crate::utils::drafts::protect_navigation(scope)?;
        crate::browser::keyboard_shortcuts(scope, show_help)?;
        let describe = crate::components::ui::resource(scope, || async {
            Ok(crate::api::server::get_server_describe().await.ok())
        });
        let warning = describe.data.map(|value| {
            value.as_ref().is_some_and(|value| {
                value.as_ref().is_ok_and(|description| {
                    description.as_ref().is_some_and(|d| d.development_mode)
                })
            })
        });
        let error = scope.cage(String::new());
        let busy = scope.cage(false);
        let weak = scope.downgrade();
        let user = crate::utils::net::session::current_user();
        let identity = user
            .display_name
            .clone()
            .or(user.id.clone())
            .unwrap_or_default();
        let initial = identity
            .trim_start_matches('@')
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "A".into());
        let expiry = crate::api::auth::token_expiry_ms()
            .map(crate::utils::fmt::date::format_timestamp)
            .unwrap_or_else(|| "session expiry unknown".into());
        let language = scope.cage(Some(
            crate::utils::i18n::current_language().code().to_owned(),
        ));
        let pending_preference = scope.cage(None::<PreferenceChange>);
        let help_theme = theme.clone();
        let warning_theme = theme.clone();
        let controls = row().class("app-header-controls").fill((
            sapid::native_select("header-language")
                .theme(theme.clone())
                .class("app-header-language")
                .label(t("nav.language"))
                .value(language)
                .options(
                    crate::utils::i18n::Language::all()
                        .iter()
                        .map(|language| sapid::select_option(language.code(), language.label())),
                )
                .on_value_change(move |value| {
                    if let Some(lang) = value
                        .as_deref()
                        .and_then(crate::utils::i18n::Language::from_code)
                    {
                        language.revise(|value| {
                            *value = Some(crate::utils::i18n::current_language().code().to_owned())
                        });
                        request_preference(
                            PreferenceChange::Language(lang),
                            pending_preference,
                            error,
                        );
                    }
                }),
            sapid::button()
                .theme(theme.clone())
                .unstyled()
                .name(t("nav.theme"))
                .label(t("nav.theme"))
                .class("header-icon theme-toggle")
                .fill(crate::appearance::icon(
                    if crate::components::theme::get_resolved_theme() == "dark" {
                        "sun"
                    } else {
                        "moon"
                    },
                ))
                .on_press(move || {
                    let next = if crate::components::theme::get_resolved_theme() == "dark" {
                        "light"
                    } else {
                        "dark"
                    };
                    request_preference(
                        PreferenceChange::Theme(next.into()),
                        pending_preference,
                        error,
                    );
                }),
            sapid::button()
                .theme(theme.clone())
                .unstyled()
                .name(t("keyboard_shortcuts.title"))
                .label(t("keyboard_shortcuts.title"))
                .class("header-icon help-toggle")
                .fill(crate::appearance::icon("help"))
                .on_press(move || show_help.revise(|v| *v = !*v)),
            row().class("app-header-user").fill((
                text().class("user-avatar").content(initial),
                col().class("user-identity").fill((
                    text().class("user-name").content(identity),
                    text()
                        .class("user-expiry")
                        .content(format!("token: {expiry}")),
                )),
            )),
            sapid::button()
                .theme(theme.clone())
                .size(sapid::Size::Small)
                .variant(sapid::ButtonVariant::Secondary)
                .class("app-header-logout")
                .label(t("auth.sign_out"))
                .loading(busy)
                .on_press(move || {
                    if busy.get_untracked() {
                        return;
                    }
                    let Some(scope) = weak.upgrade() else {
                        return;
                    };
                    busy.revise(|v| *v = true);
                    error.revise(String::clear);
                    let _ = scope.owner().spawn(async move {
                        let report = auth::logout().await;
                        if report.local_cookie_cleared() {
                            let path = report
                                .login_warning_code()
                                .map(|s| {
                                    format!("/login?logout_warning={}", urlencoding::encode(&s))
                                })
                                .unwrap_or_else(|| "/login".into());
                            navigate(&path);
                        } else {
                            error.revise(|v| *v = report.retry_message());
                        }
                        busy.revise(|v| *v = false);
                    });
                }),
        ));
        col()
            .class("app-header-content")
            .fill((
                controls,
                preference_confirmation(scope, pending_preference),
                when(warning, move || {
                    sapid::alert("development-mode")
                        .theme(warning_theme.clone())
                        .severity(sapid::AlertSeverity::Danger)
                        .class("development-banner")
                        .content(t("server_status.dev_banner"))
                }),
                text().class("header-error").content(error),
                when(show_help, move || {
                    sapid::card()
                        .theme(help_theme.clone())
                        .class("shortcut-help")
                        .title(t("keyboard_shortcuts.title"))
                        .fill((
                            text().content(t("keyboard_shortcuts.routes")),
                            sapid::button()
                                .theme(help_theme.clone())
                                .label(t("common.close"))
                                .on_press(move || show_help.revise(|v| *v = false)),
                        ))
                }),
            ))
            .show_in(scope)
    })
}
