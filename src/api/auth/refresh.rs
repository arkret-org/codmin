//! One refresh result for requests issued against the same browser session.
use std::cell::RefCell;
use std::rc::Rc;

use futures_channel::oneshot;
use futures_util::future::{Either, select};

use super::{
    clear_session_marker, is_authenticated, persist_token_expiry, redirect_to_login,
    refresh_oauth_token, token_expires_soon,
};
use crate::utils::net::error::HttpError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Success(Option<u64>),
    Rejected,
    Unavailable,
    Cancelled,
    SessionChanged,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Running(Vec<oneshot::Sender<Outcome>>),
    Done(Outcome),
}

#[derive(Default)]
pub(crate) struct RefreshRound {
    session: Rc<()>,
    state: RefCell<State>,
}

thread_local! {
    static CURRENT: RefCell<Rc<RefreshRound>> = RefCell::default();
}

pub(crate) fn invalidate_refresh() {
    let old = CURRENT.replace(Rc::default());
    old.finish(Outcome::SessionChanged);
}

struct Leader<'a>(&'a RefreshRound);

impl Drop for Leader<'_> {
    fn drop(&mut self) {
        self.0.finish(Outcome::Cancelled);
    }
}

impl RefreshRound {
    fn current() -> Rc<Self> {
        CURRENT.with_borrow(Rc::clone)
    }

    fn same_session(&self) -> bool {
        CURRENT.with_borrow(|round| Rc::ptr_eq(&round.session, &self.session))
    }

    fn finish(&self, result: Outcome) {
        let mut state = self.state.borrow_mut();
        if !matches!(*state, State::Running(_)) {
            return;
        }
        let State::Running(waiters) = std::mem::replace(&mut *state, State::Done(result)) else {
            unreachable!();
        };
        drop(state);
        // New requests get a fresh round. Late 401s retain their original result.
        if self.same_session() {
            CURRENT.replace(Rc::new(Self {
                session: self.session.clone(),
                ..Self::default()
            }));
        }
        for waiter in waiters {
            let _ = waiter.send(result);
        }
    }

    async fn run(&self, refresh: impl AsyncFnOnce() -> Outcome) -> Outcome {
        if !self.same_session() {
            return Outcome::SessionChanged;
        }
        let (tx, rx) = oneshot::channel();
        let leader = {
            let mut state = self.state.borrow_mut();
            match &mut *state {
                State::Done(result) => return *result,
                State::Running(waiters) => {
                    waiters.push(tx);
                    false
                }
                State::Idle => {
                    *state = State::Running(vec![tx]);
                    true
                }
            }
        };
        if !leader {
            return rx.await.unwrap_or(Outcome::Cancelled);
        }

        let _guard = Leader(self);
        // Session retirement also wakes the leader and drops the pending fetch.
        let request = std::pin::pin!(refresh());
        match select(rx, request).await {
            Either::Left((result, _)) => result.unwrap_or(Outcome::Cancelled),
            Either::Right((result, _)) => {
                if !self.same_session() {
                    return Outcome::SessionChanged;
                }
                self.finish(result);
                result
            }
        }
    }

    async fn refresh(&self) -> Outcome {
        self.run(async || {
            let result = refresh_oauth_token().await;
            if self.same_session()
                && let Outcome::Success(expiry) = result
            {
                persist_token_expiry(expiry);
            }
            result
        })
        .await
    }

    pub(crate) async fn before_request() -> Result<Rc<Self>, HttpError> {
        let round = Self::current();
        if is_authenticated() && token_expires_soon() {
            let outcome = round.refresh().await;
            if !round.same_session() {
                return Err(HttpError::message(crate::utils::i18n::t(
                    "auth.session_changed",
                )));
            }
            if !matches!(outcome, Outcome::Success(_)) {
                // A subsequent 401 must see this failure, not start another refresh.
                return Ok(round);
            }
        }
        Ok(Self::current())
    }

    pub(crate) async fn handle_unauthorized(&self) -> bool {
        let result = self.refresh().await;
        if !self.same_session() {
            return false;
        }
        if result == Outcome::Rejected {
            clear_session_marker();
            redirect_to_login();
        }
        matches!(result, Outcome::Success(_))
    }
}

#[cfg(test)]
mod tests;
