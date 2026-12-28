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

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn retry_advice_preserves_both_sources_and_formats_only_the_effective_floor() {
    use arkret_wire::RetryHint::*;
    for (header, body, hint, seconds) in [
        (Some("2"), None, FloorMs(2000), Some(2)),
        (None, Some(750), FloorMs(750), Some(1)),
        (Some("1"), Some(750), FloorMs(1000), Some(1)),
        (Some("3"), Some(1500), FloorMs(3000), Some(3)),
        (None, Some(1001), FloorMs(1001), Some(2)),
        (Some("0"), Some(750), FloorMs(0), None),
        (None, None, Absent, None),
        (Some(""), Some(750), MalformedOrOverflow, None),
        (Some("1, 2"), Some(750), MalformedOrOverflow, None),
        (Some("+1"), Some(750), MalformedOrOverflow, None),
    ] {
        let problem =
            arkret_wire::Problem::from_code("rate_limited", "slow down").with_retry_after_ms(body);
        let err = format_admin_error(
            429,
            &serde_json::to_string(&problem).unwrap(),
            None,
            header.map(str::to_owned),
            arkret_canonical::Timestamp::UNIX_EPOCH,
        );
        assert_eq!(err.retry_hint, hint);
        assert_eq!(err.retry_after_header.as_deref(), header);
        assert_eq!(err.body.as_ref().unwrap().retry_after_ms(), body);
        let mut expected = super::display_error("rate_limited", 429, "slow down");
        if let Some(delay) = seconds {
            expected.push(' ');
            expected.push_str(
                &crate::utils::i18n::t("common.retry_after")
                    .replace("{seconds}", &delay.to_string()),
            );
        }
        assert_eq!(err.to_string(), expected);
    }
    let bad = format_admin_error(
        429,
        "not JSON",
        None,
        None,
        arkret_canonical::Timestamp::UNIX_EPOCH,
    );
    assert_eq!(bad.retry_hint, MalformedOrOverflow);
}

#[test]
fn admin_error_reads_canonical_code() {
    let error = format_admin_error(
        403,
        r#"{"type":"https://arkret.org/problems/capability_denied","title":"Capability denied","status":403,"recovery_class":"fail_terminal_no_retry","detail":"no","instance":"r"}"#,
        None,
        None,
        arkret_canonical::Timestamp::UNIX_EPOCH,
    );
    assert_eq!(error.body.unwrap().code(), "capability_denied");
}

#[cfg(target_arch = "wasm32")]
mod browser {
    use wasm_bindgen::prelude::*;

    use super::super::*;

    #[wasm_bindgen(inline_js = r#"
        let original;
        export function delayBody() {
            original = window.fetch;
            window.fetch = async function(request) {
                if (!request.url.endsWith("/slow-body-test")) return original.call(window, request);
                return new Response(new ReadableStream({
                    start(controller) {
                        setTimeout(() => {
                            controller.enqueue(new TextEncoder().encode('{"ok":true}'));
                            controller.close();
                        }, 2000);
                    }
                }));
            };
        }
        let refreshes, attempts;
        export function mockRefresh(seconds) {
            original = window.fetch;
            refreshes = 0;
            attempts = new Map();
            window.fetch = async function(request) {
                if (request.url.endsWith("/oauth/token")) {
                    refreshes++;
                    await new Promise(resolve => setTimeout(resolve, 30));
                    return Response.json({expires_in: seconds});
                }
                if (!request.url.endsWith("/write-test")) return original.call(window, request);
                const key = request.headers.get("Idempotency-Key");
                attempts.set(key, (attempts.get(key) || 0) + 1);
                return attempts.get(key) === 1 ? new Response("", {status: 401}) : Response.json(true);
            };
        }
        export function checkRefresh(count) {
            return refreshes === 1 && attempts.size === count &&
                [...attempts].every(([key, count]) => key && count === 2);
        }
        export function restoreFetch() { window.fetch = original; }
    "#)]
    extern "C" {
        #[wasm_bindgen(js_name = delayBody)]
        fn delay_body();
        #[wasm_bindgen(js_name = mockRefresh)]
        fn mock_refresh(seconds: u32);
        #[wasm_bindgen(js_name = checkRefresh)]
        fn check_refresh(count: u32) -> bool;
        #[wasm_bindgen(js_name = restoreFetch)]
        fn restore_fetch();
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn header_latency_is_recorded_before_a_two_second_body() {
        let start = js_sys::Date::now();
        let before = perf::header_latency().1;
        delay_body();
        let success = Success::<serde_json::Value>::json(200);
        let mut request = Box::pin(raw_fetch("/slow-body-test", "GET", None, &success, None));
        let (sample, result) = futures_util::future::join(
            async {
                gloo_timers::future::TimeoutFuture::new(250).await;
                perf::header_latency()
            },
            &mut request,
        )
        .await;
        restore_fetch();
        assert_eq!(result.unwrap()["ok"], true);
        assert!(js_sys::Date::now() - start >= 1950.0);
        assert_eq!(sample.1, before + 1);
        assert_eq!(perf::header_latency(), sample);
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn four_http_writes_replay_once_without_losing_a_short_session() {
        use crate::api::auth::{SESSION_ACTIVE_KEY, invalidate_refresh, is_authenticated};
        use crate::utils::storage;

        for seconds in [30, 60, 61, 300] {
            invalidate_refresh();
            storage::set_item(SESSION_ACTIVE_KEY, "1");
            storage::remove_item("token_expires_at_ms");
            mock_refresh(seconds);
            let write = || api_client::<bool, _>("/write-test", "POST", Some(true));
            let results = futures_util::future::join4(write(), write(), write(), write()).await;
            restore_fetch();
            assert!(check_refresh(4));
            assert!(is_authenticated());
            assert!(
                results.0.unwrap()
                    && results.1.unwrap()
                    && results.2.unwrap()
                    && results.3.unwrap()
            );
        }
        storage::remove_item(SESSION_ACTIVE_KEY);
        storage::remove_item("token_expires_at_ms");
        invalidate_refresh();
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    async fn proactive_refresh_and_a_pending_unauthorized_request_share_one_result() {
        use crate::api::auth::{
            RefreshRound, SESSION_ACTIVE_KEY, invalidate_refresh, is_authenticated,
        };
        use crate::utils::storage;

        invalidate_refresh();
        storage::set_item(SESSION_ACTIVE_KEY, "1");
        storage::remove_item("token_expires_at_ms");
        let pending = RefreshRound::before_request().await.unwrap();
        storage::set_item("token_expires_at_ms", "0");
        mock_refresh(30);
        let (proactive, retry) = futures_util::future::join(
            RefreshRound::before_request(),
            pending.handle_unauthorized(),
        )
        .await;
        restore_fetch();
        assert!(proactive.is_ok() && retry);
        assert!(check_refresh(0));
        assert!(is_authenticated());
        storage::remove_item(SESSION_ACTIVE_KEY);
        storage::remove_item("token_expires_at_ms");
        invalidate_refresh();
    }
}
