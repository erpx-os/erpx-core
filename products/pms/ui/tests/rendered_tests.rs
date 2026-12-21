use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_pms_product_ui::port::{
    CashierPage, Fut, GuestAccountDetail, HttpPmsPort, PmsPort, Refund, Room, RoomPage, Stay,
    StayPage,
};
use erpx_pms_product_ui::screens::PmsRefundRecord;
use erpx_pms_product_ui::{
    FRONT_NO_LOCATION_TEXT, FrontAccess as FrontScreen, FrontCompanyChoice,
    authorized_front_companies,
};

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Calls>>,
    status: u16,
    body: String,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }

    fn hits(&self, needle: &str) -> usize {
        self.calls()
            .iter()
            .filter(|(_, url, _)| url.contains(needle))
            .count()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

struct Latch {
    open: Mutex<bool>,
    wakers: Mutex<Vec<Waker>>,
}

struct Wait {
    latch: Arc<Latch>,
}

impl Latch {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            wakers: Mutex::new(Vec::new()),
        })
    }

    fn wait(self: &Arc<Self>) -> Wait {
        Wait {
            latch: self.clone(),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("latch") = true;
        let wakers = std::mem::take(&mut *self.wakers.lock().expect("latch"));
        for waker in wakers {
            waker.wake();
        }
    }
}

impl Future for Wait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> Poll<()> {
        if *self.latch.open.lock().expect("latch") {
            return Poll::Ready(());
        }
        self.latch
            .wakers
            .lock()
            .expect("latch")
            .push(cx.waker().clone());
        if *self.latch.open.lock().expect("latch") {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

struct Slow {
    port: Arc<dyn PmsPort>,
    latch: Arc<Latch>,
}

fn slow(port: Arc<dyn PmsPort>, latch: Arc<Latch>) -> Arc<dyn PmsPort> {
    Arc::new(Slow { port, latch })
}

impl PmsPort for Slow {
    fn scope_stamp(&self) -> String {
        self.port.scope_stamp()
    }

    fn list_rooms<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        self.port.list_rooms(cursor)
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        self.port.get_room(id)
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        self.port.list_stays(cursor)
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        self.port.get_stay(id)
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, Vec<Refund>> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_refunds().await
        })
    }

    fn list_cashier<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        self.port.list_cashier(cursor)
    }

    fn get_guest_account<'a>(&'a self, id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        self.port.get_guest_account(id)
    }
}

fn http(slug: &str, host: &str, transport: Rec) -> Arc<dyn PmsPort> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    Arc::new(
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            slug,
            vec![
                ("host".to_owned(), host.to_owned()),
                ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ],
            transport,
        )
        .with_context(ctx),
    )
}

struct Cell {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
}

#[derive(Clone)]
struct SwitchProps {
    current: Arc<Mutex<Cell>>,
}

fn switch_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    PmsRefundRecord(cell.port.clone(), cell.slug.clone(), cell.id.clone())
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: std::collections::HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: std::collections::HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(El {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        if self.els[idx].tag == "style" {
            return String::new();
        }
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn text(&self) -> String {
        self.text_of(0)
    }
}

fn settle(dom: &mut VirtualDom, tree: &mut Tree) -> String {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
    tree.text()
}

fn switched_dom(cell: Arc<Mutex<Cell>>) -> (VirtualDom, Tree, String) {
    let mut dom = VirtualDom::new_with_props(
        switch_root,
        SwitchProps {
            current: cell.clone(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    let initial = tree.text();
    (dom, tree, initial)
}

fn switch_to(
    cell: &Arc<Mutex<Cell>>,
    dom: &mut VirtualDom,
    tree: &mut Tree,
    next: Cell,
) -> String {
    *cell.lock().expect("switch props") = next;
    dom.mark_all_dirty();
    settle(dom, tree)
}

fn acme_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga1","amount":300,"pocket":"advance","reason":"Guest left early","state":"requested","requestedBy":"u2","approvedBy":""}},{"id":"rf2","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga2","amount":100,"pocket":"deposit","reason":"Other bill","state":"approved","requestedBy":"u2","approvedBy":"u3"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn northstar_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"North Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga9","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"North bill","guestId":"g9","reservationId":"res9","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga9","amount":700,"pocket":"deposit","reason":"Northstar stay refund","state":"approved","requestedBy":"u5","approvedBy":"u6"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u5"},"context":{}}"#.to_owned()
}

#[test]
fn rendered_refund_record_stale_id_switch_suppresses_prior_refund() {
    let rec = Rec::new(200, &acme_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: "rf1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone());
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "scoped heading missing:\n{ready}");
    assert!(ready.contains("Guest left early"), "rf1 reason missing:\n{ready}");
    assert!(ready.contains("Requested"), "rf1 state missing:\n{ready}");
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(port, latch.clone()),
            slug: "acme".to_owned(),
            id: "rf2".to_owned(),
        },
    );
    assert!(held.contains("Loading…"), "stale frame must wait:\n{held}");
    assert!(!held.contains("Guest left early"), "stale rf1 leaked:\n{held}");
    assert!(!held.contains("Other bill"), "rf2 leaked early:\n{held}");
    assert_eq!(rec.calls().len(), 3);
    assert_eq!(rec.hits("section=guest-accounts"), 1);
    assert_eq!(rec.hits("section=cashier"), 1);
    assert_eq!(rec.hits("view=detail&id=ga1"), 1);
    assert_eq!(rec.hits("view=detail&id=ga2"), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(settled.contains("Other bill"), "rf2 reason missing:\n{settled}");
    assert!(settled.contains("ga2"), "rf2 account missing:\n{settled}");
    assert!(settled.contains("Approved"), "rf2 state missing:\n{settled}");
    assert!(
        !settled.contains("Guest left early"),
        "stale rf1 survived switch:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 6);
    assert_eq!(rec.hits("section=guest-accounts"), 2);
    assert_eq!(rec.hits("section=cashier"), 2);
    assert_eq!(rec.hits("view=detail&id=ga1"), 1);
    assert_eq!(rec.hits("view=detail&id=ga2"), 1);
}

#[test]
fn rendered_refund_record_wrong_holding_switch_suppresses_prior_holding() {
    let acme_rec = Rec::new(200, &acme_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &northstar_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: "rf1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone());
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Guest left early"),
        "acme reason missing:\n{ready}"
    );
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: "rf1".to_owned(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("Guest left early"),
        "acme refund leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Northstar stay refund"),
        "northstar refund leaked early:\n{held}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Northstar stay refund"),
        "northstar reason missing:\n{settled}"
    );
    assert!(settled.contains("ga9"), "northstar account missing:\n{settled}");
    assert!(
        !settled.contains("Guest left early"),
        "acme refund survived holding switch:\n{settled}"
    );
    assert!(!settled.contains("ga1"), "acme account leaked:\n{settled}");
    assert_eq!(acme_rec.calls().len(), 3);
    assert_eq!(north_rec.calls().len(), 3);
    assert_eq!(acme_rec.hits("view=detail&id=ga1"), 1);
    assert_eq!(north_rec.hits("section=guest-accounts"), 1);
    assert_eq!(north_rec.hits("section=cashier"), 1);
    assert_eq!(north_rec.hits("view=detail&id=ga9"), 1);
    assert_eq!(north_rec.hits("view=detail&id=ga1"), 0);
}

#[test]
fn rendered_refund_record_permission_refusal_suppresses_prior_refund() {
    let rec = Rec::new(200, &acme_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: "acme".to_owned(),
        id: "rf1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone());
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(
        ready.contains("Guest left early"),
        "ready reason missing:\n{ready}"
    );
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(denied, latch.clone()),
            slug: "acme".to_owned(),
            id: "rf1".to_owned(),
        },
    );
    assert!(held.contains("Loading…"), "denied switch must wait:\n{held}");
    assert!(
        !held.contains("Guest left early"),
        "prior refund leaked into denied frame:\n{held}"
    );
    assert!(!held.contains("Access denied"), "denial leaked early:\n{held}");
    assert_eq!(denied_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Access denied"),
        "permission refusal missing:\n{settled}"
    );
    assert!(
        !settled.contains("Guest left early"),
        "denied refund reason leaked:\n{settled}"
    );
    assert!(!settled.contains("ga1"), "denied account leaked:\n{settled}");
    assert!(!settled.contains("Requested"), "denied state leaked:\n{settled}");
    assert_eq!(rec.calls().len(), 3);
    assert_eq!(rec.hits("view=detail&id=ga1"), 1);
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("section=guest-accounts"), 1);
    assert_eq!(denied_rec.hits("section=cashier"), 0);
    assert_eq!(denied_rec.hits("view=detail"), 0);
}

#[derive(Clone)]
struct FrontCell {
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    locations: Vec<String>,
}

fn front_root(cell: FrontCell) -> Element {
    FrontScreen(cell.choices, cell.remembered, cell.locations, false, None)
}

fn front_choice(id: &str, label: &str, slug: &str) -> FrontCompanyChoice {
    FrontCompanyChoice {
        id: id.to_owned(),
        label: label.to_owned(),
        holding: "acme".to_owned(),
        slug: slug.to_owned(),
    }
}

fn front_rendered(choices: Vec<FrontCompanyChoice>, remembered: Option<String>) -> String {
    let mut dom = VirtualDom::new_with_props(
        front_root,
        FrontCell {
            choices,
            remembered,
            locations: vec!["branches/main".to_owned()],
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle(&mut dom, &mut tree)
}

#[test]
fn rendered_front_access_remembered_authorized_workspace_redirects() {
    let all = vec![
        front_choice("company:acme:north", "North", "north"),
        front_choice("company:acme:south", "South", "south"),
    ];
    let scoped = authorized_front_companies(
        &all,
        &[
            "company:acme:north".to_owned(),
            "company:acme:south".to_owned(),
        ],
    );
    let text = front_rendered(scoped, Some("/acme/north/branches/main/".to_owned()));
    assert!(text.contains("Continue to"), "redirect lead missing:\n{text}");
    assert!(
        text.contains("/acme/north/branches/main/"),
        "remembered workspace missing:\n{text}"
    );
    assert!(
        !text.contains(FRONT_NO_LOCATION_TEXT),
        "denied text leaked into allowed render:\n{text}"
    );
    assert!(
        !text.contains("South"),
        "picker label leaked into redirect:\n{text}"
    );
}

#[test]
fn rendered_front_access_remembered_unauthorized_workspace_never_redirects() {
    let all = vec![
        front_choice("company:acme:north", "North", "north"),
        front_choice("company:acme:south", "South", "south"),
        front_choice("company:acme:east", "East", "east"),
    ];
    let scoped = authorized_front_companies(
        &all,
        &[
            "company:acme:north".to_owned(),
            "company:acme:east".to_owned(),
        ],
    );
    let picked = front_rendered(scoped, Some("/acme/south/branches/main/".to_owned()));
    assert!(
        picked.contains("North"),
        "scoped picker north missing:\n{picked}"
    );
    assert!(
        picked.contains("East"),
        "scoped picker east missing:\n{picked}"
    );
    assert!(
        !picked.contains("/acme/south/branches/main/"),
        "unauthorized remembered workspace leaked:\n{picked}"
    );
    assert!(
        !picked.contains("South"),
        "unauthorized label leaked:\n{picked}"
    );
    assert!(
        !picked.contains("Continue to"),
        "unauthorized workspace redirected:\n{picked}"
    );
    let denied = front_rendered(
        authorized_front_companies(&all, &[]),
        Some("/acme/north/branches/main/".to_owned()),
    );
    assert!(
        denied.contains(FRONT_NO_LOCATION_TEXT),
        "empty scope must deny:\n{denied}"
    );
    assert!(
        !denied.contains("/acme/north/branches/main/"),
        "denied remembered workspace leaked:\n{denied}"
    );
    assert!(
        !denied.contains("Continue to"),
        "denied workspace redirected:\n{denied}"
    );
    assert!(
        !denied.contains("North"),
        "denied picker label leaked:\n{denied}"
    );
}
