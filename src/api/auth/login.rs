use super::*;

fn generate_code_verifier() -> String {
    random_token(32)
}

pub(super) async fn compute_code_challenge(verifier: &str) -> Result<String, HttpError> {
    let crypto = browser_window()?
        .crypto()
        .map_err(js_error)
        .map_err(make_err)?;
    let subtle = crypto.subtle();
    let data = js_sys::Uint8Array::from(verifier.as_bytes());
    let promise = subtle
        .digest_with_str_and_buffer_source("SHA-256", &data)
        .map_err(js_error)
        .map_err(make_err)?;
    let result = JsFuture::from(promise)
        .await
        .map_err(js_error)
        .map_err(make_err)?;
    let buffer = result
        .dyn_into::<js_sys::ArrayBuffer>()
        .map_err(|_| make_err("SHA-256 digest returned an unexpected value".into()))?;
    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
    Ok(base64url_encode(&bytes))
}

pub async fn start_oauth_login() -> Result<(), HttpError> {
    let oauth_client_id = oauth_client_id();
    let verifier = generate_code_verifier();
    let challenge = compute_code_challenge(&verifier).await?;
    let state = generate_code_verifier();
    let nonce = generate_code_verifier();
    let scope = build_oauth_scope();

    let session = session_storage()?;
    session
        .set_item(PKCE_VERIFIER_KEY, &verifier)
        .map_err(js_error)
        .map_err(make_err)?;
    session
        .set_item(OAUTH_STATE_KEY, &state)
        .map_err(js_error)
        .map_err(make_err)?;
    session
        .set_item(OAUTH_NONCE_KEY, &nonce)
        .map_err(js_error)
        .map_err(make_err)?;

    let redirect_uri = {
        let origin = current_origin()?;
        format!("{origin}/oauth/callback")
    };

    let coauth_base =
        coauth_public_base().ok_or_else(|| make_err("Missing coauth public URL".into()))?;

    let auth_url = format!(
        "{coauth_base}/authorize?response_type=code\
         &client_id={oauth_client_id}\
         &redirect_uri={}\
         &code_challenge={challenge}\
         &code_challenge_method=S256\
         &scope={}\
         &state={}\
         &nonce={}",
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(&scope),
        urlencoding::encode(&state),
        urlencoding::encode(&nonce),
    );

    browser_window()?
        .location()
        .set_href(&auth_url)
        .map_err(js_error)
        .map_err(make_err)?;
    Ok(())
}

pub async fn handle_oauth_callback(code: &str, state: Option<&str>) -> Result<(), HttpError> {
    let oauth_client_id = oauth_client_id();
    let session = session_storage()?;
    let verifier = session
        .get_item(PKCE_VERIFIER_KEY)
        .ok()
        .flatten()
        .ok_or_else(|| make_err("Missing PKCE verifier".into()))?;
    let expected_state = session
        .get_item(OAUTH_STATE_KEY)
        .ok()
        .flatten()
        .ok_or_else(|| make_err("Missing OAuth state".into()))?;
    if state != Some(expected_state.as_str()) {
        session.remove_item(PKCE_VERIFIER_KEY).ok();
        session.remove_item(OAUTH_STATE_KEY).ok();
        session.remove_item(OAUTH_NONCE_KEY).ok();
        return Err(make_err("OAuth state validation failed".into()));
    }
    let expected_nonce = session.get_item(OAUTH_NONCE_KEY).ok().flatten();
    session.remove_item(PKCE_VERIFIER_KEY).ok();
    session.remove_item(OAUTH_STATE_KEY).ok();
    session.remove_item(OAUTH_NONCE_KEY).ok();

    let redirect_uri = {
        let origin = current_origin()?;
        format!("{origin}/oauth/callback")
    };

    let expected_nonce = expected_nonce
        .filter(|n| !n.is_empty())
        .ok_or_else(|| make_err("Missing OAuth nonce".into()))?;
    let form_body = format!(
        "grant_type=authorization_code\
         &code={}\
         &redirect_uri={}\
         &client_id={oauth_client_id}\
         &code_verifier={}",
        urlencoding::encode(code),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(&verifier),
    );

    invalidate_refresh();
    let response = send_oauth_form_request("/oauth/token", &form_body).await?;
    if response.status >= 400 {
        return Err(make_err(format!(
            "Token exchange failed ({})",
            response.status
        )));
    }

    clear_session_marker();
    // S5: the bearer credential rides back as an httpOnly cookie set by
    // coauth, NOT in the JSON body. We still parse the body for
    // optional metadata (id_token nonce, expiry hint, scope) but never
    // touch `access_token` / `refresh_token` even if the server
    // returns them on the wire.
    let token_resp: TokenResponse =
        serde_json::from_str(&response.text).map_err(|e| make_err(e.to_string()))?;

    // An optional ID token can veto a mismatched exchange. Only the
    // authenticated viewer response can establish admin access.
    if let Some(token) = token_resp.id_token.as_deref()
        && extract_unsigned_id_token_nonce(token).as_ref() != Some(&expected_nonce)
    {
        let report = logout().await;
        let message = if report.local_cookie_cleared() {
            "OAuth nonce validation failed"
        } else {
            "OAuth nonce validation failed. Browser session cleanup was not confirmed."
        };
        return Err(make_err(message.to_owned()));
    }

    let viewer = crate::api::viewer::get_viewer().await?;
    if !has_admin_access(viewer.is_server_admin) {
        return Err(make_err(crate::utils::i18n::t("auth.admin_required")));
    }
    storage::set_item("user_id", viewer.principal_id.as_str());
    if let Some(profile) = viewer.profile.as_ref() {
        storage::set_item("user_display_name", &profile.display_name);
    }
    persist_token_expiry(token_resp.expires_in);
    storage::set_item(SESSION_ACTIVE_KEY, "1");
    Ok(())
}
