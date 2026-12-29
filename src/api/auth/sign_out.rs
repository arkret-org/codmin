use super::*;

async fn send_credentialed_empty_post(path: &str) -> Result<TextResponse, HttpError> {
    let deadline = crate::utils::net::deadline::RequestDeadline::new(15_000).map_err(make_err)?;
    let response = Request::post(path)
        .header(HEADER_REQUEST_ID, &generate_request_id())
        .abort_signal(Some(&deadline.signal()))
        .header("Accept", "application/json")
        .credentials(RequestCredentials::Include)
        .send()
        .await
        .map_err(|error| make_err(error.to_string()))?;
    read_text_response(response).await
}

fn failed_request(label: &str, error: HttpError) -> LogoutStepStatus {
    if error.status == 0 {
        LogoutStepStatus::Failed(format!("{label} request failed before a response"))
    } else {
        LogoutStepStatus::Failed(format!("{label} request failed with HTTP {}", error.status))
    }
}

fn rejected_response(label: &str, status: u16) -> LogoutStepStatus {
    LogoutStepStatus::Failed(format!("{label} returned HTTP {status}"))
}

pub(super) fn classify_oauth_revoke(response: Result<TextResponse, HttpError>) -> LogoutStepStatus {
    match response {
        Ok(response) if (200..300).contains(&response.status) => LogoutStepStatus::Confirmed,
        Ok(response) => rejected_response("OAuth revoke", response.status),
        Err(error) => failed_request("OAuth revoke", error),
    }
}

pub(super) fn classify_principal_logout(
    response: Result<TextResponse, HttpError>,
) -> LogoutStepStatus {
    let response = match response {
        Ok(response) if (200..300).contains(&response.status) => response,
        Ok(response) => return rejected_response("Station logout", response.status),
        Err(error) => return failed_request("Station logout", error),
    };
    let Ok(outcome) =
        serde_json::from_str::<arkret_models_identity::AccountLogoutResponseBody>(&response.text)
    else {
        return LogoutStepStatus::Failed("Station logout returned an invalid response".to_owned());
    };
    if outcome.revoked {
        LogoutStepStatus::Confirmed
    } else {
        LogoutStepStatus::Failed("Station logout did not confirm session revocation".to_owned())
    }
}

pub(super) fn classify_cookie_logout(
    response: Result<TextResponse, HttpError>,
) -> LogoutStepStatus {
    let response = match response {
        Ok(response) if (200..300).contains(&response.status) => response,
        Ok(response) => return rejected_response("Browser cookie logout", response.status),
        Err(error) => return failed_request("Browser cookie logout", error),
    };
    let Ok(outcome) = serde_json::from_str::<coauth_account_types::LogoutOutcome>(&response.text)
    else {
        return LogoutStepStatus::Failed(
            "Browser cookie logout returned an invalid response".to_owned(),
        );
    };
    if outcome.status == "success" {
        LogoutStepStatus::Confirmed
    } else {
        LogoutStepStatus::Failed("Browser cookie logout did not confirm cookie removal".to_owned())
    }
}

pub async fn logout() -> LogoutReport {
    invalidate_refresh();
    let oauth_client_id = oauth_client_id();
    // The protocol hard-logout is authoritative for the account grant and
    // Principal-side device session. It runs before the standalone OAuth
    // revoke so token invalidation cannot prevent Principal-side cleanup.
    let principal_logout = classify_principal_logout(
        send_credentialed_empty_post("/_arkret/gate/account/logout").await,
    );

    // OAuth revocation remains a separate result. RFC 7009 success is conveyed
    // by a 2xx response, including the already-revoked/unknown-token case.
    let body = format!("client_id={oauth_client_id}");
    let oauth_revoke = classify_oauth_revoke(send_oauth_form_request("/oauth/revoke", &body).await);

    // coauth owns the HttpOnly browser-session cookie. Always attempt this
    // final local termination even when an upstream cleanup step failed; only
    // its typed success can authorize clearing the JS-visible marker.
    let cookie_logout =
        classify_cookie_logout(send_credentialed_empty_post("/_coauth/account/auth/logout").await);

    let report = LogoutReport {
        principal_logout,
        oauth_revoke,
        cookie_logout,
    };

    finalize_logout_report(&report);
    report
}
