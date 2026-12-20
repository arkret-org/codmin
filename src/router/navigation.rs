use super::*;

pub(super) fn navigation(
    theme: sapid::Theme,
    current: Page,
    collapsed: Cage<bool>,
    mobile: Bond<bool>,
) -> impl Widget {
    widget(move |scope| {
        let class = scope.bond(move || {
            if collapsed.get() && !mobile.get() {
                "codmin-navigation nav-collapsed".to_owned()
            } else {
                "codmin-navigation".to_owned()
            }
        });
        let query = scope.cage(String::new());
        scope.effect(move || {
            if collapsed.get() && !mobile.get() {
                query.revise(String::clear);
            }
        });
        let result_theme = theme.clone();
        let groups = crate::components::ui::reactive(query, move |scope, query| {
            navigation_groups(
                scope,
                result_theme.clone(),
                current,
                &query,
                collapsed,
                mobile,
            )
        });
        col()
            .class(class)
            .fill((
                row().class("sidebar-brand").fill((
                    view().class("sidebar-brand-mark"),
                    text().class("sidebar-brand-name").content("Arkret Admin"),
                )),
                sapid::text_field()
                    .theme(theme.clone())
                    .class("navigation-search")
                    .name(t("nav.search"))
                    .placeholder(t("nav.search"))
                    .value(query)
                    .on_value_change(move |next| query.revise(|value| *value = next)),
                groups,
            ))
            .show_in(scope)
    })
}
fn navigation_groups(
    scope: &Scope,
    theme: sapid::Theme,
    current: Page,
    query: &str,
    collapsed: Cage<bool>,
    mobile: Bond<bool>,
) -> crate::components::ui::View {
    type Entry = (String, String, &'static str);
    let entries = |items: &[(&str, &str, &'static str)]| -> Vec<Entry> {
        items
            .iter()
            .map(|(label, path, icon)| (t(label), path.to_string(), *icon))
            .collect()
    };
    let mut sections = vec![
        (
            "nav.group_overview",
            entries(&[("nav.dashboard", "/", "dashboard")]),
        ),
        (
            "nav.group_access",
            entries(&[
                ("nav.actors", "/actors", "users"),
                ("nav.devices", "/devices", "device"),
                ("nav.handles", "/handles", "key"),
                ("nav.capabilities", "/capabilities", "shield"),
                ("nav.invite_tokens", "/invite-tokens", "key"),
                ("nav.key_backup", "/key-backup", "key"),
            ]),
        ),
        (
            "nav.group_realms",
            entries(&[
                ("nav.realms", "/realms", "shield"),
                ("nav.spaces", "/spaces", "chat"),
            ]),
        ),
        (
            "nav.group_infrastructure",
            entries(&[
                ("nav.federation", "/federation", "globe"),
                ("nav.media", "/media", "image"),
                ("nav.service_routes", "/service-routes", "layers"),
            ]),
        ),
        (
            "nav.group_audit",
            entries(&[("nav.audit", "/audit", "file")]),
        ),
        (
            "nav.group_configuration",
            entries(&[
                ("nav.policy", "/policy", "file"),
                ("nav.server_status", "/server-status", "activity"),
                ("nav.hardening", "/hardening", "shield"),
            ]),
        ),
    ];
    if crate::utils::net::session::has_coauth() {
        sections[1].1.extend(entries(&[
            ("nav.coauth_accounts", "/coauth/accounts", "users"),
            ("nav.oauth2_sessions", "/coauth/oauth2-sessions", "key"),
            ("nav.personal_tokens", "/coauth/personal-sessions", "key"),
            (
                "nav.registration_tokens",
                "/coauth/registration-tokens",
                "key",
            ),
            ("nav.upstream_links", "/coauth/upstream-links", "link"),
        ]));
        sections[4]
            .1
            .extend(entries(&[("nav.audit_log", "/coauth/audit-log", "file")]));
        sections[5].1.extend(entries(&[
            (
                "nav.upstream_providers",
                "/coauth/upstream-providers",
                "link",
            ),
            (
                "nav.notification_channels",
                "/coauth/notification-channels",
                "mail",
            ),
            (
                "nav.notification_templates",
                "/coauth/notification-templates",
                "file",
            ),
            (
                "nav.connector_health",
                "/coauth/connector-health",
                "activity",
            ),
        ]));
    }
    let route = resolve(&current_path());
    if matches!(
        route.page,
        Page::RealmShow
            | Page::RealmAuthority
            | Page::RealmLinks
            | Page::RealmMediaService
            | Page::RealmOrganization
    ) && let Some(id) = route.params.first().filter(|id| id.as_str() != "_")
    {
        for (label, suffix, icon) in [
            ("nav.realm_authority", "authority", "shield"),
            ("nav.realm_links", "links", "link"),
            ("media_service.title", "media-service", "video"),
            ("realm_organization.title", "organization", "building"),
        ] {
            sections[2].1.push((
                t(label),
                format!("/realms/{}/{}", urlencoding::encode(id), suffix),
                icon,
            ));
        }
    }
    let query = query.trim().to_lowercase();
    let mut children: Vec<crate::components::ui::View> = vec![];
    for (index, (label, items)) in sections.into_iter().enumerate() {
        let expanded = !query.is_empty()
            || items
                .iter()
                .any(|(_, href, _)| nav_active(current, resolve(href).page));
        let group_matches = t(label).to_lowercase().contains(&query);
        let links: Vec<crate::components::ui::View> = items
            .into_iter()
            .filter(|(label, href, _)| {
                query.is_empty()
                    || group_matches
                    || label.to_lowercase().contains(&query)
                    || href.to_lowercase().contains(&query)
            })
            .map(|(label, href, icon)| {
                Box::new(
                    sapid::anchor()
                        .theme(theme.clone())
                        .unstyled()
                        .class(format!("sidebar-nav-link nav-icon-{icon}"))
                        .label(label.clone())
                        .name(label)
                        .current(nav_active(current, resolve(&href).page).then_some(Current::Page))
                        .href(href),
                ) as crate::components::ui::View
            })
            .collect();
        if links.is_empty() {
            continue;
        }
        let title = t(label);
        let mut body = Some(links);
        let open = scope.cage(expanded);
        children.push(Box::new(
            sapid::collapsible(format!("nav-group-{index}"))
                .unstyled()
                .class("sidebar-section sidebar-nav-group")
                .label(title.clone())
                .open(scope.bond(move || open.get() || (collapsed.get() && !mobile.get())))
                .on_open_change(move |value| open.revise(|current| *current = value))
                .trigger_content(move || {
                    text().class("sidebar-section-label").content(title.clone())
                })
                .content_policy(sapid::ContentPolicy::KeepMounted)
                .content(move || col().fill(body.take().unwrap_or_default())),
        ));
    }
    if children.is_empty() {
        children.push(Box::new(
            text().class("nav-empty").content(t("nav.no_match")),
        ));
    }
    Box::new(col().class("navigation-groups").fill(children))
}
fn nav_active(current: Page, target: Page) -> bool {
    current == target
        || matches!(
            (current, target),
            (Page::ActorShow, Page::ActorList)
                | (
                    Page::RealmShow
                        | Page::RealmAuthority
                        | Page::RealmLinks
                        | Page::RealmMediaService
                        | Page::RealmOrganization,
                    Page::RealmList
                )
                | (Page::SpaceShow, Page::SpaceList)
                | (Page::HandleShow, Page::HandleList)
                | (Page::FederationShow, Page::FederationList)
                | (Page::ServiceRouteShow, Page::ServiceRouteList)
                | (Page::CoauthAccountShow, Page::CoauthAccountList)
                | (Page::CoauthAccountDevices, Page::CoauthAccountList)
        )
}
