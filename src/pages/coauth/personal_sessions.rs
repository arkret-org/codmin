use glory::prelude::*;

use super::common;
use crate::api::coauth;
use crate::components::ui::{self, Danger, Field};
use crate::utils::i18n::t;
fn lifetime(input: &str) -> Result<u32, crate::utils::net::error::HttpError> {
    input
        .trim()
        .parse::<std::num::NonZeroU32>()
        .map(|seconds| seconds.get())
        .map_err(|_| {
            crate::utils::net::error::HttpError::message(t(
                "coauth.personal_sessions.invalid_lifetime",
            ))
        })
}

const HEADERS: &[&str] = &[
    "coauth.personal_sessions.id",
    "coauth.personal_sessions.user_id",
    "coauth.personal_sessions.name",
    "coauth.personal_sessions.created_at",
    "coauth.personal_sessions.last_active",
    "common.actions",
];
pub fn page(scope: &Scope, theme: sapid::Theme) -> impl Widget + use<> {
    let credential = common::CredentialReveal::new(scope);
    let reveal = credential.token;
    let row_theme = theme.clone();
    let (body, data) = common::cursor(
        scope,
        theme.clone(),
        HEADERS,
        "coauth.personal_sessions.no_sessions",
        |cursor| async move { coauth::list_personal_sessions(cursor.as_deref(), 25).await },
        move |scope, row, data, mutations| {
            let id = row.id.clone();
            let changed = data.clone();
            let revoke = ui::action_form_controlled(
                scope,
                &mutations,
                row.id.clone(),
                row_theme.clone(),
                t("coauth.personal_sessions.revoke"),
                vec![],
                Some(
                    Danger::new(common::suffix(&id))
                        .context(&id, "impact.personal_revoke", "recovery.new_token")
                        .without_reason(),
                ),
                move |_| {
                    let id = id.clone();
                    async move { coauth::revoke_personal_session(&id).await }
                },
                move || changed.reload(),
            );
            let id = row.id.clone();
            let revision = data.revision;
            let regenerate = ui::action_form_controlled(
                scope,
                &mutations,
                row.id.clone(),
                row_theme.clone(),
                t("coauth.personal_sessions.regenerate"),
                vec![Field::new(
                    "lifetime",
                    t("coauth.personal_sessions.lifetime"),
                    "3600",
                )],
                Some(
                    Danger::new(common::suffix(&id))
                        .context(&id, "impact.personal_regenerate", "recovery.replace_token")
                        .without_reason(),
                ),
                move |values| {
                    let id = id.clone();
                    async move {
                        let seconds = lifetime(&values["lifetime"])?;
                        credential
                            .submit(revision, coauth::regenerate_personal_session(&id, seconds))
                            .await
                    }
                },
                move || data.reload(),
            );
            vec![
                common::mono(row.id),
                common::mono(common::optional(row.user_id)),
                common::cell(common::optional(row.name)),
                common::muted(common::optional(row.created_at)),
                common::muted(common::optional(row.last_active_at)),
                common::group(vec![
                    ui::compact_action(
                        row_theme.clone(),
                        t("coauth.personal_sessions.regenerate"),
                        regenerate,
                    ),
                    ui::compact_action(
                        row_theme.clone(),
                        t("coauth.personal_sessions.revoke"),
                        revoke,
                    ),
                ]),
            ]
        },
    );
    let changed = data.clone();
    let revision = data.revision;
    let create = ui::action_form(
        scope,
        theme.clone(),
        t("common.create"),
        vec![
            Field::new("name", t("coauth.personal_sessions.name"), ""),
            Field::new("actor", t("coauth.personal_sessions.actor"), ""),
            Field::new("scope", t("coauth.personal_sessions.scope"), ""),
            Field::new("lifetime", t("coauth.personal_sessions.lifetime"), "3600"),
        ],
        None,
        move |values| async move {
            if values["name"].trim().is_empty() {
                return Err(crate::utils::net::error::HttpError::message(t(
                    "coauth.personal_sessions.name_required",
                )));
            }
            if values["actor"].trim().is_empty() || values["scope"].trim().is_empty() {
                return Err(crate::utils::net::error::HttpError::message(t(
                    "coauth.personal_sessions.actor_scope_required",
                )));
            }
            let request = coauth_admin_types::CreatePersonalSessionRequest {
                human_name: values["name"].trim().to_owned(),
                actor_user_id: values["actor"].trim().to_owned(),
                scope: values["scope"].trim().to_owned(),
                expires_in: Some(lifetime(&values["lifetime"])?),
            };
            credential
                .submit(revision, coauth::create_personal_session(request))
                .await
        },
        move || changed.reload(),
    );
    common::page(
        "coauth.personal_sessions.title",
        "coauth.personal_sessions.subtitle",
        vec![
            common::refresh(theme.clone(), data),
            ui::compact_action(theme.clone(), t("coauth.personal_sessions.create"), create),
        ],
        vec![
            credential.notice(),
            token_reveal(scope, theme, reveal),
            body,
        ],
    )
}
fn token_reveal(_scope: &Scope, theme: sapid::Theme, reveal: Cage<String>) -> ui::View {
    ui::reactive(reveal, move |scope, token| {
        if token.is_empty() {
            return Box::new(group());
        }
        let status = scope.cage(String::new());
        let weak = scope.downgrade();
        Box::new(
            sapid::card()
                .theme(theme.clone())
                .title(t("coauth.personal_sessions.token_reveal_title"))
                .fill((
                    text().content(t("coauth.personal_sessions.token_reveal_warning")),
                    text().class("one-shot-token").content(token.clone()),
                    sapid::button()
                        .theme(theme.clone())
                        .label(t("common.copy"))
                        .on_press(move || {
                            let Some(scope) = weak.upgrade() else {
                                return;
                            };
                            let token = token.clone();
                            let _ = scope.owner().spawn(async move {
                                let copied = copy_token(&token).await.is_ok();
                                status.revise(|v| {
                                    *v = t(if copied {
                                        "coauth.personal_sessions.token_copied"
                                    } else {
                                        "coauth.personal_sessions.copy_failed"
                                    })
                                });
                            });
                        }),
                    view().role(Role::Status).fill(text().content(status)),
                    sapid::button()
                        .theme(theme.clone())
                        .label(t("common.close"))
                        .on_press(move || reveal.revise(String::clear)),
                )),
        )
    })
}

async fn copy_token(token: &str) -> Result<(), wasm_bindgen::JsValue> {
    use wasm_bindgen::{JsCast, JsValue};

    // Missing APIs, synchronous exceptions and denied permissions all leave
    // the selectable token visible for manual copying.
    let navigator = web_sys::window().ok_or(JsValue::UNDEFINED)?.navigator();
    let clipboard = js_sys::Reflect::get(&navigator, &"clipboard".into())?;
    let write =
        js_sys::Reflect::get(&clipboard, &"writeText".into())?.dyn_into::<js_sys::Function>()?;
    let result = write
        .call1(&clipboard, &token.into())?
        .dyn_into::<js_sys::Promise>()?;
    wasm_bindgen_futures::JsFuture::from(result).await?;
    Ok(())
}
