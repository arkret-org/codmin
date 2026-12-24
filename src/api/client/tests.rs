use super::{build_url, format_admin_error, is_mutation_method};

#[test]
fn response_contract_rejects_missing_json_even_for_permissive_types() {
    use super::{NO_CONTENT, Success};
    #[derive(Debug, serde::Deserialize)]
    struct Required {
        #[serde(rename = "id")]
        _id: String,
    }
    #[derive(Debug, serde::Deserialize)]
    struct Optional {
        #[serde(rename = "id")]
        _id: Option<String>,
    }
    for error in [
        Success::<Optional>::json(200)
            .parse(204, "", Some("rid".into()), None)
            .unwrap_err(),
        Success::<Required>::json(200)
            .parse(204, "", Some("rid".into()), None)
            .unwrap_err(),
    ] {
        assert_eq!(error.request_id.as_deref(), Some("rid"));
        assert_eq!(error.status, 204);
        assert!(error.message.contains("expected HTTP 200"));
    }
    assert!(NO_CONTENT.parse(204, "", None, None).is_ok());
    assert!(NO_CONTENT.parse(200, "{}", None, None).is_err());
    assert!(NO_CONTENT.parse(204, "null", None, None).is_err());
    let created = Success::<Optional>::json(201);
    assert!(created.parse(201, "{}", None, None).is_ok());
    assert!(created.parse(200, "{}", None, None).is_err());
    assert!(created.parse(201, " ", None, None).is_err());
}

#[test]
fn refresh_replays_exactly_once_with_the_original_mutation_key() {
    use futures_util::FutureExt;
    let keys = std::cell::RefCell::new(Vec::new());
    let result = super::with_refresh(
        Some("original".into()),
        async |key: Option<&str>| {
            keys.borrow_mut().push(key.unwrap().to_owned());
            let mut error = super::HttpError::message("denied");
            error.status = 401;
            Err::<(), _>(error)
        },
        async || true,
    )
    .now_or_never()
    .unwrap();
    assert_eq!(result.unwrap_err().status, 401);
    assert_eq!(*keys.borrow(), ["original", "original"]);
}

#[test]
fn build_url_rejects_query_credentials() {
    assert!(build_url("/_coland/admin/actors", &[("access_token", "secret")]).is_err());
    assert!(build_url("/_coland/admin/actors?token=secret", &[]).is_err());
    assert!(build_url("/_coland/admin/actors?client_secret=secret", &[]).is_err());
    assert!(build_url("/_coland/admin/actors?oauth_code=secret", &[]).is_err());
}

#[test]
fn build_url_appends_query_params() {
    assert_eq!(
        build_url("/_coland/admin/actors", &[("cursor", "c1")]).unwrap(),
        "/_coland/admin/actors?cursor=c1"
    );
}

#[test]
fn mutation_methods_get_idempotency_keys() {
    assert!(is_mutation_method("POST"));
    assert!(is_mutation_method("delete"));
    assert!(!is_mutation_method("GET"));
}

#[test]
fn admin_error_preserves_retry_after() {
    // Canonical Problem Details body; retry_after falls back to the Retry-After
    // header when absent in the body.
    let (_, body) = format_admin_error(
        429,
        r#"{"type":"https://arkret.org/problems/rate_limited","title":"Rate limited","status":429,"detail":"slow down","recovery_class":"retry_exact_backoff","instance":"r"}"#,
        Some(2000),
    );

    assert_eq!(body.unwrap().retry_after_ms, Some(2000));
}

#[test]
fn admin_error_reads_canonical_code() {
    let (_, body) = format_admin_error(
        403,
        r#"{"type":"https://arkret.org/problems/capability_denied","title":"Capability denied","status":403,"recovery_class":"fail_terminal_no_retry","detail":"no","instance":"r"}"#,
        None,
    );
    assert_eq!(body.unwrap().code, "capability_denied");
}
