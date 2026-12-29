use glory::prelude::*;

use crate::api::auth;
use crate::pages;
use crate::utils::i18n::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub page: Page,
    pub params: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Login,
    Callback,
    NotFound,
    Dashboard,
    ActorList,
    ActorShow,
    RealmList,
    RealmShow,
    RealmAuthority,
    SpaceList,
    SpaceShow,
    MediaList,
    FederationList,
    FederationShow,
    DeviceList,
    CapabilityList,
    HandleList,
    HandleShow,
    RealmLinks,
    RealmMediaService,
    RealmOrganization,
    KeyBackupList,
    AuditLog,
    InviteTokenList,
    PolicyList,
    ServerStatus,
    ServiceRouteList,
    ServiceRouteShow,
    HardeningDashboard,
    CoauthAuditLog,
    CoauthAccountList,
    CoauthAccountShow,
    CoauthAccountDevices,
    CoauthOAuth2Sessions,
    CoauthPersonalSessions,
    CoauthUpstreamProviders,
    CoauthUpstreamLinks,
    CoauthRegistrationTokens,
    CoauthNotificationChannels,
    CoauthNotificationTemplates,
    CoauthConnectorHealth,
}

pub fn resolve(path: &str) -> Route {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let raw: Vec<_> = path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let decoded: Option<Vec<String>> = raw
        .iter()
        .map(|part| urlencoding::decode(part).ok().map(|v| v.into_owned()))
        .collect();
    let Some(parts) = decoded else {
        return Route {
            page: Page::NotFound,
            params: vec![],
        };
    };
    let parts: Vec<_> = parts.iter().map(String::as_str).collect();
    let (page, params) = match parts.as_slice() {
        ["login"] => (Page::Login, vec![]),
        ["oauth", "callback"] => (Page::Callback, vec![]),
        [] => (Page::Dashboard, vec![]),
        ["actors"] => (Page::ActorList, vec![]),
        ["actors", p1] => (Page::ActorShow, vec![p1.to_string()]),
        ["realms"] => (Page::RealmList, vec![]),
        ["realms", p1] => (Page::RealmShow, vec![p1.to_string()]),
        ["realms", p1, "authority"] => (Page::RealmAuthority, vec![p1.to_string()]),
        ["spaces"] => (Page::SpaceList, vec![]),
        ["spaces", p1] => (Page::SpaceShow, vec![p1.to_string()]),
        ["media"] => (Page::MediaList, vec![]),
        ["federation"] => (Page::FederationList, vec![]),
        ["federation", p1] => (Page::FederationShow, vec![p1.to_string()]),
        ["devices"] => (Page::DeviceList, vec![]),
        ["capabilities"] => (Page::CapabilityList, vec![]),
        ["handles"] => (Page::HandleList, vec![]),
        ["handles", p1] => (Page::HandleShow, vec![p1.to_string()]),
        ["realms", p1, "links"] => (Page::RealmLinks, vec![p1.to_string()]),
        ["realms", p1, "media-service"] => (Page::RealmMediaService, vec![p1.to_string()]),
        ["realms", p1, "organization"] => (Page::RealmOrganization, vec![p1.to_string()]),
        ["key-backup"] => (Page::KeyBackupList, vec![]),
        ["audit"] => (Page::AuditLog, vec![]),
        ["invite-tokens"] => (Page::InviteTokenList, vec![]),
        ["policy"] => (Page::PolicyList, vec![]),
        ["server-status"] => (Page::ServerStatus, vec![]),
        ["service-routes"] => (Page::ServiceRouteList, vec![]),
        ["service-routes", p1, p2] => {
            (Page::ServiceRouteShow, vec![p1.to_string(), p2.to_string()])
        }
        ["hardening"] => (Page::HardeningDashboard, vec![]),
        ["coauth", "audit-log"] => (Page::CoauthAuditLog, vec![]),
        ["coauth", "accounts"] => (Page::CoauthAccountList, vec![]),
        ["coauth", "accounts", p2] => (Page::CoauthAccountShow, vec![p2.to_string()]),
        ["coauth", "accounts", p2, "devices"] => (Page::CoauthAccountDevices, vec![p2.to_string()]),
        ["coauth", "oauth2-sessions"] => (Page::CoauthOAuth2Sessions, vec![]),
        ["coauth", "personal-sessions"] => (Page::CoauthPersonalSessions, vec![]),
        ["coauth", "upstream-providers"] => (Page::CoauthUpstreamProviders, vec![]),
        ["coauth", "upstream-links"] => (Page::CoauthUpstreamLinks, vec![]),
        ["coauth", "registration-tokens"] => (Page::CoauthRegistrationTokens, vec![]),
        ["coauth", "notification-channels"] => (Page::CoauthNotificationChannels, vec![]),
        ["coauth", "notification-templates"] => (Page::CoauthNotificationTemplates, vec![]),
        ["coauth", "connector-health"] => (Page::CoauthConnectorHealth, vec![]),
        _ => (Page::NotFound, vec![]),
    };
    Route { page, params }
}

pub fn current_path() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().pathname().ok())
            .unwrap_or_else(|| "/".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        "/".into()
    }
}
#[cfg(target_arch = "wasm32")]
mod history;

pub fn navigate(path: &str) {
    #[cfg(target_arch = "wasm32")]
    if history::visit(path) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.location().assign(path);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = path;
}

#[derive(Clone)]
enum PreferenceChange {
    Language(crate::utils::i18n::Language),
    Theme(String),
}

fn apply_preference(choice: PreferenceChange) {
    match choice {
        PreferenceChange::Language(language) => crate::utils::i18n::set_language(language),
        PreferenceChange::Theme(theme) => crate::components::theme::set_theme(&theme),
    }
    #[cfg(target_arch = "wasm32")]
    history::refresh();
}

fn request_preference(
    choice: PreferenceChange,
    pending: Cage<Option<PreferenceChange>>,
    error: Cage<String>,
) {
    use crate::utils::drafts::{self, State};
    match drafts::state() {
        State::Clean => apply_preference(choice),
        State::Unsaved => pending.revise(|value| *value = Some(choice)),
        State::Busy => error.revise(|value| *value = t("preferences.wait_for_operation")),
    }
}

fn preference_confirmation(
    scope: &Scope,
    pending: Cage<Option<PreferenceChange>>,
) -> crate::components::ui::View {
    Box::new(
        sapid::alert_dialog(format!("preference-change-{}", scope.id().slot()))
            .unstyled()
            .class("admin-action-dialog preference-change-dialog")
            .label(t("preferences.reload_title"))
            .title(t("preferences.reload_title"))
            .description(t("preferences.reload_warning"))
            .cancel_label(t("preferences.keep_editing"))
            .confirm_label(t("preferences.discard_and_apply"))
            .confirm_variant(sapid::ButtonVariant::Danger)
            .show_trigger(false)
            .open(pending.map(|choice| choice.is_some()))
            .on_open_change(move |open| {
                if !open {
                    pending.revise(|value| *value = None);
                }
            })
            .on_confirm(move || {
                if let Some(choice) = pending.get_untracked() {
                    apply_preference(choice);
                }
            }),
    )
}

pub fn app(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let route = resolve(&current_path());
    let require_oauth =
        matches!(route.page, Page::Login | Page::Callback) || !auth::is_authenticated();
    pages::login::configured(scope, theme.clone(), require_oauth, move |_| {
        Box::new(configured_app(theme.clone(), route.clone()))
    })
}

fn configured_app(theme: sapid::Theme, route: Route) -> impl Widget + use<> {
    widget(move |scope| match route.page {
        Page::Login => pages::login::page(scope, theme.clone()).show_in(scope),
        Page::Callback => pages::oauth_callback::page(scope, theme.clone()).show_in(scope),
        _ if !auth::is_authenticated() => {
            // Keep the validated configuration and WASM instance on first visit.
            #[cfg(target_arch = "wasm32")]
            if let Some(window) = web_sys::window() {
                let _ = window.history().and_then(|history| {
                    history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some("/login"))
                });
            }
            pages::login::page(scope, theme.clone()).show_in(scope)
        }
        _ => {
            let live = scope.cage(true);
            crate::browser::session_sync(scope, live)?;
            authenticated(scope, theme.clone(), route.clone(), live).show_in(scope)
        }
    })
}

fn authenticated(
    scope: &Scope,
    theme: sapid::Theme,
    route: Route,
    live: Cage<bool>,
) -> impl Widget + use<> {
    let verdict = scope.cage(None::<bool>);
    let message = scope.cage(t("common.loading"));
    let busy = scope.cage(false);
    probe(scope, verdict, message, busy);
    let allowed = scope.bond(move || live.get() && verdict.get() == Some(true));
    let rejected = scope.bond(move || verdict.get() == Some(false));
    let no_theme = theme.clone();
    let wait_theme = theme.clone();
    let weak = scope.downgrade();
    let active = scope.cage(route);
    when(allowed, move || {
        widget(move |scope| {
            #[cfg(target_arch = "wasm32")]
            history::listen(scope, active)?;
            crate::components::ui::reactive(active, |_, route| {
                let theme = crate::appearance::theme(
                    crate::components::theme::get_resolved_theme() == "dark",
                );
                Box::new(shell(theme, route))
            })
            .show_in(scope)
        })
    })
    .otherwise(move || {
        let denied_theme = no_theme.clone();
        let pending_theme = wait_theme.clone();
        let weak = weak.clone();
        when(rejected, move || {
            widget({
                let theme = denied_theme.clone();
                move |scope| pages::not_authorized::page(scope, theme.clone()).show_in(scope)
            })
        })
        .otherwise(move || {
            col().class("session-check").fill((
                sapid::text().theme(pending_theme.clone()).content(message),
                sapid::button()
                    .theme(pending_theme.clone())
                    .label(t("common.retry"))
                    .enabled(scope_enabled(busy))
                    .on_press({
                        let weak = weak.clone();
                        move || {
                            if let Some(scope) = weak.upgrade() {
                                probe(&scope, verdict, message, busy);
                            }
                        }
                    }),
            ))
        })
    })
}
fn scope_enabled(busy: Cage<bool>) -> Vary<bool> {
    busy.map(|busy| !*busy).into()
}
fn probe(scope: &Scope, verdict: Cage<Option<bool>>, message: Cage<String>, busy: Cage<bool>) {
    if busy.get_untracked() {
        return;
    }
    busy.revise(|v| *v = true);
    let result = scope.owner().spawn(async move {
        match auth::verify_admin().await {
            Ok(allowed) => verdict.revise(|v| *v = Some(allowed)),
            Err(err) if err.status == 401 || err.status == 403 => {
                verdict.revise(|v| *v = Some(false))
            }
            Err(err) => message.revise(|v| *v = format!("Admin check failed: {}", err.message)),
        }
        busy.revise(|v| *v = false);
    });
    if let Err(err) = result {
        message.revise(|v| *v = err.to_string());
        busy.revise(|v| *v = false);
    }
}

mod shell;
use shell::shell;
mod navigation;
use navigation::navigation;
fn content(theme: sapid::Theme, route: Route) -> impl Widget {
    widget(move |scope| match route.page {
        Page::Dashboard => pages::dashboard::page(scope, theme.clone()).show_in(scope),
        Page::ActorList => pages::actors::list::page(scope, theme.clone()).show_in(scope),
        Page::ActorShow => {
            pages::actors::show::page(scope, theme.clone(), route.params[0].clone()).show_in(scope)
        }
        Page::RealmList => pages::realms::list::page(scope, theme.clone()).show_in(scope),
        Page::RealmShow => {
            pages::realms::show::page(scope, theme.clone(), route.params[0].clone()).show_in(scope)
        }
        Page::RealmAuthority => {
            pages::realms::authority::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::SpaceList => pages::spaces::list::page(scope, theme.clone()).show_in(scope),
        Page::SpaceShow => {
            pages::spaces::show::page(scope, theme.clone(), route.params[0].clone()).show_in(scope)
        }
        Page::MediaList => pages::media::page(scope, theme.clone()).show_in(scope),
        Page::FederationList => pages::federation::list::page(scope, theme.clone()).show_in(scope),
        Page::FederationShow => {
            pages::federation::show::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::DeviceList => pages::devices::page(scope, theme.clone()).show_in(scope),
        Page::CapabilityList => pages::capabilities::page(scope, theme.clone()).show_in(scope),
        Page::HandleList => pages::handles::page(scope, theme.clone()).show_in(scope),
        Page::HandleShow => {
            pages::handles::show_page(scope, theme.clone(), route.params[0].clone()).show_in(scope)
        }
        Page::RealmLinks => {
            pages::realms::links::page(scope, theme.clone(), route.params[0].clone()).show_in(scope)
        }
        Page::RealmMediaService => {
            pages::realms::media_service::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::RealmOrganization => {
            pages::realms::organization::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::KeyBackupList => pages::key_backup::page(scope, theme.clone()).show_in(scope),
        Page::AuditLog => pages::audit::page(scope, theme.clone()).show_in(scope),
        Page::InviteTokenList => pages::invite_tokens::page(scope, theme.clone()).show_in(scope),
        Page::PolicyList => pages::policy::page(scope, theme.clone()).show_in(scope),
        Page::ServerStatus => pages::server_status::page(scope, theme.clone()).show_in(scope),
        Page::ServiceRouteList => {
            pages::service_routes::list::page(scope, theme.clone()).show_in(scope)
        }
        Page::ServiceRouteShow => pages::service_routes::show::page(
            scope,
            theme.clone(),
            route.params[0].clone(),
            route.params[1].clone(),
        )
        .show_in(scope),
        Page::HardeningDashboard => pages::hardening::page(scope, theme.clone()).show_in(scope),
        Page::CoauthAuditLog => pages::coauth::audit_log::page(scope, theme.clone()).show_in(scope),
        Page::CoauthAccountList => {
            pages::coauth::accounts::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthAccountShow => {
            pages::coauth::account_detail::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::CoauthAccountDevices => {
            pages::coauth::devices::page(scope, theme.clone(), route.params[0].clone())
                .show_in(scope)
        }
        Page::CoauthOAuth2Sessions => {
            pages::coauth::oauth2_sessions::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthPersonalSessions => {
            pages::coauth::personal_sessions::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthUpstreamProviders => {
            pages::coauth::upstream_providers::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthUpstreamLinks => {
            pages::coauth::upstream_links::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthRegistrationTokens => {
            pages::coauth::registration_tokens::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthNotificationChannels => {
            pages::coauth::notification_channels::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthNotificationTemplates => {
            pages::coauth::notification_templates::page(scope, theme.clone()).show_in(scope)
        }
        Page::CoauthConnectorHealth => {
            pages::coauth::connector_health::page(scope, theme.clone()).show_in(scope)
        }
        _ => col()
            .fill((
                sapid::title(1)
                    .theme(theme.clone())
                    .content(t("not_found.title")),
                sapid::anchor()
                    .theme(theme.clone())
                    .label(t("not_found.go_dashboard"))
                    .href("/"),
            ))
            .show_in(scope),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_decode_parameters_and_reject_unknown_paths() {
        assert_eq!(
            resolve("/coauth/accounts/alice%40example/devices").page,
            Page::CoauthAccountDevices
        );
        assert_eq!(
            resolve("/coauth/accounts/alice%40example/devices").params,
            ["alice@example"]
        );
        assert_eq!(
            resolve("/realms/realm-1/authority").page,
            Page::RealmAuthority
        );
        assert_eq!(
            resolve("/oauth/callback?code=abc&state=def").page,
            Page::Callback
        );
        assert_eq!(resolve("/unknown").page, Page::NotFound);
    }
}
