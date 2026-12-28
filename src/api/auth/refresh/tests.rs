use std::cell::Cell;

use futures_util::FutureExt;

use super::*;
use crate::api::auth::{TextResponse, classify_refresh};
use crate::api::client::with_refresh;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn four_unauthorized_writes_share_the_exact_refresh_result() {
    for expected in [
        Outcome::Success(Some(30)),
        Outcome::Success(Some(60)),
        Outcome::Success(Some(61)),
        Outcome::Success(Some(300)),
        Outcome::Rejected,
        Outcome::Unavailable,
        Outcome::Cancelled,
        Outcome::SessionChanged,
    ] {
        invalidate_refresh();
        let round = RefreshRound::current();
        let sends = Cell::new(0);
        let (release, barrier) = oneshot::channel();
        let gate = RefCell::new(Some(barrier));
        let operation = async |index: usize| {
            let key = format!("write-{index}");
            let attempts = Cell::new(0);
            let outcome = Cell::new(None);
            let result = with_refresh(
                Some(key.clone()),
                async |used: Option<&str>| {
                    assert_eq!(used, Some(key.as_str()));
                    attempts.set(attempts.get() + 1);
                    let mut error = HttpError::message("denied");
                    error.status = 401;
                    Err::<(), _>(error)
                },
                async || {
                    let completed = round
                        .run(async || {
                            sends.set(sends.get() + 1);
                            let barrier = gate.borrow_mut().take().expect("only one refresh");
                            barrier.await.unwrap();
                            match expected {
                                Outcome::Success(Some(seconds)) => classify_refresh(TextResponse {
                                    status: 200,
                                    text: format!(r#"{{"expires_in":{seconds}}}"#),
                                }),
                                Outcome::Rejected => classify_refresh(TextResponse {
                                    status: 400,
                                    text: r#"{"error":"invalid_grant"}"#.into(),
                                }),
                                Outcome::Unavailable => classify_refresh(TextResponse {
                                    status: 503,
                                    text: String::new(),
                                }),
                                _ => panic!("retired or cancelled request ran to completion"),
                            }
                        })
                        .await;
                    outcome.set(Some(completed));
                    matches!(completed, Outcome::Success(_)) && round.same_session()
                },
            )
            .await;
            assert_eq!(result.unwrap_err().status, 401);
            assert_eq!(
                attempts.get(),
                if matches!(expected, Outcome::Success(_)) {
                    2
                } else {
                    1
                }
            );
            outcome.get().unwrap()
        };
        let mut writes: Vec<_> = (0..4).map(|i| Box::pin(operation(i))).collect();
        for request in &mut writes {
            assert!(request.as_mut().now_or_never().is_none());
        }
        assert_eq!(sends.get(), 1);
        match expected {
            Outcome::Cancelled => drop(writes.remove(0)),
            Outcome::SessionChanged => invalidate_refresh(),
            _ => release.send(()).unwrap(),
        }
        for request in writes {
            assert_eq!(request.now_or_never(), Some(expected));
        }
        assert_eq!(sends.get(), 1);
        // A delayed 401 cannot consume a new session or start a second flight.
        assert_eq!(
            round
                .run(async || panic!("unexpected late refresh"))
                .now_or_never(),
            Some(expected)
        );
        assert_eq!(
            RefreshRound::current()
                .run(async || Outcome::Success(None))
                .now_or_never(),
            Some(Outcome::Success(None))
        );
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn a_replaced_session_cannot_replay_a_completed_refresh() {
    invalidate_refresh();
    let round = RefreshRound::current();
    let mut leader = Box::pin(round.run(async || std::future::pending().await));
    assert!(leader.as_mut().now_or_never().is_none());
    let mut waiter = Box::pin(round.run(async || panic!("duplicate")));
    assert!(waiter.as_mut().now_or_never().is_none());
    invalidate_refresh();
    let replacement = RefreshRound::current();
    let mut next = Box::pin(replacement.run(async || std::future::pending().await));
    assert!(next.as_mut().now_or_never().is_none());
    assert_eq!(waiter.now_or_never(), Some(Outcome::SessionChanged));
    assert_eq!(leader.now_or_never(), Some(Outcome::SessionChanged));
    assert!(Rc::ptr_eq(&replacement, &RefreshRound::current()));
    drop(next);
    let finished = RefreshRound::current();
    assert_eq!(
        finished
            .run(async || Outcome::Success(Some(30)))
            .now_or_never(),
        Some(Outcome::Success(Some(30)))
    );
    invalidate_refresh();
    assert_eq!(finished.handle_unauthorized().now_or_never(), Some(false));
}
