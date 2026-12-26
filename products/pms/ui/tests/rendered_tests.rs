use std::any::Any;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::{Element, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_pms_product_ui::port::{
    CashierPage, CounterRefund, Fut, GuestAccountDetail, HousekeepingPage, HttpPmsPort,
    InventoryFilter, InventoryPage, Item, NightAuditPage, PmsError, PmsPort, RangeReport, Refund,
    ReportEntries,
    ReportEntriesFilter, ReportFilter, ReservationFilter, ReservationPage, Room, RoomFilter,
    RoomPage, SettingsPage, Stay, StayPage,
};
use erpx_pms_product_ui::screens::{
    FRONT_ERP_DENIED_TEXT, FRONT_PUSH_DENIED_TEXT, FrontDeskRecordSection,
    GuestAccountRecordSection, HousekeepingRecordSection, HotelSetupRecordSection,
    PmsRecordSection, PmsRefundRecord, ReservationsRecordSection, RoomsRecordSection,
};
use erpx_pms_product_ui::{
    FRONT_NO_LOCATION_TEXT, FRONT_NOTIFICATIONS_PICKER_TEXT, Cashier, FrontAccess as FrontScreen,
    FrontCompanyChoice, FrontNotifications, Housekeeping, Inventory, NightAudit, PmsHome,
    Reports, Reservations, Today, authorized_front_companies,
};

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Calls>>,
    status: u16,
    body: String,
    detail: Option<(u16, String)>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
            detail: None,
        }
    }

    fn routed(status: u16, body: &str, detail_status: u16, detail_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
            detail: Some((detail_status, detail_body.to_owned())),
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
        if url.contains("record-details") {
            if let Some((status, body)) = &self.detail {
                return Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                });
            }
        }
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
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_rooms(cursor).await
        })
    }

    fn get_room<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Room>> {
        self.port.get_room(id)
    }

    fn list_stays<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_stays(cursor).await
        })
    }

    fn get_stay<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Stay>> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.get_stay(id).await
        })
    }

    fn list_tasks_in<'a>(
        &'a self,
        filter: &'a RoomFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, HousekeepingPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_tasks_in(filter, cursor).await
        })
    }

    fn list_night_audits<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, NightAuditPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_night_audits(cursor).await
        })
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, Vec<Refund>> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_refunds().await
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        filter: &'a ReservationFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_reservations_in(filter, cursor).await
        })
    }

    fn get_counter_refund<'a>(&'a self, id: &'a str) -> Fut<'a, Option<CounterRefund>> {
        self.port.get_counter_refund(id)
    }

    fn list_inventory_in<'a>(
        &'a self,
        filter: &'a InventoryFilter,
        cursor: Option<&'a str>,
    ) -> Fut<'a, InventoryPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.list_inventory_in(filter, cursor).await
        })
    }

    fn get_item<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Item>> {
        self.port.get_item(id)
    }

    fn list_cashier<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        self.port.list_cashier(cursor)
    }

    fn get_guest_account<'a>(&'a self, id: &'a str) -> Fut<'a, Option<GuestAccountDetail>> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.get_guest_account(id).await
        })
    }

    fn get_settings<'a>(&'a self, property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.get_settings(property_id).await
        })
    }

    fn report_range_in<'a>(&'a self, filter: &'a ReportFilter) -> Fut<'a, RangeReport> {
        let port = self.port.clone();
        let latch = self.latch.clone();
        Box::pin(async move {
            latch.wait().await;
            port.report_range_in(filter).await
        })
    }

    fn report_entries_in<'a>(
        &'a self,
        filter: &'a ReportEntriesFilter,
    ) -> Fut<'a, ReportEntries> {
        self.port.report_entries_in(filter)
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

fn co_http(slug: &str, host: &str, transport: Rec) -> Arc<dyn PmsPort> {
    let ctx = Context::new("co1", "asg1", 7, 3, None, None).expect("context");
    Arc::new(
        HttpPmsPort::new(
            "http://127.0.0.1:4100",
            slug,
            vec![("host".to_owned(), host.to_owned())],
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

fn home_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    PmsHome(cell.port.clone(), cell.slug.clone())
}

fn cashier_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Cashier(cell.port.clone(), cell.slug.clone())
}

fn today_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Today(cell.port.clone(), cell.slug.clone())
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

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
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

fn switched_dom(
    cell: Arc<Mutex<Cell>>,
    root: fn(SwitchProps) -> Element,
) -> (VirtualDom, Tree, String) {
    let mut dom = VirtualDom::new_with_props(
        root,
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

fn home_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[],"listMeta":{"ids":[],"page":1,"hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn northstar_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"North Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga9","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"North bill","guestId":"g9","reservationId":"res9","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga9","amount":700,"pocket":"deposit","reason":"Northstar stay refund","state":"approved","requestedBy":"u5","approvedBy":"u6"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u5"},"context":{}}"#.to_owned()
}

fn counter_body() -> String {
    r#"{"data":{"kind":"pms_counter_refund","refundKind":"counter","row":{"id":"crf1","property_id":"prop1","guest_account_id":"ga1","amount_minor":1500,"refund_amount_minor":1200,"refund_state":"requested","last_error":null,"refund_reason":"Counter guest left early","payer_email":"ada@example.com","name":"Counter payment refund","currency":"THB"}},"context":{}}"#.to_owned()
}

fn counter_rendered(port: Arc<dyn PmsPort>, slug: &str, id: &str) -> String {
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: slug.to_owned(),
        id: id.to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell, switch_root);
    let mut text = initial;
    text.push_str(&settle(&mut dom, &mut tree));
    text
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
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), switch_root);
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
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), switch_root);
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
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), switch_root);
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

#[test]
fn rendered_refund_record_wrong_id_switch_suppresses_prior_refund() {
    let rec = Rec::new(200, &acme_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: "rf1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), switch_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Guest left early"),
        "rf1 reason missing:\n{ready}"
    );
    assert!(ready.contains("Requested"), "rf1 state missing:\n{ready}");
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(port, latch.clone()),
            slug: "acme".to_owned(),
            id: "rf9".to_owned(),
        },
    );
    assert!(held.contains("PMS · acme"), "acme heading missing:\n{held}");
    assert!(held.contains("Loading…"), "id switch must wait:\n{held}");
    assert!(
        !held.contains("Guest left early"),
        "prior refund leaked into wrong-id frame:\n{held}"
    );
    assert!(
        !held.contains("Refund not found"),
        "rejection leaked early:\n{held}"
    );
    assert!(
        !held.contains("Access denied"),
        "denial leaked early:\n{held}"
    );
    assert_eq!(rec.calls().len(), 3);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Access denied"),
        "wrong-id denial missing:\n{settled}"
    );
    assert!(
        settled.contains("Your role cannot do this"),
        "wrong-id denial reason missing:\n{settled}"
    );
    assert!(
        !settled.contains("Refund not found"),
        "branch-scoped denial masked as miss:\n{settled}"
    );
    assert!(
        !settled.contains("Guest left early"),
        "prior refund survived id switch:\n{settled}"
    );
    assert!(
        !settled.contains("Other bill"),
        "other refund leaked:\n{settled}"
    );
    assert!(
        !settled.contains("ga1"),
        "prior account survived id switch:\n{settled}"
    );
    assert!(
        !settled.contains("Requested"),
        "prior state survived id switch:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 4);
    assert_eq!(rec.hits("section=guest-accounts"), 2);
    assert_eq!(rec.hits("section=cashier"), 1);
    assert_eq!(rec.hits("view=detail&id=ga1"), 1);
    assert_eq!(rec.hits("view=detail&id=ga2"), 0);
    assert_eq!(rec.hits("kind=pms_counter_refund"), 0);
}

#[test]
fn rendered_refund_record_counter_detail_renders_and_rejects_wrong_id_and_tenant() {
    let rec = Rec::routed(200, &acme_body(), 200, &counter_body());
    let text = counter_rendered(
        co_http("acme", "acme.jesadakorn.com", rec.clone()),
        "acme",
        "crf1",
    );
    assert!(text.contains("PMS · acme"), "acme heading missing:\n{text}");
    assert!(
        text.contains("Counter guest left early"),
        "counter reason missing:\n{text}"
    );
    assert!(text.contains("crf1"), "counter payment missing:\n{text}");
    assert!(
        text.contains("12.00 THB"),
        "counter refund amount missing:\n{text}"
    );
    assert!(text.contains("Requested"), "counter state missing:\n{text}");
    assert!(
        !text.contains("Refund not found"),
        "allowed counter masked as miss:\n{text}"
    );
    assert!(
        !text.contains("Other bill"),
        "guest refund leaked into counter detail:\n{text}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("section=guest-accounts"), 1);
    assert_eq!(rec.hits("kind=pms_counter_refund&id=crf1"), 1);
    assert_eq!(rec.hits("view=detail"), 0);
    let rec = Rec::routed(200, &acme_body(), 200, &counter_body());
    let text = counter_rendered(
        co_http("acme", "acme.jesadakorn.com", rec.clone()),
        "acme",
        "crf9",
    );
    assert!(
        text.contains("Refund not found"),
        "wrong id not rejected:\n{text}"
    );
    assert!(
        !text.contains("Counter guest left early"),
        "foreign counter leaked:\n{text}"
    );
    assert!(
        !text.contains("12.00 THB"),
        "foreign counter amount leaked:\n{text}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("section=guest-accounts"), 1);
    assert_eq!(rec.hits("kind=pms_counter_refund&id=crf9"), 1);
    let rec = Rec::routed(
        200,
        &northstar_body(),
        404,
        r#"{"error":{"code":"REFUND_NOT_FOUND","message":"Refund not found in this company."}}"#,
    );
    let text = counter_rendered(
        co_http("northstar", "northstar.jesadakorn.com", rec.clone()),
        "northstar",
        "crf1",
    );
    assert!(
        text.contains("PMS · northstar"),
        "northstar heading missing:\n{text}"
    );
    assert!(
        text.contains("Refund not found"),
        "wrong tenant not rejected:\n{text}"
    );
    assert!(
        !text.contains("Counter guest left early"),
        "acme counter leaked into northstar:\n{text}"
    );
    assert!(
        !text.contains("Northstar stay refund"),
        "northstar guest refund leaked:\n{text}"
    );
    assert!(!text.contains("crf1"), "foreign payment leaked:\n{text}");
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("section=guest-accounts"), 1);
    assert_eq!(
        rec.hits("holdings/northstar/record-details?kind=pms_counter_refund&id=crf1"),
        1
    );
    assert_eq!(rec.hits("view=detail"), 0);
}

#[test]
fn rendered_pms_home_denied_switch_suppresses_prior_ready() {
    let rec = Rec::new(200, &home_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, _initial) = switched_dom(cell.clone(), home_root);
    let ready = settle(&mut dom, &mut tree);
    assert!(ready.contains("PMS home"), "home title missing:\n{ready}");
    assert_eq!(
        ready.matches("First page").count(),
        2,
        "ready tiles missing:\n{ready}"
    );
    assert!(
        !ready.contains("Loading"),
        "ready tiles still loading:\n{ready}"
    );
    assert!(
        !ready.contains("Not available"),
        "ready tiles failed:\n{ready}"
    );
    assert!(
        !ready.contains("Access denied"),
        "ready leaked denial:\n{ready}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("/pms/rooms"), 1);
    assert_eq!(rec.hits("/pms/front-desk"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(denied, latch.clone()),
            slug: "acme".to_owned(),
            id: String::new(),
        },
    );
    assert_eq!(
        held.matches("Loading").count(),
        2,
        "held tiles must wait:\n{held}"
    );
    assert!(
        !held.contains("First page"),
        "stale ready tiles leaked:\n{held}"
    );
    assert!(
        !held.contains("Not available"),
        "denied tiles leaked early:\n{held}"
    );
    assert!(
        !held.contains("Access denied"),
        "denial leaked early:\n{held}"
    );
    assert_eq!(denied_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert_eq!(
        settled.matches("Not available").count(),
        2,
        "denied tiles missing:\n{settled}"
    );
    assert_eq!(
        settled.matches("Access denied").count(),
        2,
        "denied block must render once:\n{settled}"
    );
    assert!(
        settled.contains("Your role cannot do this"),
        "denied reason missing:\n{settled}"
    );
    assert!(
        !settled.contains("Try again"),
        "denied block offered retry:\n{settled}"
    );
    assert!(
        !settled.contains("First page"),
        "stale ready tiles survived denial:\n{settled}"
    );
    assert!(
        !settled.contains("Sign-in required"),
        "denial leaked sign-in block:\n{settled}"
    );
    assert!(
        !settled.contains("your session has expired"),
        "denial leaked expiry:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(denied_rec.calls().len(), 2);
    assert_eq!(denied_rec.hits("/pms/rooms"), 1);
    assert_eq!(denied_rec.hits("/pms/front-desk"), 1);
}

#[test]
fn rendered_pms_home_unavailable_switch_shows_single_retry_block() {
    let rec = Rec::new(200, &home_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let down_rec = Rec::new(
        503,
        r#"{"error":{"code":"PMS_UNAVAILABLE","message":"front desk unavailable"}}"#,
    );
    let down = http("acme", "acme.jesadakorn.com", down_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, _initial) = switched_dom(cell.clone(), home_root);
    let ready = settle(&mut dom, &mut tree);
    assert_eq!(
        ready.matches("First page").count(),
        2,
        "ready tiles missing:\n{ready}"
    );
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(down, latch.clone()),
            slug: "acme".to_owned(),
            id: String::new(),
        },
    );
    assert_eq!(
        held.matches("Loading").count(),
        2,
        "held tiles must wait:\n{held}"
    );
    assert!(
        !held.contains("First page"),
        "stale ready tiles leaked:\n{held}"
    );
    assert!(
        !held.contains("front desk unavailable"),
        "failure leaked early:\n{held}"
    );
    assert_eq!(down_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert_eq!(
        settled.matches("Not available").count(),
        2,
        "failed tiles missing:\n{settled}"
    );
    assert_eq!(
        settled.matches("front desk unavailable").count(),
        1,
        "shared failure must render one block:\n{settled}"
    );
    assert_eq!(
        settled.matches("Try again").count(),
        1,
        "shared failure must offer one retry:\n{settled}"
    );
    assert!(
        !settled.contains("Access denied"),
        "uncertainty leaked denial:\n{settled}"
    );
    assert!(
        !settled.contains("Sign-in required"),
        "uncertainty leaked sign-in block:\n{settled}"
    );
    assert!(
        !settled.contains("First page"),
        "stale ready tiles survived failure:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(down_rec.calls().len(), 2);
    assert_eq!(down_rec.hits("/pms/rooms"), 1);
    assert_eq!(down_rec.hits("/pms/front-desk"), 1);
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

#[derive(Clone)]
struct NotifyCell {
    port: Arc<dyn PmsPort>,
    slug: String,
    choices: Vec<FrontCompanyChoice>,
    locations: Vec<String>,
    error: Option<PmsError>,
}

fn notify_root(cell: NotifyCell) -> Element {
    FrontNotifications(
        cell.port.clone(),
        "pms".to_owned(),
        "acme".to_owned(),
        cell.slug,
        cell.choices,
        cell.locations,
        cell.error,
    )
}

fn notify_rendered(
    slug: &str,
    choices: Vec<FrontCompanyChoice>,
    locations: Vec<String>,
) -> (Tree, String) {
    notify_rendered_err(slug, choices, locations, None)
}

fn notify_rendered_err(
    slug: &str,
    choices: Vec<FrontCompanyChoice>,
    locations: Vec<String>,
    error: Option<PmsError>,
) -> (Tree, String) {
    let mut dom = VirtualDom::new_with_props(
        notify_root,
        NotifyCell {
            port: Arc::new(HttpPmsPort::new(
                "http://127.0.0.1:4100",
                "acme",
                Vec::new(),
                Rec::new(404, ""),
            )),
            slug: slug.to_owned(),
            choices,
            locations,
            error,
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    let text = settle(&mut dom, &mut tree);
    (tree, text)
}

fn notify_hrefs(tree: &Tree) -> Vec<String> {
    tree.els
        .iter()
        .flat_map(|el| el.attrs.iter())
        .filter(|(name, _)| name == "href")
        .map(|(_, value)| value.clone())
        .collect()
}

#[test]
fn rendered_front_notifications_matched_destination_shows_settings() {
    let choices = vec![
        front_choice("company:acme:north", "North", "north"),
        front_choice("company:acme:south", "South", "south"),
    ];
    let (tree, text) = notify_rendered("north", choices, vec!["branches/main".to_owned()]);
    assert!(
        text.contains(FRONT_PUSH_DENIED_TEXT),
        "settings notice missing:\n{text}"
    );
    assert!(text.contains("Back to PMS"), "back link missing:\n{text}");
    assert!(
        text.contains("Open work Inbox in ERPX"),
        "inbox link missing:\n{text}"
    );
    let hrefs = notify_hrefs(&tree);
    assert!(
        hrefs.iter().any(|href| href == "/acme/north/branches/main/"),
        "back href missing: {hrefs:?}"
    );
    assert!(
        hrefs
            .iter()
            .any(|href| href == "/holdings/acme/inbox?tab=updates"),
        "inbox href missing: {hrefs:?}"
    );
    assert!(
        !text.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker leaked into settings:\n{text}"
    );
    assert!(
        !text.contains("South"),
        "unselected company leaked into settings:\n{text}"
    );
}

#[test]
fn rendered_front_notifications_no_location_picker_and_empty_denied() {
    let choices = vec![
        front_choice("company:acme:north", "North", "north"),
        front_choice("company:acme:south", "South", "south"),
    ];
    let (tree, picked) = notify_rendered("north", choices, vec![]);
    assert!(
        picked.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker text missing:\n{picked}"
    );
    assert!(picked.contains("North"), "picker north missing:\n{picked}");
    assert!(picked.contains("South"), "picker south missing:\n{picked}");
    assert!(
        !picked.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into picker:\n{picked}"
    );
    let hrefs = notify_hrefs(&tree);
    assert!(
        hrefs.iter().any(|href| href == "/acme/north"),
        "picker north href missing: {hrefs:?}"
    );
    assert!(
        hrefs.iter().any(|href| href == "/acme/south"),
        "picker south href missing: {hrefs:?}"
    );
    let (tree, denied) = notify_rendered("north", vec![], vec![]);
    assert!(
        denied.contains(FRONT_NO_LOCATION_TEXT),
        "empty state missing:\n{denied}"
    );
    assert!(
        denied.contains(FRONT_ERP_DENIED_TEXT),
        "empty denial missing:\n{denied}"
    );
    assert!(
        !denied.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker leaked into empty state:\n{denied}"
    );
    assert!(
        !denied.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into empty state:\n{denied}"
    );
    assert!(
        !denied.contains("Open work Inbox in ERPX"),
        "inbox leaked into empty state:\n{denied}"
    );
    assert!(
        !notify_hrefs(&tree).iter().any(|href| href == "/acme/north"),
        "empty state linked a company"
    );
}

#[test]
fn rendered_front_notifications_error_branches_suppress_settings() {
    let choices = || {
        vec![
            front_choice("company:acme:north", "North", "north"),
            front_choice("company:acme:south", "South", "south"),
        ]
    };
    let locations = || vec!["branches/main".to_owned()];
    let (tree, sign_in) =
        notify_rendered_err("north", choices(), locations(), Some(PmsError::Unauthorized));
    assert!(
        sign_in.contains("Sign-in required"),
        "sign-in title missing:\n{sign_in}"
    );
    assert!(
        sign_in.contains("your session has expired"),
        "sign-in reason missing:\n{sign_in}"
    );
    assert!(
        !sign_in.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into sign-in:\n{sign_in}"
    );
    assert!(
        !sign_in.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker leaked into sign-in:\n{sign_in}"
    );
    assert!(
        !notify_hrefs(&tree)
            .iter()
            .any(|href| href == "/acme/north/branches/main/"),
        "sign-in linked the workspace"
    );
    let (tree, failed) = notify_rendered_err(
        "north",
        choices(),
        locations(),
        Some(PmsError::Unavailable("front desk unavailable".to_owned())),
    );
    assert!(
        failed.contains("front desk unavailable"),
        "failure reason missing:\n{failed}"
    );
    assert!(
        !failed.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into failure:\n{failed}"
    );
    assert!(
        !failed.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker leaked into failure:\n{failed}"
    );
    assert!(
        !failed.contains("Sign-in required"),
        "failure leaked sign-in block:\n{failed}"
    );
    assert!(
        !notify_hrefs(&tree)
            .iter()
            .any(|href| href == "/acme/north/branches/main/"),
        "failure linked the workspace"
    );
    let (_, missing) =
        notify_rendered_err("north", choices(), locations(), Some(PmsError::NotFound));
    assert!(
        missing.contains("It may belong to another workspace"),
        "not-found reason missing:\n{missing}"
    );
    assert!(
        !missing.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into not-found:\n{missing}"
    );
    assert!(
        !missing.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "picker leaked into not-found:\n{missing}"
    );
    let (tree, picked) =
        notify_rendered_err("north", choices(), locations(), Some(PmsError::Forbidden));
    assert!(
        picked.contains(FRONT_NOTIFICATIONS_PICKER_TEXT),
        "forbidden picker missing:\n{picked}"
    );
    assert!(
        !picked.contains(FRONT_PUSH_DENIED_TEXT),
        "settings leaked into forbidden picker:\n{picked}"
    );
    assert!(
        !picked.contains("Back to PMS"),
        "forbidden picker linked back:\n{picked}"
    );
    let hrefs = notify_hrefs(&tree);
    assert!(
        hrefs.iter().any(|href| href == "/acme/north"),
        "forbidden picker north href missing: {hrefs:?}"
    );
    assert!(
        hrefs.iter().any(|href| href == "/acme/south"),
        "forbidden picker south href missing: {hrefs:?}"
    );
    assert!(
        !hrefs
            .iter()
            .any(|href| href == "/acme/north/branches/main/"),
        "forbidden picker opened the workspace directly"
    );
}

fn acme_hotel_body() -> String {
    r#"{"data":{"properties":[{"id":"prop1","name":"Acme Seaside Hotel","branchId":"b1","state":"open","businessDate":"2026-01-01"}],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Acme Seaside Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB","taxBps":700,"serviceBps":1000,"country":"TH","timezone":"Asia/Bangkok","checkIn":"14:00","checkOut":"12:00","cancellationPolicy":"Free cancellation"}},"records":[]},"defaultDate":"2026-01-01","permissions":["pms.configure"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn north_hotel_body() -> String {
    r#"{"data":{"properties":[{"id":"prop9","name":"Northstar Grand Hotel","branchId":"b9","state":"open","businessDate":"2026-01-01"}],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"Northstar Grand Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB","taxBps":700,"serviceBps":1000,"country":"TH","timezone":"Asia/Bangkok","checkIn":"14:00","checkOut":"12:00","cancellationPolicy":"Free cancellation"}},"records":[]},"defaultDate":"2026-01-01","permissions":["pms.configure"],"userId":"u5"},"context":{}}"#.to_owned()
}

fn hotel_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    RoomsRecordSection(
        cell.port.clone(),
        cell.slug.clone(),
        cell.id.clone(),
        "pms_hotel_record".to_owned(),
        "overview".to_owned(),
    )
}

#[test]
fn rendered_rooms_hotel_record_wrong_holding_switch_suppresses_prior_hotel() {
    let acme_rec = Rec::new(200, &acme_hotel_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &north_hotel_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: "prop1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), hotel_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Acme Seaside Hotel"),
        "acme hotel missing:\n{ready}"
    );
    assert!(
        ready.contains("Free cancellation"),
        "acme detail missing:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("view=setup&property=prop1"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: "prop1".to_owned(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("Acme Seaside Hotel"),
        "acme hotel leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Northstar Grand Hotel"),
        "northstar hotel leaked early:\n{held}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("mismatched hotel id in PMS response"),
        "wrong-holding hotel rejection missing:\n{settled}"
    );
    assert!(
        !settled.contains("Acme Seaside Hotel"),
        "acme hotel survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("Northstar Grand Hotel"),
        "foreign hotel rendered for wrong id:\n{settled}"
    );
    assert!(
        !settled.contains("Hotel not found"),
        "mismatch masked as not found:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(north_rec.hits("view=setup&property=prop1"), 1);
    assert_eq!(north_rec.hits("view=setup&property=prop9"), 0);
}

fn hotel_section_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    HotelSetupRecordSection(
        cell.port.clone(),
        cell.slug.clone(),
        cell.id.clone(),
        "overview".to_owned(),
    )
}

#[test]
fn rendered_hotel_record_wrong_id_switch_suppresses_prior_hotel() {
    let rec = Rec::new(200, &acme_hotel_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: "prop1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), hotel_section_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Acme Seaside Hotel"),
        "acme hotel missing:\n{ready}"
    );
    assert!(
        ready.contains("Free cancellation"),
        "acme detail missing:\n{ready}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("view=setup&property=prop1"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(port, latch.clone()),
            slug: "acme".to_owned(),
            id: "prop9".to_owned(),
        },
    );
    assert!(held.contains("PMS · acme"), "acme heading missing:\n{held}");
    assert!(held.contains("Loading…"), "id switch must wait:\n{held}");
    assert!(
        !held.contains("Acme Seaside Hotel"),
        "prior hotel leaked into wrong-id frame:\n{held}"
    );
    assert!(
        !held.contains("mismatched hotel"),
        "rejection leaked early:\n{held}"
    );
    assert_eq!(rec.calls().len(), 1);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("mismatched hotel id in PMS response"),
        "wrong-id rejection missing:\n{settled}"
    );
    assert!(
        !settled.contains("Acme Seaside Hotel"),
        "prior hotel survived id switch:\n{settled}"
    );
    assert!(
        !settled.contains("Hotel not found"),
        "mismatch masked as not found:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("view=setup&property=prop1"), 1);
    assert_eq!(rec.hits("view=setup&property=prop9"), 1);
}

fn acme_housekeeping_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"t1","kind":"task","version":1,"updatedAt":100,"data":{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}},{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"dirty","dnd":false}}],"listMeta":{"section":"housekeeping","kind":"room","ids":["r1"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"dirty","building":"","floor":"","typeId":"","hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.housekeeping"],"userId":"u1","staff":[{"id":"u2","name":"Bea"}]},"context":{}}"#.to_owned()
}

fn completed_housekeeping_body() -> String {
    acme_housekeeping_body()
        .replace(r#""state":"pending""#, r#""state":"clean""#)
        .replace(r#""completedBy":"""#, r#""completedBy":"u2""#)
}

fn housekeeping_record_section_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    HousekeepingRecordSection(
        cell.port.clone(),
        cell.slug.clone(),
        cell.id.clone(),
        "pms_record".to_owned(),
        "overview".to_owned(),
    )
}

#[test]
fn rendered_completed_housekeeping_task_stays_readable_via_record_link() {
    let rec = Rec::new(200, &completed_housekeeping_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: "acme".to_owned(),
        id: "t1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell, housekeeping_record_section_root);
    let mut text = initial;
    text.push_str(&settle(&mut dom, &mut tree));
    assert!(text.contains("PMS · acme"), "acme heading missing:\n{text}");
    assert!(text.contains("Task t1"), "task heading missing:\n{text}");
    assert!(text.contains("101"), "completed task room missing:\n{text}");
    assert!(
        text.contains("Needs inspection"),
        "completed task state missing:\n{text}"
    );
    assert!(
        text.contains("Completed by"),
        "completer label missing:\n{text}"
    );
    assert!(text.contains("u2"), "completer missing:\n{text}");
    assert!(
        !text.contains("Task not found"),
        "completed task hidden by record link:\n{text}"
    );
    assert!(
        !text.contains("Access denied"),
        "completed task denied:\n{text}"
    );
    assert_eq!(rec.hits("section=housekeeping"), 1);
    assert_eq!(rec.hits("view=detail&id=t1"), 1);
}

fn northstar_housekeeping_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"North Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"t9","kind":"task","version":1,"updatedAt":100,"data":{"roomId":"r9","type":"departure","date":"2026-01-01","state":"pending","priority":"normal","assigneeId":"u9","checklist":["Bathroom"],"checked":[],"notes":"","completedBy":""}},{"id":"r9","kind":"room","version":1,"updatedAt":100,"data":{"number":"201","typeId":"deluxe","building":"B","floor":"2","active":true,"cleanliness":"dirty","dnd":false}}],"listMeta":{"section":"housekeeping","kind":"room","ids":["r9"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"dirty","building":"","floor":"","typeId":"","hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.housekeeping"],"userId":"u5","staff":[{"id":"u9","name":"Nia"}]},"context":{}}"#.to_owned()
}

fn housekeeping_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Housekeeping(cell.port.clone(), cell.slug.clone())
}

#[test]
fn rendered_housekeeping_wrong_holding_switch_suppresses_prior_tasks() {
    let acme_rec = Rec::new(200, &acme_housekeeping_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &northstar_housekeeping_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), housekeeping_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Room 101 · After check-out"),
        "acme task row missing:\n{ready}"
    );
    assert!(ready.contains("Urgent"), "acme priority missing:\n{ready}");
    assert!(ready.contains("Bea"), "acme staff missing:\n{ready}");
    assert!(
        !ready.contains("Room 201"),
        "northstar task leaked into acme:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=housekeeping"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("Room 101"),
        "acme task leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Room 201"),
        "northstar task leaked early:\n{held}"
    );
    assert!(!held.contains("Bea"), "acme staff leaked:\n{held}");
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Room 201 · After check-out"),
        "northstar task row missing:\n{settled}"
    );
    assert!(settled.contains("Nia"), "northstar staff missing:\n{settled}");
    assert!(
        !settled.contains("Room 101"),
        "acme task survived holding switch:\n{settled}"
    );
    assert!(!settled.contains("Bea"), "acme staff leaked:\n{settled}");
    assert!(
        !settled.contains("Urgent"),
        "acme priority survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("No housekeeping tasks match"),
        "northstar tasks missing:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=housekeeping"), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(north_rec.hits("section=housekeeping"), 1);
}

#[test]
fn rendered_housekeeping_permission_refusal_suppresses_prior_tasks() {
    let acme_rec = Rec::new(200, &acme_housekeeping_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), housekeeping_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Room 101 · After check-out"),
        "acme task row missing:\n{ready}"
    );
    assert!(ready.contains("Bea"), "acme staff missing:\n{ready}");
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=housekeeping"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(denied, latch.clone()),
            slug: "acme".to_owned(),
            id: String::new(),
        },
    );
    assert!(held.contains("Loading…"), "denied switch must wait:\n{held}");
    assert!(
        !held.contains("Room 101"),
        "prior task leaked into denied frame:\n{held}"
    );
    assert!(!held.contains("Bea"), "prior staff leaked:\n{held}");
    assert!(
        !held.contains("Access denied"),
        "denial leaked early:\n{held}"
    );
    assert_eq!(denied_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Access denied"),
        "permission refusal missing:\n{settled}"
    );
    assert!(
        settled.contains("Your role cannot do this"),
        "denied reason missing:\n{settled}"
    );
    assert!(
        !settled.contains("Room 101"),
        "denied task row leaked:\n{settled}"
    );
    assert!(!settled.contains("Bea"), "denied staff leaked:\n{settled}");
    assert!(!settled.contains("Urgent"), "denied priority leaked:\n{settled}");
    assert!(
        !settled.contains("No housekeeping tasks match"),
        "denial masked as empty list:\n{settled}"
    );
    assert!(
        !settled.contains("Try again"),
        "denied block offered retry:\n{settled}"
    );
    assert!(
        !settled.contains("Sign-in required"),
        "denial leaked sign-in block:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("section=housekeeping"), 1);
}

fn acme_housekeeping_body_with_permissions(permissions: &str) -> String {
    acme_housekeeping_body().replace(
        r#""permissions":["pms.housekeeping"]"#,
        &format!(r#""permissions":{permissions}"#),
    )
}

#[test]
fn rendered_housekeeping_inspect_permission_allows_and_read_only_denies() {
    let inspect_rec = Rec::new(
        200,
        &acme_housekeeping_body_with_permissions(r#"["pms.inspect"]"#),
    );
    let inspect_port = http("acme", "acme.jesadakorn.com", inspect_rec.clone());
    let text = screen_rendered(inspect_port, "acme", housekeeping_root);
    assert!(
        text.contains("Room 101 · After check-out"),
        "inspect task row missing:\n{text}"
    );
    assert!(text.contains("Bea"), "inspect staff missing:\n{text}");
    assert!(
        !text.contains("Access denied"),
        "inspect permission denied:\n{text}"
    );
    assert_eq!(inspect_rec.calls().len(), 1);
    assert_eq!(inspect_rec.hits("section=housekeeping"), 1);
    let read_rec = Rec::new(
        200,
        &acme_housekeeping_body_with_permissions(r#"["pms.read"]"#),
    );
    let read_port = http("acme", "acme.jesadakorn.com", read_rec.clone());
    let denied = screen_rendered(read_port, "acme", housekeeping_root);
    assert!(
        denied.contains("Access denied"),
        "read-only housekeeping must deny:\n{denied}"
    );
    assert!(
        denied.contains("Your role cannot do this"),
        "read-only denied reason missing:\n{denied}"
    );
    assert!(
        !denied.contains("Room 101"),
        "read-only housekeeping leaked task row:\n{denied}"
    );
    assert!(
        !denied.contains("Bea"),
        "read-only housekeeping leaked staff:\n{denied}"
    );
    assert!(
        !denied.contains("Urgent"),
        "read-only housekeeping leaked priority:\n{denied}"
    );
    assert!(
        !denied.contains("No housekeeping tasks match"),
        "read-only denial masked as empty list:\n{denied}"
    );
    assert!(
        !denied.contains("Try again"),
        "read-only denial offered retry:\n{denied}"
    );
    assert_eq!(read_rec.calls().len(), 1);
    assert_eq!(read_rec.hits("section=housekeeping"), 1);
}

fn acme_housekeeping_stay_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"s1","kind":"stay","version":2,"updatedAt":100,"data":{"state":"in_house","guestId":"guest-acme-1","reservationId":"res-acme-1","roomId":"room-acme-1","arrival":"2026-01-01","departure":"2026-01-03","adults":2,"prices":[{"date":"2026-01-01","total":198900},{"date":"2026-01-02","total":198900}]}}]},"permissions":["pms.read"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn pms_record_section_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    PmsRecordSection(
        cell.port.clone(),
        cell.slug.clone(),
        cell.id.clone(),
        "overview".to_owned(),
    )
}

#[test]
fn rendered_housekeeping_pms_record_wrong_id_switch_suppresses_prior_stay() {
    let rec = Rec::new(200, &acme_housekeeping_stay_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: port.clone(),
        slug: "acme".to_owned(),
        id: "s1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), pms_record_section_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("guest-acme-1"),
        "acme stay guest missing:\n{ready}"
    );
    assert!(
        ready.contains("room-acme-1"),
        "acme stay room missing:\n{ready}"
    );
    assert!(
        ready.contains("2026-01-01"),
        "acme stay arrival missing:\n{ready}"
    );
    assert!(
        ready.contains("in_house"),
        "acme stay state missing:\n{ready}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("view=detail&id=s1"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(port, latch.clone()),
            slug: "acme".to_owned(),
            id: "s9".to_owned(),
        },
    );
    assert!(held.contains("PMS · acme"), "acme heading missing:\n{held}");
    assert!(held.contains("Loading…"), "id switch must wait:\n{held}");
    assert!(
        !held.contains("guest-acme-1"),
        "prior stay leaked into wrong-id frame:\n{held}"
    );
    assert!(
        !held.contains("room-acme-1"),
        "prior stay room leaked into wrong-id frame:\n{held}"
    );
    assert!(
        !held.contains("selected stay missing"),
        "rejection leaked early:\n{held}"
    );
    assert_eq!(rec.calls().len(), 1);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("selected stay missing from PMS response"),
        "wrong-id rejection missing:\n{settled}"
    );
    assert!(
        !settled.contains("guest-acme-1"),
        "prior stay survived id switch:\n{settled}"
    );
    assert!(
        !settled.contains("room-acme-1"),
        "prior stay room survived id switch:\n{settled}"
    );
    assert!(
        !settled.contains("Stay not found"),
        "rejection masked as not found:\n{settled}"
    );
    assert_eq!(rec.calls().len(), 2);
    assert_eq!(rec.hits("view=detail&id=s1"), 1);
    assert_eq!(rec.hits("view=detail&id=s9"), 1);
}

fn front_desk_entry_body(permissions: &str) -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"e1","kind":"entry","version":1,"updatedAt":100,"data":{"guestAccountId":"ga1","date":"2026-06-08","description":"Minibar charge","kind":"charge","reference":"r1","net":900,"service":90,"tax":63,"total":1053,"method":"cash","originalId":""}}]},"defaultDate":"2026-01-01","permissions":["pms.frontdesk"],"userId":"u1"},"context":{}}"#
        .replace(
            r#""permissions":["pms.frontdesk"]"#,
            &format!(r#""permissions":{permissions}"#),
        )
}

fn front_desk_stay_body(permissions: &str) -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"s1","kind":"stay","version":2,"updatedAt":100,"data":{"state":"checked_out","guestId":"g-frontdesk","reservationId":"res1","roomId":"room1","arrival":"2026-06-08","departure":"2026-06-10","adults":2,"prices":[{"date":"2026-06-08","total":500},{"date":"2026-06-09","total":500}]}}]},"defaultDate":"2026-01-01","permissions":["pms.frontdesk"],"userId":"u1"},"context":{}}"#
        .replace(
            r#""permissions":["pms.frontdesk"]"#,
            &format!(r#""permissions":{permissions}"#),
        )
}

#[derive(Clone)]
struct FrontDeskRecProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    kind: String,
    section: String,
}

fn front_desk_rec_root(props: FrontDeskRecProps) -> Element {
    FrontDeskRecordSection(props.port, props.slug, props.id, props.kind, props.section)
}

fn front_desk_rec_rendered(
    port: Arc<dyn PmsPort>,
    slug: &str,
    id: &str,
    kind: &str,
    section: &str,
) -> String {
    let mut dom = VirtualDom::new_with_props(
        front_desk_rec_root,
        FrontDeskRecProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            section: section.to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle(&mut dom, &mut tree)
}

#[test]
fn rendered_front_desk_record_entry_and_stay_permitted_and_denied_scope() {
    let allowed_rec = Rec::new(200, &front_desk_entry_body(r#"["pms.frontdesk"]"#));
    let allowed_port = http("acme", "acme.jesadakorn.com", allowed_rec.clone());
    let allowed = front_desk_rec_rendered(allowed_port, "acme", "e1", "pms_entry", "overview");
    assert!(
        allowed.contains("Minibar charge"),
        "front desk entry missing:\n{allowed}"
    );
    assert!(
        allowed.contains("2026-06-08"),
        "front desk entry date missing:\n{allowed}"
    );
    assert!(
        allowed.contains("10.53 THB"),
        "front desk entry total missing:\n{allowed}"
    );
    assert!(
        !allowed.contains("Entry not found"),
        "permitted entry masked as not found:\n{allowed}"
    );
    assert_eq!(allowed_rec.calls().len(), 1);
    assert_eq!(allowed_rec.hits("view=detail&id=e1"), 1);
    let denied_rec = Rec::new(200, &front_desk_entry_body(r#"["pms.cashier"]"#));
    let denied_port = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let denied = front_desk_rec_rendered(denied_port, "acme", "e1", "pms_entry", "overview");
    assert!(
        denied.contains("Entry not found"),
        "cashier-only entry must deny:\n{denied}"
    );
    assert!(
        !denied.contains("Minibar charge"),
        "denied entry leaked:\n{denied}"
    );
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("view=detail&id=e1"), 1);
    let stay_rec = Rec::new(200, &front_desk_stay_body(r#"["pms.frontdesk"]"#));
    let stay_port = http("acme", "acme.jesadakorn.com", stay_rec.clone());
    let stay = front_desk_rec_rendered(stay_port, "acme", "s1", "pms_record", "overview");
    assert!(
        stay.contains("g-frontdesk"),
        "front desk stay guest missing:\n{stay}"
    );
    assert!(
        stay.contains("2026-06-08"),
        "front desk stay arrival missing:\n{stay}"
    );
    assert!(
        stay.contains("checked_out"),
        "front desk stay state missing:\n{stay}"
    );
    assert_eq!(stay_rec.calls().len(), 1);
    assert_eq!(stay_rec.hits("view=detail&id=s1"), 1);
    let stay_denied_rec = Rec::new(200, &front_desk_stay_body(r#"["pms.cashier"]"#));
    let stay_denied_port = http("acme", "acme.jesadakorn.com", stay_denied_rec.clone());
    let stay_denied =
        front_desk_rec_rendered(stay_denied_port, "acme", "s1", "pms_record", "overview");
    assert!(
        stay_denied.contains("Stay not found"),
        "cashier-only stay must deny:\n{stay_denied}"
    );
    assert!(
        !stay_denied.contains("g-frontdesk"),
        "denied stay leaked:\n{stay_denied}"
    );
    assert_eq!(stay_denied_rec.hits("view=detail&id=s1"), 1);
    let gated_rec = Rec::new(200, &front_desk_entry_body(r#"["pms.frontdesk"]"#));
    let gated_port = http("acme", "acme.jesadakorn.com", gated_rec.clone());
    let gated = front_desk_rec_rendered(gated_port, "acme", "e1", "pms_entry", "history");
    assert!(
        gated.contains("Entry not found"),
        "wrong section must be not found:\n{gated}"
    );
    assert!(
        !gated.contains("Minibar charge"),
        "wrong section leaked entry:\n{gated}"
    );
    assert_eq!(gated_rec.calls().len(), 0);
}

fn guest_account_detail_body(permissions: &str) -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"e1","kind":"entry","version":1,"updatedAt":100,"data":{"guestAccountId":"ga1","date":"2026-06-08","description":"Minibar charge","kind":"charge","reference":"r1","net":900,"service":90,"tax":63,"total":1053,"method":"cash","originalId":""}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#
        .replace(
            r#""permissions":["pms.cashier"]"#,
            &format!(r#""permissions":{permissions}"#),
        )
}

#[derive(Clone)]
struct GuestAccountRecProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
}

fn guest_account_rec_root(props: GuestAccountRecProps) -> Element {
    GuestAccountRecordSection(props.port, props.slug, props.id, "overview".to_owned())
}

fn guest_account_rec_rendered(port: Arc<dyn PmsPort>, slug: &str, id: &str) -> String {
    let mut dom = VirtualDom::new_with_props(
        guest_account_rec_root,
        GuestAccountRecProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle(&mut dom, &mut tree)
}

#[test]
fn rendered_guest_account_record_masked_without_financial_permission_and_forbidden_hides_data() {
    let allowed_rec = Rec::new(200, &guest_account_detail_body(r#"["pms.cashier"]"#));
    let allowed_port = http("acme", "acme.jesadakorn.com", allowed_rec.clone());
    let allowed = guest_account_rec_rendered(allowed_port, "acme", "ga1");
    assert!(
        allowed.contains("Ada bill"),
        "guest account bill name missing:\n{allowed}"
    );
    assert!(
        allowed.contains("15.00 THB"),
        "guest account balance missing:\n{allowed}"
    );
    assert!(
        allowed.contains("Minibar charge"),
        "guest account entry missing:\n{allowed}"
    );
    assert!(
        allowed.contains("10.53 THB"),
        "guest account entry total missing:\n{allowed}"
    );
    assert!(
        !allowed.contains("Amounts are hidden"),
        "cashier account masked:\n{allowed}"
    );
    assert_eq!(allowed_rec.calls().len(), 1);
    assert_eq!(allowed_rec.hits("view=detail&id=ga1"), 1);
    let masked_rec = Rec::new(200, &guest_account_detail_body(r#"["pms.frontdesk"]"#));
    let masked_port = http("acme", "acme.jesadakorn.com", masked_rec.clone());
    let masked = guest_account_rec_rendered(masked_port, "acme", "ga1");
    assert!(
        masked.contains("Ada bill"),
        "masked guest account bill name missing:\n{masked}"
    );
    assert!(
        masked.contains("Amounts are hidden for your role"),
        "masked guest account amounts notice missing:\n{masked}"
    );
    assert!(
        masked.contains("No entries are visible on this guest account."),
        "masked guest account entries notice missing:\n{masked}"
    );
    assert!(
        !masked.contains("Access denied"),
        "masked guest account claimed denial:\n{masked}"
    );
    assert!(
        !masked.contains("15.00 THB"),
        "masked guest account leaked balance due:\n{masked}"
    );
    assert!(
        !masked.contains("5.00 THB"),
        "masked guest account leaked advance held:\n{masked}"
    );
    assert!(
        !masked.contains("2.00 THB"),
        "masked guest account leaked deposit held:\n{masked}"
    );
    assert!(
        !masked.contains("Minibar charge"),
        "masked guest account leaked entry:\n{masked}"
    );
    assert!(
        !masked.contains("10.53 THB"),
        "masked guest account leaked entry total:\n{masked}"
    );
    assert_eq!(masked_rec.calls().len(), 1);
    assert_eq!(masked_rec.hits("view=detail&id=ga1"), 1);
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied_port = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let denied = guest_account_rec_rendered(denied_port, "acme", "ga1");
    assert!(
        denied.contains("Access denied"),
        "forbidden guest account must deny:\n{denied}"
    );
    assert!(
        denied.contains("Your role cannot do this"),
        "forbidden guest account reason missing:\n{denied}"
    );
    assert!(
        !denied.contains("Ada bill"),
        "forbidden guest account leaked bill name:\n{denied}"
    );
    assert!(
        !denied.contains("Minibar charge"),
        "forbidden guest account leaked entry:\n{denied}"
    );
    assert!(
        !denied.contains("15.00 THB"),
        "forbidden guest account leaked balance due:\n{denied}"
    );
    assert!(
        !denied.contains("Try again"),
        "forbidden guest account offered retry:\n{denied}"
    );
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("view=detail&id=ga1"), 1);
}

fn guest_account_section_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    GuestAccountRecordSection(
        cell.port.clone(),
        cell.slug.clone(),
        cell.id.clone(),
        "overview".to_owned(),
    )
}

#[test]
fn rendered_guest_account_record_permission_refusal_suppresses_prior_account_and_recovers() {
    let allowed_rec = Rec::new(200, &guest_account_detail_body(r#"["pms.cashier"]"#));
    let allowed = http("acme", "acme.jesadakorn.com", allowed_rec.clone());
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: allowed.clone(),
        slug: "acme".to_owned(),
        id: "ga1".to_owned(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), guest_account_section_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("Ada bill"), "ready bill name missing:\n{ready}");
    assert!(
        ready.contains("15.00 THB"),
        "ready balance missing:\n{ready}"
    );
    assert!(
        ready.contains("Minibar charge"),
        "ready entry missing:\n{ready}"
    );
    assert_eq!(allowed_rec.calls().len(), 1);
    assert_eq!(allowed_rec.hits("view=detail&id=ga1"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(denied, latch.clone()),
            slug: "acme".to_owned(),
            id: "ga1".to_owned(),
        },
    );
    assert!(held.contains("Loading…"), "denied switch must wait:\n{held}");
    assert!(
        !held.contains("Ada bill"),
        "prior account leaked into denied frame:\n{held}"
    );
    assert!(
        !held.contains("15.00 THB"),
        "prior balance leaked into denied frame:\n{held}"
    );
    assert!(
        !held.contains("Minibar charge"),
        "prior entry leaked into denied frame:\n{held}"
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
        settled.contains("Your role cannot do this"),
        "denied reason missing:\n{settled}"
    );
    assert!(
        !settled.contains("Ada bill"),
        "denied account name leaked:\n{settled}"
    );
    assert!(
        !settled.contains("15.00 THB"),
        "denied balance leaked:\n{settled}"
    );
    assert!(
        !settled.contains("Minibar charge"),
        "denied entry leaked:\n{settled}"
    );
    assert!(
        !settled.contains("Try again"),
        "denied block offered retry:\n{settled}"
    );
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("view=detail&id=ga1"), 1);
    let recovered = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: allowed,
            slug: "acme".to_owned(),
            id: "ga1".to_owned(),
        },
    );
    assert!(
        recovered.contains("Ada bill"),
        "recovered bill name missing:\n{recovered}"
    );
    assert!(
        recovered.contains("15.00 THB"),
        "recovered balance missing:\n{recovered}"
    );
    assert!(
        recovered.contains("Minibar charge"),
        "recovered entry missing:\n{recovered}"
    );
    assert!(
        !recovered.contains("Access denied"),
        "denial survived recovery:\n{recovered}"
    );
    assert_eq!(allowed_rec.calls().len(), 2);
    assert_eq!(allowed_rec.hits("view=detail&id=ga1"), 2);
}

#[test]
fn rendered_reservation_stay_record_direct_missing_and_forbidden_deep_links_hide_stay_and_actions() {
    let missing_rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_RECORD_NOT_FOUND","message":"missing"}}"#,
    );
    let missing_port = http("acme", "acme.jesadakorn.com", missing_rec.clone());
    let missing =
        night_rec_rendered(missing_port, "acme", "s9", "pms_record", "overview");
    assert!(
        missing.contains("Stay not found"),
        "direct missing stay must be not found:\n{missing}"
    );
    assert!(
        missing.contains("It may belong to another workspace"),
        "direct missing stay reason missing:\n{missing}"
    );
    assert!(
        !missing.contains("guest-acme-1"),
        "direct missing stay leaked another guest:\n{missing}"
    );
    assert!(
        !missing.contains("room-acme-1"),
        "direct missing stay leaked another room:\n{missing}"
    );
    assert!(
        !missing.contains("Front-desk actions"),
        "direct missing stay exposed actions:\n{missing}"
    );
    assert!(
        !missing.contains("Check in"),
        "direct missing stay exposed check-in:\n{missing}"
    );
    assert!(
        !missing.contains("Cancel stay"),
        "direct missing stay exposed cancel:\n{missing}"
    );
    assert_eq!(missing_rec.calls().len(), 1);
    assert_eq!(missing_rec.hits("view=detail&id=s9"), 1);
    let mismatch_rec = Rec::new(200, &acme_housekeeping_stay_body());
    let mismatch_port = http("acme", "acme.jesadakorn.com", mismatch_rec.clone());
    let mismatch =
        night_rec_rendered(mismatch_port, "acme", "s9", "pms_record", "overview");
    assert!(
        mismatch.contains("selected stay missing from PMS response"),
        "direct mismatched stay must be rejected:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("guest-acme-1"),
        "direct mismatched stay fell through to s1 guest:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("room-acme-1"),
        "direct mismatched stay fell through to s1 room:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("2026-01-03"),
        "direct mismatched stay fell through to s1 dates:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("Front-desk actions"),
        "direct mismatched stay exposed actions:\n{mismatch}"
    );
    assert!(
        !mismatch.contains("Cancel stay"),
        "direct mismatched stay exposed cancel:\n{mismatch}"
    );
    assert_eq!(mismatch_rec.calls().len(), 1);
    assert_eq!(mismatch_rec.hits("view=detail&id=s9"), 1);
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied_port = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let denied = night_rec_rendered(denied_port, "acme", "s1", "pms_record", "overview");
    assert!(
        denied.contains("Access denied"),
        "direct forbidden stay must deny:\n{denied}"
    );
    assert!(
        denied.contains("Your role cannot do this"),
        "direct forbidden stay reason missing:\n{denied}"
    );
    assert!(
        !denied.contains("guest-acme-1"),
        "direct forbidden stay leaked guest:\n{denied}"
    );
    assert!(
        !denied.contains("room-acme-1"),
        "direct forbidden stay leaked room:\n{denied}"
    );
    assert!(
        !denied.contains("Front-desk actions"),
        "direct forbidden stay exposed actions:\n{denied}"
    );
    assert!(
        !denied.contains("Check in"),
        "direct forbidden stay exposed check-in:\n{denied}"
    );
    assert!(
        !denied.contains("Cancel stay"),
        "direct forbidden stay exposed cancel:\n{denied}"
    );
    assert!(
        !denied.contains("Try again"),
        "direct forbidden stay offered retry:\n{denied}"
    );
    assert_eq!(denied_rec.calls().len(), 1);
    assert_eq!(denied_rec.hits("view=detail&id=s1"), 1);
}

fn acme_inventory_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"i1","kind":"item","version":2,"updatedAt":100,"data":{"name":"Cola","kind":"minibar","productId":"prod-cola","warehouseId":"wh1","price":5000,"clean":10,"issued":0,"laundry":0,"lost":0}},{"id":"i2","kind":"item","version":2,"updatedAt":100,"data":{"name":"Towel","kind":"linen","productId":"prod-towel","warehouseId":"wh1","price":0,"clean":3,"issued":4,"laundry":1,"lost":0}}],"listMeta":{"section":"inventory","kind":"item","ids":["i1","i2"],"page":1,"hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.configure","pms.housekeeping","pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn northstar_inventory_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"North Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"i9","kind":"item","version":2,"updatedAt":100,"data":{"name":"Yuzu soda","kind":"minibar","productId":"prod-yuzu","warehouseId":"wh9","price":6000,"clean":7,"issued":1,"laundry":0,"lost":0}}],"listMeta":{"section":"inventory","kind":"item","ids":["i9"],"page":1,"hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.configure","pms.housekeeping","pms.cashier"],"userId":"u5"},"context":{}}"#.to_owned()
}

fn inventory_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Inventory(cell.port.clone(), cell.slug.clone())
}

#[test]
fn rendered_minibar_wrong_holding_switch_suppresses_prior_items() {
    let acme_rec = Rec::new(200, &acme_inventory_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &northstar_inventory_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), inventory_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Minibar, linen and lost property"),
        "minibar title missing:\n{ready}"
    );
    assert!(ready.contains("Cola"), "acme minibar item missing:\n{ready}");
    assert!(ready.contains("Clean 10"), "acme stock counts missing:\n{ready}");
    assert!(ready.contains("Towel"), "acme linen item missing:\n{ready}");
    assert!(
        !ready.contains("Yuzu soda"),
        "northstar item leaked into acme:\n{ready}"
    );
    assert!(
        !ready.contains("No items match"),
        "acme items missing:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=inventory"), 1);
    assert_eq!(acme_rec.hits("view=detail"), 0);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("Cola"),
        "acme minibar item leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Towel"),
        "acme linen item leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Yuzu soda"),
        "northstar item leaked early:\n{held}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Yuzu soda"),
        "northstar minibar item missing:\n{settled}"
    );
    assert!(settled.contains("Clean 7"), "northstar stock missing:\n{settled}");
    assert!(
        !settled.contains("Cola"),
        "acme minibar item survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("Towel"),
        "acme linen item survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("Clean 10"),
        "acme stock counts survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("No items match"),
        "northstar items missing:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=inventory"), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(north_rec.hits("section=inventory"), 1);
    assert_eq!(north_rec.hits("view=detail"), 0);
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_events() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn live_els(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn field_el(tree: &Tree, field: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx]
                .attrs
                .iter()
                .any(|(key, value)| key == "id" && value == field)
        })
        .expect("field not found");
    tree.id_of(idx).expect("field element id")
}

fn button_el(tree: &Tree, label: &str) -> ElementId {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(label))
        .expect("button not found");
    tree.id_of(idx).expect("button element id")
}

fn send_event(dom: &mut VirtualDom, name: &str, data: Box<dyn Any>, id: ElementId) {
    install_events();
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(data)) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, name, event, id);
}

fn fill_field(dom: &mut VirtualDom, tree: &mut Tree, field: &str, value: &str) {
    let id = field_el(tree, field);
    send_event(
        dom,
        "input",
        Box::new(FormText {
            value: value.to_owned(),
        }),
        id,
    );
    settle(dom, tree);
}

fn click_button(dom: &mut VirtualDom, tree: &mut Tree, label: &str) -> String {
    let id = button_el(tree, label);
    send_event(dom, "click", Box::new(Click), id);
    settle(dom, tree)
}

fn load_report(dom: &mut VirtualDom, tree: &mut Tree, property: &str) -> String {
    fill_field(dom, tree, "pms-rpt-property", property);
    fill_field(dom, tree, "pms-rpt-from", "2026-01-01");
    fill_field(dom, tree, "pms-rpt-to", "2026-01-02");
    click_button(dom, tree, "Load report")
}

fn acme_report_body() -> String {
    r##"{"data":{"property":{"id":"prop1","name":"Hotel One","branchId":"br1","state":"open","businessDate":"2026-01-02"},"businessDate":"2026-01-02","currency":"THB","from":"2026-01-01","to":"2026-01-02","days":[{"date":"2026-01-01","capacity":10,"sold":5,"roomRevenue":500000,"netRevenue":540000,"tax":37800,"refunds":0,"cancellations":1,"noShows":0},{"date":"2026-01-02","capacity":10,"sold":8,"roomRevenue":800000,"netRevenue":860000,"tax":60200,"refunds":12000,"cancellations":0,"noShows":1}],"totals":{"capacity":20,"sold":13,"roomRevenue":1300000,"netRevenue":1400000,"tax":98000,"refunds":12000,"cancellations":1,"noShows":1,"occupancy":0.65,"adr":100000,"revpar":65000},"flow":{"arrivals":3,"departures":2,"inHouse":7},"balances":{"source":"pms_guest_accounts","due":250000,"advance":40000,"deposit":30000,"totalAccounts":9,"openAccounts":4,"creditAccounts":1,"accountsWithDue":2},"financeBalances":{"receivable":250000,"advance":-40000,"deposit":-30000,"refundPayable":-12000,"unallocated":0},"nightAudit":{"businessDate":"2026-01-02","nightState":null,"jobState":"completed","ready":true,"blockers":[]},"asOf":"2026-01-03T00:00:00Z","pace":{"current":{"asOf":"2026-01-03T00:00:00Z","coverageSince":null,"covered":true,"reservations":12,"roomNights":30,"quotedTotal":3000000},"previous":{"asOf":"2025-12-27T00:00:00Z","coverageSince":"2025-12-01T00:00:00Z","covered":true,"reservations":10,"roomNights":25,"quotedTotal":2400000},"netPickup":{"reservations":2,"roomNights":5,"quotedTotal":600000}},"channels":[{"source":"direct","reservations":8,"roomNights":20,"quotedTotal":2000000,"cancelled":1,"noShows":0,"recentPickup":2,"unknownCreation":0}]},"context":{}}"##.to_owned()
}

fn reports_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Reports(cell.port.clone(), cell.slug.clone())
}

#[test]
fn rendered_reports_wrong_holding_switch_suppresses_prior_report() {
    let acme_rec = Rec::new(200, &acme_report_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(
        404,
        r#"{"error":{"code":"PMS_NOT_FOUND","message":"Hotel not found in this workspace."}}"#,
    );
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), reports_root);
    let ready0 = settle(&mut dom, &mut tree);
    let form = format!("{initial}{ready0}");
    assert!(form.contains("PMS · acme"), "acme heading missing:\n{form}");
    assert!(form.contains("Hotel report"), "report form missing:\n{form}");
    assert!(form.contains("Load report"), "submit missing:\n{form}");
    assert!(
        !form.contains("Hotel One"),
        "report loaded without submit:\n{form}"
    );
    assert_eq!(acme_rec.calls().len(), 0);
    let ready = load_report(&mut dom, &mut tree, "prop1");
    assert!(ready.contains("Hotel One"), "acme report missing:\n{ready}");
    assert!(
        ready.contains("Daily report"),
        "acme daily report missing:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(
        acme_rec.hits("/reports/range?property=prop1&from=2026-01-01&to=2026-01-02"),
        1
    );
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(
        held.contains("Load report"),
        "northstar form missing:\n{held}"
    );
    assert!(
        !held.contains("Hotel One"),
        "acme report leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("Daily report"),
        "acme daily report leaked:\n{held}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    let held_submit = load_report(&mut dom, &mut tree, "prop1");
    assert!(
        !held_submit.contains("Hotel One"),
        "acme report leaked on northstar submit:\n{held_submit}"
    );
    assert!(
        !held_submit.contains("That record was not found."),
        "denial leaked early:\n{held_submit}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("That record was not found."),
        "wrong-tenant rejection missing:\n{settled}"
    );
    assert!(
        !settled.contains("Hotel One"),
        "acme report survived holding switch:\n{settled}"
    );
    assert!(
        !settled.contains("Daily report"),
        "foreign daily report rendered:\n{settled}"
    );
    assert!(
        !settled.contains("Try again"),
        "not-found block offered retry:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(
        north_rec.hits("/holdings/northstar/pms/reports/range?property=prop1"),
        1
    );
}

fn export_anchors(tree: &Tree, label: &str) -> Vec<Vec<(String, String)>> {
    live_els(tree)
        .into_iter()
        .filter(|idx| tree.els[*idx].tag == "a" && tree.text_of(*idx).contains(label))
        .map(|idx| tree.els[idx].attrs.clone())
        .collect()
}

fn anchor_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

#[test]
fn rendered_reports_exports_csv_only_after_load() {
    let rec = Rec::new(200, &acme_report_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), reports_root);
    let ready0 = settle(&mut dom, &mut tree);
    let form = format!("{initial}{ready0}");
    assert!(!form.contains("Export CSV"), "export before load:\n{form}");
    assert!(
        !form.contains("Export pace CSV"),
        "pace export before load:\n{form}"
    );
    assert!(export_anchors(&tree, "Export CSV").is_empty());
    assert!(export_anchors(&tree, "Export pace CSV").is_empty());
    let ready = load_report(&mut dom, &mut tree, "prop1");
    assert!(
        ready.contains("Export CSV"),
        "daily export missing:\n{ready}"
    );
    assert!(
        ready.contains("Export pace CSV"),
        "pace export missing:\n{ready}"
    );
    let daily = export_anchors(&tree, "Export CSV");
    assert_eq!(daily.len(), 1, "{daily:?}");
    assert_eq!(
        anchor_attr(&daily[0], "download"),
        Some("pms-2026-01-01-2026-01-02.csv")
    );
    let href = anchor_attr(&daily[0], "href").expect("daily href");
    assert!(
        href.starts_with("data:text/csv;charset=utf-8,%EF%BB%BF"),
        "{href}"
    );
    assert!(href.contains("2026-01-01%2C10%2C5%2C500000"), "{href}");
    assert!(
        href.contains("2026-01-02%2C10%2C8%2C800000%2C860000"),
        "{href}"
    );
    let pace = export_anchors(&tree, "Export pace CSV");
    assert_eq!(pace.len(), 1, "{pace:?}");
    assert_eq!(
        anchor_attr(&pace[0], "download"),
        Some("pms-pace-2026-01-01-2026-01-02.csv")
    );
    let pace_href = anchor_attr(&pace[0], "href").expect("pace href");
    assert!(
        pace_href.starts_with("data:text/csv;charset=utf-8,%EF%BB%BF"),
        "{pace_href}"
    );
    assert!(
        pace_href.contains("2025-12-27T00%3A00%3A00Z%2Ctrue%2C10%2C25%2C2400000"),
        "{pace_href}"
    );
    assert!(
        pace_href.contains("2026-01-03T00%3A00%3A00Z%2Ctrue%2C12%2C30%2C3000000"),
        "{pace_href}"
    );
}

fn acme_reservations_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"res1","kind":"reservation","version":3,"updatedAt":100,"data":{"number":"R-ACME-1","guestId":"g1","source":"direct","state":"confirmed"}},{"id":"g1","kind":"guest","version":1,"updatedAt":100,"data":{"name":"Ada"}}],"listMeta":{"section":"reservations","kind":"reservation","ids":["res1"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"","hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.reservations"],"userId":"u1"},"context":{}}"#.to_owned()
}

fn northstar_reservations_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop9","companyId":"co9","branchId":"b9","name":"North Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"res9","kind":"reservation","version":3,"updatedAt":100,"data":{"number":"R-NORTH-9","guestId":"g9","source":"direct","state":"confirmed"}},{"id":"g9","kind":"guest","version":1,"updatedAt":100,"data":{"name":"Nia"}}],"listMeta":{"section":"reservations","kind":"reservation","ids":["res9"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"","hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.reservations"],"userId":"u5"},"context":{}}"#.to_owned()
}

fn reservations_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    Reservations(cell.port.clone(), cell.slug.clone())
}

#[test]
fn rendered_reservations_wrong_holding_switch_suppresses_prior_rows() {
    let acme_rec = Rec::new(200, &acme_reservations_body());
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &northstar_reservations_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), reservations_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("R-ACME-1"),
        "acme reservation row missing:\n{ready}"
    );
    assert!(ready.contains("Ada"), "acme guest missing:\n{ready}");
    assert!(ready.contains("Confirmed"), "acme state missing:\n{ready}");
    assert!(
        !ready.contains("R-NORTH-9"),
        "northstar reservation leaked into acme:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=reservations"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("R-ACME-1"),
        "acme reservation leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("R-NORTH-9"),
        "northstar reservation leaked early:\n{held}"
    );
    assert!(!held.contains("Ada"), "acme guest leaked:\n{held}");
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("R-NORTH-9"),
        "northstar reservation row missing:\n{settled}"
    );
    assert!(settled.contains("Nia"), "northstar guest missing:\n{settled}");
    assert!(
        !settled.contains("R-ACME-1"),
        "acme reservation survived holding switch:\n{settled}"
    );
    assert!(!settled.contains("Ada"), "acme guest survived holding switch:\n{settled}");
    assert!(
        !settled.contains("No reservations match"),
        "northstar reservations missing:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=reservations"), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(north_rec.hits("section=reservations"), 1);
    assert_eq!(
        north_rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/pms?view=list&section=reservations"
    );
}

#[derive(Clone)]
struct NightRecProps {
    port: Arc<dyn PmsPort>,
    slug: String,
    id: String,
    kind: String,
    section: String,
}

fn night_rec_root(props: NightRecProps) -> Element {
    ReservationsRecordSection(
        props.port,
        props.slug,
        props.id,
        props.kind,
        props.section,
    )
}

fn night_rec_rendered(
    port: Arc<dyn PmsPort>,
    slug: &str,
    id: &str,
    kind: &str,
    section: &str,
) -> String {
    let mut dom = VirtualDom::new_with_props(
        night_rec_root,
        NightRecProps {
            port,
            slug: slug.to_owned(),
            id: id.to_owned(),
            kind: kind.to_owned(),
            section: section.to_owned(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle(&mut dom, &mut tree)
}

fn night_root(props: SwitchProps) -> Element {
    let cell = props.current.lock().expect("switch props");
    NightAudit(cell.port.clone(), cell.slug.clone())
}

fn night_audit_body(permissions: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}} ,"records":[{{"id":"n1","kind":"night","version":1,"updatedAt":100,"data":{{"date":"2025-12-31","state":"completed","message":""}}}}],"listMeta":{{"section":"night-audit","kind":"night","ids":["n1"],"from":"2025-12-02","to":"2026-03-02","page":1,"q":"","status":"","building":"","floor":"","typeId":"","hasNext":false}}}},"defaultDate":"2026-01-01","permissions":{permissions},"userId":"u1"}},"context":{{}}}}"##
    )
}

fn night_rendered(port: Arc<dyn PmsPort>, slug: &str) -> String {
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: slug.to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell, night_root);
    let mut text = initial;
    text.push_str(&settle(&mut dom, &mut tree));
    text
}

#[test]
fn rendered_night_audit_hotel_source_record_overview_only_home_and_bad_section_not_found() {
    let rec = Rec::new(200, &acme_reservations_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let text = night_rec_rendered(port, "acme", "src1", "pms_hotel_sources", "overview");
    assert!(text.contains("R-ACME-1"), "reservation row missing:\n{text}");
    assert!(text.contains("Ada"), "reservation guest missing:\n{text}");
    assert!(text.contains("Confirmed"), "reservation state missing:\n{text}");
    assert!(
        !text.contains("Hotel sources not found"),
        "overview masked as not found:\n{text}"
    );
    assert!(
        !text.contains("Access denied"),
        "overview wrongly denied:\n{text}"
    );
    assert!(!text.contains("PMS home"), "overview leaked home:\n{text}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("section=reservations"), 1);
    let bad_rec = Rec::new(200, &home_body());
    let bad_port = http("acme", "acme.jesadakorn.com", bad_rec.clone());
    let bad = night_rec_rendered(
        bad_port,
        "acme",
        "src1",
        "pms_hotel_sources",
        "details",
    );
    assert!(
        bad.contains("Hotel sources not found"),
        "bad section must be not found:\n{bad}"
    );
    assert!(
        !bad.contains("PMS home"),
        "bad section leaked home record:\n{bad}"
    );
    assert_eq!(bad_rec.calls().len(), 0);
    let empty_rec = Rec::new(200, &home_body());
    let empty_port = http("acme", "acme.jesadakorn.com", empty_rec.clone());
    let empty = night_rec_rendered(empty_port, "acme", "", "pms_hotel_sources", "overview");
    assert!(
        empty.contains("Hotel sources not found"),
        "empty id must be not found:\n{empty}"
    );
    assert!(
        !empty.contains("PMS home"),
        "empty id leaked home record:\n{empty}"
    );
    assert_eq!(empty_rec.calls().len(), 0);
}

#[test]
fn rendered_night_audit_audit_permission_allows_rows_and_reports_only_denies() {
    let allow_rec = Rec::new(200, &night_audit_body(r#"["pms.audit","pms.read"]"#));
    let allow_port = http("acme", "acme.jesadakorn.com", allow_rec.clone());
    let allow = night_rendered(allow_port, "acme");
    assert!(allow.contains("Night audit"), "night audit missing:\n{allow}");
    assert!(
        allow.contains("Close business day 2026-01-01"),
        "night audit day close missing:\n{allow}"
    );
    assert!(allow.contains("2025-12-31"), "night row missing:\n{allow}");
    assert!(
        !allow.contains("Access denied"),
        "audit permission denied:\n{allow}"
    );
    assert_eq!(allow_rec.calls().len(), 1);
    assert_eq!(allow_rec.hits("section=night-audit"), 1);
    let deny_rec = Rec::new(200, &night_audit_body(r#"["pms.read","pms.reports"]"#));
    let deny_port = http("acme", "acme.jesadakorn.com", deny_rec.clone());
    let deny = night_rendered(deny_port, "acme");
    assert!(
        deny.contains("Access denied"),
        "reports-only night audit must deny:\n{deny}"
    );
    assert!(
        !deny.contains("Close business day"),
        "denied night audit leaked day close:\n{deny}"
    );
    assert!(
        !deny.contains("2025-12-31"),
        "denied night audit leaked row:\n{deny}"
    );
    assert_eq!(deny_rec.calls().len(), 1);
    assert_eq!(deny_rec.hits("section=night-audit"), 1);
}

fn northstar_night_audit_body() -> String {
    night_audit_body(r#"["pms.audit","pms.read"]"#)
        .replace("2025-12-31", "2026-02-28")
        .replace(r#""id":"n1""#, r#""id":"n9""#)
        .replace(r#""ids":["n1"]"#, r#""ids":["n9"]"#)
}

#[test]
fn rendered_night_audit_wrong_holding_switch_suppresses_prior_rows() {
    let acme_rec = Rec::new(200, &night_audit_body(r#"["pms.audit","pms.read"]"#));
    let acme = http("acme", "acme.jesadakorn.com", acme_rec.clone());
    let north_rec = Rec::new(200, &northstar_night_audit_body());
    let north = http("northstar", "northstar.jesadakorn.com", north_rec.clone());
    let cell = Arc::new(Mutex::new(Cell {
        port: acme,
        slug: "acme".to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell.clone(), night_root);
    let mut ready = initial;
    ready.push_str(&settle(&mut dom, &mut tree));
    assert!(ready.contains("PMS · acme"), "acme heading missing:\n{ready}");
    assert!(
        ready.contains("Close business day 2026-01-01"),
        "acme day close missing:\n{ready}"
    );
    assert!(ready.contains("2025-12-31"), "acme night row missing:\n{ready}");
    assert!(
        !ready.contains("2026-02-28"),
        "northstar night row leaked into acme:\n{ready}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=night-audit"), 1);
    let latch = Latch::new();
    let held = switch_to(
        &cell,
        &mut dom,
        &mut tree,
        Cell {
            port: slow(north, latch.clone()),
            slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert!(
        held.contains("PMS · northstar"),
        "northstar heading missing:\n{held}"
    );
    assert!(held.contains("Loading…"), "holding switch must wait:\n{held}");
    assert!(
        !held.contains("2025-12-31"),
        "acme night row leaked into northstar:\n{held}"
    );
    assert!(
        !held.contains("2026-02-28"),
        "northstar night row leaked early:\n{held}"
    );
    assert!(
        !held.contains("Close business day"),
        "acme day close leaked into northstar:\n{held}"
    );
    assert_eq!(north_rec.calls().len(), 0);
    latch.release();
    let settled = settle(&mut dom, &mut tree);
    assert!(
        settled.contains("Close business day 2026-01-01"),
        "northstar day close missing:\n{settled}"
    );
    assert!(
        settled.contains("2026-02-28"),
        "northstar night row missing:\n{settled}"
    );
    assert!(
        !settled.contains("2025-12-31"),
        "acme night row survived holding switch:\n{settled}"
    );
    assert_eq!(acme_rec.calls().len(), 1);
    assert_eq!(acme_rec.hits("section=night-audit"), 1);
    assert_eq!(north_rec.calls().len(), 1);
    assert_eq!(north_rec.hits("section=night-audit"), 1);
}

fn reservations_entry_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"n1","kind":"entry","version":1,"updatedAt":100,"data":{"guestAccountId":"ga1","date":"2026-06-08","description":"Minibar charge","kind":"charge","reference":"r1","net":900,"service":90,"tax":63,"total":1053,"method":"cash","originalId":""}}],"listMeta":{"ids":["n1"],"page":1,"hasNext":false}},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn rendered_pms_entry_record_overview_only_home_and_bad_section_not_found() {
    let rec = Rec::new(200, &reservations_entry_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let text = night_rec_rendered(port, "acme", "n1", "pms_entry", "overview");
    assert!(
        text.contains("Guest account entry"),
        "pms entry title missing:\n{text}"
    );
    assert!(
        text.contains("Minibar charge"),
        "pms entry description missing:\n{text}"
    );
    assert!(text.contains("2026-06-08"), "pms entry date missing:\n{text}");
    assert!(text.contains("10.53 THB"), "pms entry total missing:\n{text}");
    assert!(
        !text.contains("Entry not found"),
        "overview masked as not found:\n{text}"
    );
    assert!(
        !text.contains("PMS home"),
        "entry detail leaked home:\n{text}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("view=detail&id=n1"), 1);
    let bad_rec = Rec::new(200, &home_body());
    let bad_port = http("acme", "acme.jesadakorn.com", bad_rec.clone());
    let bad = night_rec_rendered(bad_port, "acme", "n1", "pms_entry", "details");
    assert!(
        bad.contains("Entry not found"),
        "bad section must be not found:\n{bad}"
    );
    assert!(
        !bad.contains("PMS home"),
        "bad section leaked home record:\n{bad}"
    );
    assert_eq!(bad_rec.calls().len(), 0);
    let empty_rec = Rec::new(200, &home_body());
    let empty_port = http("acme", "acme.jesadakorn.com", empty_rec.clone());
    let empty = night_rec_rendered(empty_port, "acme", "", "pms_entry", "overview");
    assert!(
        empty.contains("Entry not found"),
        "empty id must be not found:\n{empty}"
    );
    assert!(
        !empty.contains("PMS home"),
        "empty id leaked home record:\n{empty}"
    );
    assert_eq!(empty_rec.calls().len(), 0);
}

fn front_rendered_at(
    choices: Vec<FrontCompanyChoice>,
    remembered: Option<String>,
    locations: Vec<String>,
) -> String {
    let mut dom = VirtualDom::new_with_props(
        front_root,
        FrontCell {
            choices,
            remembered,
            locations,
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle(&mut dom, &mut tree)
}

#[test]
fn rendered_front_holding_scope_remembered_redirects_and_empty_scope_denies() {
    let all = vec![front_choice("company:acme:north", "North", "north")];
    let scoped = authorized_front_companies(&all, &["company:acme:north".to_owned()]);
    let text = front_rendered_at(
        scoped.clone(),
        Some("/acme/north/holding/".to_owned()),
        vec!["holding".to_owned()],
    );
    assert!(text.contains("Continue to"), "holding redirect missing:\n{text}");
    assert!(
        text.contains("/acme/north/holding/"),
        "holding workspace missing:\n{text}"
    );
    assert!(
        !text.contains(FRONT_NO_LOCATION_TEXT),
        "denied text leaked into holding redirect:\n{text}"
    );
    assert!(
        !text.contains("North"),
        "picker label leaked into holding redirect:\n{text}"
    );
    let single = front_rendered_at(scoped, None, vec!["holding".to_owned()]);
    assert!(
        single.contains("Continue to"),
        "single holding choice must redirect:\n{single}"
    );
    assert!(
        single.contains("/acme/north"),
        "single holding href missing:\n{single}"
    );
    assert!(
        !single.contains("/acme/north/holding/"),
        "holding workspace invented for single choice:\n{single}"
    );
    let denied = front_rendered_at(
        authorized_front_companies(&all, &[]),
        Some("/acme/north/holding/".to_owned()),
        vec!["holding".to_owned()],
    );
    assert!(
        denied.contains(FRONT_NO_LOCATION_TEXT),
        "empty holding scope must deny:\n{denied}"
    );
    assert!(
        !denied.contains("/acme/north/holding/"),
        "denied holding workspace leaked:\n{denied}"
    );
    assert!(
        !denied.contains("Continue to"),
        "denied holding workspace redirected:\n{denied}"
    );
    assert!(
        !denied.contains("North"),
        "denied holding picker label leaked:\n{denied}"
    );
}

fn cashier_body(permissions: &str) -> String {
    format!(
        r##"{{"data":{{"properties":[],"snapshot":{{"property":{{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{{"currency":"THB"}}}},"records":[{{"id":"sh1","kind":"shift","version":2,"updatedAt":100,"data":{{"name":"Front till","userId":"u1","date":"2026-01-01","state":"open","opening":50000,"cash":25000,"counted":0,"variance":0,"handover":"","reviewedBy":""}}}}],"listMeta":{{"ids":["sh1"],"page":1,"hasNext":false}}}},"defaultDate":"2026-01-01","permissions":{permissions},"userId":"u1","staff":[{{"id":"u1","name":"Ada"}}]}},"context":{{}}}}"##
    )
}

fn screen_rendered(
    port: Arc<dyn PmsPort>,
    slug: &str,
    root: fn(SwitchProps) -> Element,
) -> String {
    let cell = Arc::new(Mutex::new(Cell {
        port,
        slug: slug.to_owned(),
        id: String::new(),
    }));
    let (mut dom, mut tree, initial) = switched_dom(cell, root);
    let mut text = initial;
    text.push_str(&settle(&mut dom, &mut tree));
    text
}

#[test]
fn rendered_cashier_shifts_branch_scope_allows_cashier_and_denies_reports_only() {
    let rec = Rec::new(200, &cashier_body(r#"["pms.cashier"]"#));
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let text = screen_rendered(port, "acme", cashier_root);
    assert!(text.contains("Front till"), "assigned shift missing:\n{text}");
    assert!(text.contains("Ada"), "shift holder missing:\n{text}");
    assert!(text.contains("2026-01-01"), "shift date missing:\n{text}");
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("section=cashier"), 1);
    let denied_rec = Rec::new(200, &cashier_body(r#"["pms.reports"]"#));
    let denied_port = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let denied = screen_rendered(denied_port, "acme", cashier_root);
    assert!(
        denied.contains("Access denied"),
        "reports-only shifts must deny:\n{denied}"
    );
    assert!(
        !denied.contains("Front till"),
        "denied shifts row leaked:\n{denied}"
    );
    assert_eq!(denied_rec.hits("section=cashier"), 1);
    let down_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let down_port = http("acme", "acme.jesadakorn.com", down_rec.clone());
    let down = screen_rendered(down_port, "acme", cashier_root);
    assert!(
        down.contains("Access denied"),
        "forbidden shifts must deny:\n{down}"
    );
    assert!(
        !down.contains("Front till"),
        "forbidden shifts row leaked:\n{down}"
    );
}

fn today_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"r1","kind":"room","version":1,"updatedAt":100,"data":{"number":"101","typeId":"deluxe","building":"A","floor":"1","active":true,"cleanliness":"clean","dnd":false}},{"id":"s1","kind":"stay","version":2,"updatedAt":200,"data":{"guestId":"g1","roomId":"r1","arrival":"2026-01-01","departure":"2026-01-01","adults":2,"state":"in_house","prices":[{"date":"2026-01-01","net":100,"service":10,"tax":7,"total":117}]}},{"id":"g1","kind":"guest","version":1,"updatedAt":100,"data":{"name":"Ada","email":"","phone":""}},{"id":"t1","kind":"task","version":1,"updatedAt":100,"data":{"roomId":"r1","type":"departure","date":"2026-01-01","state":"pending","priority":"urgent","assigneeId":"u2","checklist":[],"checked":[],"notes":"","completedBy":""}},{"id":"ga1","kind":"guest_account","version":1,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":0,"deposit":0}}],"listMeta":null},"defaultDate":"2026-01-01","permissions":["pms.read","pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn rendered_today_holding_scope_shows_dashboard_and_denies_on_forbidden() {
    let rec = Rec::new(200, &today_body());
    let port = http("acme", "acme.jesadakorn.com", rec.clone());
    let text = screen_rendered(port, "acme", today_root);
    assert!(text.contains("101"), "today room missing:\n{text}");
    assert!(text.contains("Occupied"), "today occupancy missing:\n{text}");
    assert!(text.contains("Ada"), "today guest missing:\n{text}");
    assert!(
        text.contains("Guests in house"),
        "today summary missing:\n{text}"
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(rec.hits("view=dashboard"), 1);
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let denied_port = http("acme", "acme.jesadakorn.com", denied_rec.clone());
    let denied = screen_rendered(denied_port, "acme", today_root);
    assert!(
        denied.contains("Access denied"),
        "forbidden today must deny:\n{denied}"
    );
    assert!(
        !denied.contains("101"),
        "forbidden today room leaked:\n{denied}"
    );
    assert!(
        !denied.contains("Ada"),
        "forbidden today guest leaked:\n{denied}"
    );
    assert_eq!(denied_rec.hits("view=dashboard"), 1);
}

#[test]
fn rendered_front_branch_shifts_and_department_kitchen_redirects_require_assigned_location() {
    let all = vec![front_choice("company:acme:north", "North", "north")];
    let scoped = authorized_front_companies(&all, &["company:acme:north".to_owned()]);
    let shifts = front_rendered_at(
        scoped.clone(),
        Some("/acme/north/branches/main/shifts".to_owned()),
        vec!["branches/main".to_owned()],
    );
    assert!(
        shifts.contains("/acme/north/branches/main/shifts"),
        "assigned branch shifts redirect missing:\n{shifts}"
    );
    assert!(
        !shifts.contains(FRONT_NO_LOCATION_TEXT),
        "assigned branch shifts denied:\n{shifts}"
    );
    let kitchen = front_rendered_at(
        scoped.clone(),
        Some("/acme/north/departments/main/kitchen".to_owned()),
        vec!["departments/main".to_owned()],
    );
    assert!(
        kitchen.contains("/acme/north/departments/main/kitchen"),
        "assigned department kitchen redirect missing:\n{kitchen}"
    );
    assert!(
        !kitchen.contains(FRONT_NO_LOCATION_TEXT),
        "assigned department kitchen denied:\n{kitchen}"
    );
    let unassigned = front_rendered_at(
        scoped,
        Some("/acme/north/departments/main/kitchen".to_owned()),
        vec!["branches/main".to_owned()],
    );
    assert!(
        !unassigned.contains("/acme/north/departments/main/kitchen"),
        "unassigned department kitchen leaked:\n{unassigned}"
    );
    assert!(
        !unassigned.contains("/acme/north/branches/main/shifts"),
        "unassigned branch shifts leaked:\n{unassigned}"
    );
    let denied = front_rendered_at(
        authorized_front_companies(&all, &[]),
        Some("/acme/north/branches/main/shifts".to_owned()),
        vec!["branches/main".to_owned()],
    );
    assert!(
        denied.contains(FRONT_NO_LOCATION_TEXT),
        "empty branch scope must deny:\n{denied}"
    );
    assert!(
        !denied.contains("/acme/north/branches/main/shifts"),
        "denied branch shifts leaked:\n{denied}"
    );
}
