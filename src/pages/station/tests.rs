use std::cell::RefCell;
use std::rc::Rc;

use glory::core::executor::Executor;
use glory::render::memory::Memory;
use glory::render::{
    Capabilities, Event, Input, Mutation, NodeId, Props, Query as RenderQuery, QueryToken, Receipt,
    Render,
};

use super::*;

struct QueuedRender {
    memory: Memory,
    events: Rc<RefCell<Vec<Input>>>,
}
impl Render for QueuedRender {
    fn style_profile(&self) -> glory::style::Profile {
        self.memory.style_profile()
    }
    fn capabilities(&self) -> Capabilities {
        self.memory.capabilities()
    }
    fn apply(&mut self, values: &[Mutation]) -> Result<Receipt, glory::render::ApplyError> {
        self.memory.apply(values)
    }
    fn request(
        &mut self,
        query: RenderQuery,
        token: QueryToken,
    ) -> Result<(), glory::render::Error> {
        self.memory.request(query, token)
    }
    fn drain(&mut self, inputs: &mut Vec<Input>) {
        self.memory.drain(inputs);
        inputs.extend(self.events.borrow_mut().drain(..));
    }
}
fn button(app: &App, label: &str) -> NodeId {
    let tree = app.tree();
    let mut pending = tree.roots().to_vec();
    while let Some(id) = pending.pop() {
        let node = tree.node(id).unwrap();
        if matches!(node.descriptor.view().props, Props::Button(value) if value.label == label) {
            return id;
        }
        pending.extend(node.children.iter().copied());
    }
    panic!("pagination control missing: {label}")
}
#[test]
fn queued_double_next_and_previous_advance_only_once_per_loaded_page() {
    let host = Rc::new(Executor::new(32));
    let events = Rc::new(RefCell::new(Vec::new()));
    let input = events.clone();
    let app = App::with_host(host.clone(), move |runtime| QueuedRender {
        memory: Memory::new(runtime),
        events: input,
    });
    let requests = Rc::new(RefCell::new(Vec::new()));
    let seen = requests.clone();
    app.mount(browse(
        app.scope(),
        sapid::Theme::default(),
        "Pagination fixture".into(),
        vec![],
        move |query| {
            seen.borrow_mut().push(query.clone());
            async move { Ok(Document::default().next(Some(format!("cursor-{}", query.page + 1)))) }
        },
    ))
    .unwrap();
    while host.poll_one() {}
    app.flush().unwrap();
    let next = button(&app, &t("common.next"));
    events.borrow_mut().extend([
        Input::Event {
            node: next,
            event: Event::Activate,
        },
        Input::Event {
            node: next,
            event: Event::Activate,
        },
    ]);
    app.pump().unwrap();
    assert_eq!(requests.borrow().len(), 2);
    assert_eq!(requests.borrow().last().unwrap().page, 2);
    assert_eq!(requests.borrow().last().unwrap().cursor(), Some("cursor-2"));
    while host.poll_one() {}
    app.flush().unwrap();
    let previous = button(&app, &t("common.previous"));
    events.borrow_mut().extend([
        Input::Event {
            node: previous,
            event: Event::Activate,
        },
        Input::Event {
            node: previous,
            event: Event::Activate,
        },
    ]);
    app.pump().unwrap();
    assert_eq!(requests.borrow().len(), 3);
    assert_eq!(requests.borrow().last().unwrap().page, 1);
    assert_eq!(requests.borrow().last().unwrap().cursor(), None);
}

#[test]
fn numeric_jump_validates_bounds_and_rejects_duplicates_and_opaque_cursors() {
    let app = App::memory();
    let query = app.scope().cage(Query {
        fields: vec![],
        page: 1,
        cursors: Default::default(),
    });
    let data = app
        .scope()
        .cage(Some(Ok(Document::default().numeric(1, 25, Some(101)))));
    assert!(jump_to(query, data, "0").is_err());
    assert!(jump_to(query, data, "6").is_err());
    assert!(jump_to(query, data, "").is_err());
    assert!(jump_to(query, data, "two").is_err());
    assert!(!jump_to(query, data, "1").unwrap());
    assert!(jump_to(query, data, "5").unwrap());
    assert!(!jump_to(query, data, "5").unwrap());
    assert_eq!(query.get_untracked().page, 5);
    assert_eq!(query.get_untracked().cursor(), None);
    assert!(data.get_untracked().is_none());
    data.revise(|value| *value = Some(Ok(Document::default().next(Some("opaque-next".into())))));
    assert!(!jump_to(query, data, "2").unwrap());
    assert_eq!(query.get_untracked().page, 5);
    data.revise(|value| *value = Some(Ok(Document::default().numeric(5, 25, None))));
    assert!(jump_to(query, data, "2").is_err());
    assert_eq!(query.get_untracked().page, 5);
}

#[test]
fn cursor_requests_share_immutable_history_and_backtracking_releases_only_the_tail() {
    for pages in [10, 100, 500] {
        let mut query = Query::default();
        for page in 1..=pages {
            let token = format!("opaque-{page}");
            assert!(query.cursors.accepts(&token));
            Rc::make_mut(&mut query.cursors).push(token);
            let request = query.clone();
            assert!(Rc::ptr_eq(&request.cursors, &query.cursors));
            assert!(!request.cursors.accepts("opaque-1"));
            assert!(!request.cursors.accepts("  "));
        }
        let original = query.clone();
        let tail = original.cursor().unwrap();
        Rc::make_mut(&mut query.cursors).pop();
        assert!(query.cursors.accepts(tail));
        assert!(!original.cursors.accepts(tail));
        assert!(!query.cursors.accepts("opaque-1"));
        query.cursors = Default::default();
        assert!(query.cursors.accepts("opaque-1"));
        assert_eq!(query.cursor(), None);
    }
}
