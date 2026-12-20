use std::task::{Poll, Waker};

use glory::core::executor::Executor;
use glory::render::memory::Memory;
use glory::render::{Event, NodeId, Props};

use super::*;

#[test]
fn refreshed_region_keeps_its_document_position_between_static_siblings() {
    let app = App::memory();
    let value = app.scope().cage("initial".to_string());
    app.mount(col().fill((
        text().content("Before"),
        reactive(value, |_, value| Box::new(text().content(value))),
        text().content("After"),
    )))
    .unwrap();
    let region = find(&app, |node| {
        node.classes
            .iter()
            .any(|class| class == "admin-reactive-region")
    });
    let after = find(
        &app,
        |node| matches!(node.props, Props::Text(text) if text.content == "After"),
    );
    for content in ["initial", "refreshed", "reloaded"] {
        value.revise(|value| *value = content.into());
        app.flush().unwrap();
        let tree = app.tree();
        let root = tree.node(tree.roots()[0]).unwrap();
        assert_eq!(root.children[1], region);
        assert_eq!(root.children[2], after);
        let mut stack = tree.roots().iter().copied().rev().collect::<Vec<_>>();
        let mut reading_order = Vec::new();
        while let Some(id) = stack.pop() {
            let node = tree.node(id).unwrap();
            if let Props::Text(text) = node.descriptor.view().props {
                reading_order.push(text.content.clone());
            }
            stack.extend(node.children.iter().copied().rev());
        }
        assert_eq!(reading_order, ["Before", content, "After"]);
        assert_eq!(tree.node(region).unwrap().children.len(), 1);
    }
}

#[derive(Default)]
struct Gate {
    value: Option<u64>,
    waker: Option<Waker>,
}
fn release(gate: &Rc<RefCell<Gate>>, value: u64) {
    let wake = {
        let mut gate = gate.borrow_mut();
        gate.value = Some(value);
        gate.waker.take()
    };
    if let Some(wake) = wake {
        wake.wake();
    }
}

#[test]
fn resource_reload_cancels_old_request_and_has_no_self_subscription() {
    let host = Rc::new(Executor::new(32));
    let app = App::with_host(host.clone(), Memory::new);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let seen = requests.clone();
    let source = resource(app.scope(), move || {
        let gate = Rc::new(RefCell::new(Gate::default()));
        seen.borrow_mut().push(gate.clone());
        std::future::poll_fn(move |context| {
            let mut gate = gate.borrow_mut();
            if let Some(value) = gate.value.take() {
                Poll::Ready(Ok(value))
            } else {
                gate.waker = Some(context.waker().clone());
                Poll::Pending
            }
        })
    });
    app.flush().unwrap();
    assert!(host.poll_one());
    assert_eq!(requests.borrow().len(), 1);
    source.reload();
    app.flush().unwrap();
    assert_eq!(requests.borrow().len(), 2);
    assert_eq!(host.len(), 1);
    assert!(host.poll_one());
    release(&requests.borrow()[0], 10);
    release(&requests.borrow()[1], 20);
    while host.poll_one() {}
    app.flush().unwrap();
    assert_eq!(source.data.get_untracked().unwrap().unwrap(), 20);
    app.flush().unwrap();
    assert_eq!(requests.borrow().len(), 2);
    assert!(host.is_empty());
}

#[test]
fn resource_tasks_retire_with_their_page_owner() {
    let host = Rc::new(Executor::new(32));
    let app = App::with_host(host.clone(), Memory::new);
    let page = app.scope().child().unwrap();
    let source = resource(&page, || {
        std::future::pending::<std::result::Result<u64, HttpError>>()
    });
    app.flush().unwrap();
    assert!(host.poll_one());
    assert_eq!(host.len(), 1);
    page.dispose();
    app.flush().unwrap();
    assert!(host.is_empty());
    assert!(!source.data.is_alive());
}

fn find(app: &App, predicate: impl Fn(&glory::render::DescriptorView<'_>) -> bool) -> NodeId {
    let tree = app.tree();
    let mut queue = tree.roots().to_vec();
    while let Some(id) = queue.pop() {
        let node = tree.node(id).unwrap();
        if predicate(&node.descriptor.view()) {
            return id;
        }
        queue.extend(node.children.iter().copied());
    }
    panic!("test control missing")
}
fn edit(app: &App, name: &str, value: &str) {
    let id = find(app, |node| node.name.as_deref() == Some(name));
    let revision = match app.tree().node(id).unwrap().descriptor.view().props {
        Props::Input(input) => input.revision,
        _ => panic!("input expected"),
    };
    app.dispatch(
        id,
        Event::ValueChanged {
            value: value.into(),
            composing: false,
            revision,
        },
    )
    .unwrap();
}

#[test]
fn destructive_action_requires_phrase_and_reason_and_retains_them_after_failure() {
    let host = Rc::new(Executor::new(32));
    let app = App::with_host(host.clone(), Memory::new);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let submitted = calls.clone();
    let (gate, wake) = (
        Rc::new(Cell::new(false)),
        Rc::new(RefCell::new(None::<Waker>)),
    );
    let future_gate = gate.clone();
    let future_wake = wake.clone();
    app.mount(action_form(
        app.scope(),
        sapid::Theme::default(),
        "Delete",
        vec![Field::new("subject", "Subject", "alice")],
        Some(Danger::new("alice")),
        move |values| {
            submitted.borrow_mut().push(values);
            let gate = future_gate.clone();
            let wake = future_wake.clone();
            std::future::poll_fn(move |context| {
                if gate.get() {
                    Poll::Ready(Err(HttpError::message("Please retry")))
                } else {
                    *wake.borrow_mut() = Some(context.waker().clone());
                    Poll::Pending
                }
            })
        },
        || panic!("failed mutation cannot announce success"),
    ))
    .unwrap();
    let button = find(
        &app,
        |node| matches!(node.props, Props::Button(button) if button.label == "Delete"),
    );
    app.dispatch(button, Event::Activate).unwrap();
    assert!(calls.borrow().is_empty());
    edit(&app, "Confirmation phrase", "alice");
    edit(&app, "Reason / ticket", "password=secret");
    app.dispatch(button, Event::Activate).unwrap();
    assert!(calls.borrow().is_empty());
    edit(&app, "Reason / ticket", "SEC-1234 recovery");
    app.dispatch(button, Event::Activate).unwrap();
    app.dispatch(button, Event::Activate).unwrap();
    assert_eq!(
        *calls.borrow(),
        vec![std::collections::BTreeMap::from([
            ("subject", "alice".to_string()),
            ("reason", "SEC-1234 recovery".to_string())
        ])]
    );
    assert!(host.poll_one());
    gate.set(true);
    wake.borrow_mut().take().unwrap().wake();
    while host.poll_one() {}
    app.flush().unwrap();
    let phrase = find(&app, |node| {
        node.name.as_deref() == Some("Confirmation phrase")
    });
    assert!(
        matches!(app.tree().node(phrase).unwrap().descriptor.view().props, Props::Input(input) if input.value == "alice")
    );
    let reason = find(&app, |node| node.name.as_deref() == Some("Reason / ticket"));
    assert!(
        matches!(app.tree().node(reason).unwrap().descriptor.view().props, Props::Input(input) if input.value == "SEC-1234 recovery")
    );
}

#[test]
fn page_owned_mutation_survives_row_refresh_and_keeps_duplicate_guard() {
    let host = Rc::new(Executor::new(32));
    let app = App::with_host(host.clone(), Memory::new);
    let controller = MutationController::new(app.scope());
    let reveal = app.scope().cage(String::new());
    let successes = app.scope().cage(0usize);
    let requests = Rc::new(Cell::new(0usize));
    let gate = Rc::new(RefCell::new(Gate::default()));
    let mount = || {
        let controller = controller.clone();
        let requests = requests.clone();
        let gate = gate.clone();
        app.scope()
            .mount_with(|| {
                widget(move |scope| {
                    let requests = requests.clone();
                    let gate = gate.clone();
                    action_form_controlled(
                        scope,
                        &controller,
                        "session-1",
                        sapid::Theme::default(),
                        "Regenerate",
                        vec![],
                        None,
                        move |_| {
                            requests.set(requests.get() + 1);
                            let gate = gate.clone();
                            async move {
                                let value = std::future::poll_fn(move |context| {
                                    let mut gate = gate.borrow_mut();
                                    if let Some(value) = gate.value.take() {
                                        Poll::Ready(value)
                                    } else {
                                        gate.waker = Some(context.waker().clone());
                                        Poll::Pending
                                    }
                                })
                                .await;
                                reveal.revise(|token| *token = format!("one-shot-{value}"));
                                Ok(())
                            }
                        },
                        move || successes.revise(|count| *count += 1),
                    )
                    .build(scope)
                })
            })
            .unwrap()
    };
    let first = mount();
    app.flush().unwrap();
    let button = find(
        &app,
        |node| matches!(node.props, Props::Button(button) if button.label == "Regenerate"),
    );
    app.dispatch(button, Event::Activate).unwrap();
    assert!(host.poll_one());
    drop(first);
    app.flush().unwrap();
    assert_eq!(host.len(), 1);
    let _second = mount();
    app.flush().unwrap();
    let button = find(
        &app,
        |node| matches!(node.props, Props::Button(button) if button.label == "Regenerate"),
    );
    assert!(
        matches!(app.tree().node(button).unwrap().descriptor.view().props, Props::Button(button) if !button.enabled)
    );
    app.dispatch(button, Event::Activate).unwrap();
    assert_eq!(requests.get(), 1);
    release(&gate, 42);
    while host.poll_one() {}
    app.flush().unwrap();
    assert_eq!(reveal.get_untracked(), "one-shot-42");
    assert_eq!(successes.get_untracked(), 1);
    assert!(
        matches!(app.tree().node(button).unwrap().descriptor.view().props, Props::Button(button) if button.enabled)
    );
    app.dispatch(button, Event::Activate).unwrap();
    assert!(host.poll_one());
    assert_eq!(requests.get(), 2);
    assert_eq!(host.len(), 1);
    app.scope().dispose();
    assert!(host.is_empty());
    assert!(!reveal.is_alive());
}

#[test]
fn table_keeps_large_audit_details_without_flat_cell_budget_rejection() {
    let app = App::memory();
    let full = "audit-detail-".repeat(1024);
    app.mount(table(
        sapid::Theme::default(),
        vec!["Details".into()],
        vec![vec![full.clone()]],
    ))
    .unwrap();
    let text = find(
        &app,
        |node| matches!(node.props, Props::Text(text) if text.content == full),
    );
    assert!(app.tree().node(text).is_ok());
}
