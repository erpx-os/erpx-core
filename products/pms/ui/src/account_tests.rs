use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    AccountFilter, CashierPage, Entry, Fut, Guest, GuestAccount, GuestAccountDetail,
    GuestAccountPage, GuestFilter, GuestPage, HttpPmsPort, PmsError, PmsPort, Reservation,
    ReservationFilter, ReservationPage, RoomPage, SectionAction, SectionIntent, StayPage,
    build_section_command, can_account_close, can_account_create, can_account_merge,
    can_account_rename, can_entry_transfer,
};
use crate::screens::{GuestAccounts, next_section_intent, section_terms_changed, transferable_entries};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn account(id: &str, state: &str, due: Option<i64>, advance: Option<i64>, deposit: Option<i64>) -> GuestAccount {
    GuestAccount {
        id: id.to_owned(),
        name: "Ada bill".to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: state.to_owned(),
        due_minor: due,
        advance_minor: advance,
        deposit_minor: deposit,
        currency: "THB".to_owned(),
    }
}

fn entry(id: &str, kind: &str, total_minor: i64) -> Entry {
    Entry {
        id: id.to_owned(),
        account_id: "ga1".to_owned(),
        date: "2026-01-01".to_owned(),
        description: "Minibar".to_owned(),
        kind: kind.to_owned(),
        reference: String::new(),
        total_minor,
        currency: "THB".to_owned(),
    }
}

fn intent(target: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn create() -> SectionAction {
    SectionAction::GuestAccountCreate {
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        name: "Ada bill".to_owned(),
    }
}

fn transfer() -> SectionAction {
    SectionAction::GuestAccountTransfer {
        account_id: "ga1".to_owned(),
        entry_id: "e1".to_owned(),
        to_account_id: "ga2".to_owned(),
        reason: "Split bill".to_owned(),
    }
}

#[test]
fn account_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_account_create(&cashier));
    assert!(!can_account_create(&frontdesk));
    assert!(!can_account_create(&[]));
    let open = account("ga1", "open", Some(1500), Some(500), Some(200));
    assert!(can_account_rename(&open));
    assert!(can_account_rename(&account("ga1", "credit", Some(0), Some(0), Some(0))));
    assert!(!can_account_rename(&account("ga1", "closed", Some(0), Some(0), Some(0))));
    assert!(can_account_close(&account("ga1", "open", Some(0), Some(0), Some(0))));
    assert!(can_account_close(&account("ga1", "credit", Some(1500), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(1), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(0), Some(1), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", Some(0), Some(0), Some(1))));
    assert!(!can_account_close(&account("ga1", "closed", Some(0), Some(0), Some(0))));
    assert!(!can_account_close(&account("ga1", "open", None, None, None)));
    let other = account("ga2", "open", Some(0), Some(0), Some(0));
    assert!(can_account_merge(&open, &other));
    assert!(!can_account_merge(&open, &open));
    assert!(!can_account_merge(&open, &account("ga2", "closed", Some(0), Some(0), Some(0))));
    let different_booking = GuestAccount {
        reservation_id: "res2".to_owned(),
        ..account("ga2", "open", Some(0), Some(0), Some(0))
    };
    assert!(!can_account_merge(&open, &different_booking));
    assert!(can_entry_transfer(&open, &entry("e1", "charge", 1053), &other));
    assert!(can_entry_transfer(&open, &entry("e1", "transfer", 1500), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "payment", -500), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 1501), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "adjustment", 100), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 0), &other));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 100), &open));
    assert!(!can_entry_transfer(&open, &entry("e1", "charge", 100), &account("ga2", "closed", Some(0), Some(0), Some(0))));
    let wrong_account = Entry {
        account_id: "ga2".to_owned(),
        ..entry("e1", "charge", 100)
    };
    assert!(!can_entry_transfer(&open, &wrong_account, &other));
    assert!(!can_entry_transfer(&account("ga1", "open", None, None, None), &entry("e1", "charge", 100), &other));
}

#[test]
fn transferable_entries_keep_only_movable_charges() {
    let entries = vec![
        entry("e1", "charge", 1053),
        entry("e2", "payment", -1053),
        entry("e3", "transfer", 200),
        entry("e4", "charge", 0),
        entry("e5", "adjustment", -50),
    ];
    let kept = transferable_entries(&entries);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].id, "e1");
    assert_eq!(kept[1].id, "e3");
}

#[test]
fn account_action_targets_match_server() {
    assert_eq!(create().operation(), "guest_account.create");
    assert_eq!(create().target_id(), None);
    assert_eq!(create().target_kind(), None);
    let update = SectionAction::GuestAccountUpdate {
        account_id: "ga1".to_owned(),
        name: "Renamed".to_owned(),
    };
    assert_eq!(update.operation(), "guest_account.update");
    assert_eq!(update.target_id(), Some("ga1"));
    assert_eq!(update.target_kind(), Some("guest_account"));
    assert_eq!(transfer().operation(), "guest_account.transfer");
    assert_eq!(transfer().target_id(), Some("ga1"));
    assert_eq!(transfer().target_kind(), Some("guest_account"));
    let close = SectionAction::GuestAccountClose {
        account_id: "ga1".to_owned(),
    };
    assert_eq!(close.operation(), "guest_account.close");
    assert_eq!(close.target_id(), Some("ga1"));
    assert_eq!(close.target_kind(), Some("guest_account"));
    let merge = SectionAction::GuestAccountMerge {
        account_id: "ga1".to_owned(),
        to_account_id: "ga2".to_owned(),
    };
    assert_eq!(merge.operation(), "guest_account.merge");
    assert_eq!(merge.target_id(), Some("ga1"));
    assert_eq!(merge.target_kind(), Some("guest_account"));
}

#[test]
fn build_account_commands_envelope_and_validation_hold() {
    let created = build_section_command("prop1", 1, None, &intent("", create())).expect("create command");
    assert_eq!(created["operation"], "guest_account.create");
    assert_eq!(created["propertyId"], "prop1");
    assert_eq!(created["expectedVersion"], 1);
    assert_eq!(created["input"]["guestId"], "g1");
    assert_eq!(created["input"]["reservationId"], "res1");
    assert_eq!(created["input"]["name"], "Ada bill");
    let unlinked = build_section_command(
        "prop1",
        1,
        None,
        &intent(
            "",
            SectionAction::GuestAccountCreate {
                guest_id: "g1".to_owned(),
                reservation_id: String::new(),
                name: "Solo bill".to_owned(),
            },
        ),
    )
    .expect("unlinked create command");
    assert_eq!(unlinked["input"]["reservationId"], "");
    let renamed = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountUpdate {
                account_id: "ga1".to_owned(),
                name: "  Renamed bill  ".to_owned(),
            },
        ),
    )
    .expect("rename command");
    assert_eq!(renamed["operation"], "guest_account.update");
    assert_eq!(renamed["input"]["accountId"], "ga1");
    assert_eq!(renamed["input"]["name"], "Renamed bill");
    let moved = build_section_command("prop1", 1, Some(3), &intent("ga1", transfer())).expect("transfer command");
    assert_eq!(moved["operation"], "guest_account.transfer");
    assert_eq!(moved["input"]["entryId"], "e1");
    assert_eq!(moved["input"]["toGuestAccountId"], "ga2");
    assert_eq!(moved["input"]["reason"], "Split bill");
    assert!(moved["input"].get("accountId").is_none());
    let closed = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountClose {
                account_id: "ga1".to_owned(),
            },
        ),
    )
    .expect("close command");
    assert_eq!(closed["operation"], "guest_account.close");
    assert_eq!(closed["input"]["id"], "ga1");
    let merged = build_section_command(
        "prop1",
        1,
        Some(3),
        &intent(
            "ga1",
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: "ga2".to_owned(),
            },
        ),
    )
    .expect("merge command");
    assert_eq!(merged["operation"], "guest_account.merge");
    assert_eq!(merged["input"]["id"], "ga1");
    assert_eq!(merged["input"]["toGuestAccountId"], "ga2");
    let bad_cases: Vec<(String, SectionAction)> = vec![
        (
            "".to_owned(),
            SectionAction::GuestAccountCreate {
                guest_id: String::new(),
                reservation_id: "res1".to_owned(),
                name: "Ada bill".to_owned(),
            },
        ),
        (
            "".to_owned(),
            SectionAction::GuestAccountCreate {
                guest_id: "g1".to_owned(),
                reservation_id: "res1".to_owned(),
                name: " ".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountUpdate {
                account_id: "ga1".to_owned(),
                name: "x".repeat(2001),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: String::new(),
                to_account_id: "ga2".to_owned(),
                reason: "Split bill".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: "e1".to_owned(),
                to_account_id: "ga1".to_owned(),
                reason: "Split bill".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountTransfer {
                account_id: "ga1".to_owned(),
                entry_id: "e1".to_owned(),
                to_account_id: "ga2".to_owned(),
                reason: " ".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: "ga1".to_owned(),
            },
        ),
        (
            "ga1".to_owned(),
            SectionAction::GuestAccountMerge {
                account_id: "ga1".to_owned(),
                to_account_id: String::new(),
            },
        ),
    ];
    for (target, action) in bad_cases {
        let built = build_section_command("prop1", 1, Some(3), &intent(&target, action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
    let wrong_target = build_section_command("prop1", 1, Some(3), &intent("ga2", transfer()));
    assert!(matches!(wrong_target, Err(PmsError::Invalid(_))));
}

#[test]
fn account_intent_reuse_rules_hold() {
    let prev = intent("ga1", transfer());
    let same = next_section_intent(Some(prev.clone()), "ga1", transfer(), true).expect("same terms reuse");
    assert_eq!(same, prev);
    let changed = SectionAction::GuestAccountTransfer {
        account_id: "ga1".to_owned(),
        entry_id: "e1".to_owned(),
        to_account_id: "ga2".to_owned(),
        reason: "Guest asked".to_owned(),
    };
    assert_eq!(next_section_intent(Some(prev.clone()), "ga1", changed.clone(), true), None);
    assert!(section_terms_changed(Some(&prev), "ga1", &changed, true));
    assert!(!section_terms_changed(Some(&prev), "ga1", &changed, false));
    let fresh = next_section_intent(Some(prev.clone()), "ga1", changed, false).expect("certain change mints");
    assert_ne!(fresh.key, prev.key);
    assert_eq!(fresh.key.len(), 32);
    assert!(fresh.key.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    detail_body_text: String,
    post_status: u16,
}

impl RouteRec {
    fn new(detail_body_text: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            detail_body_text: detail_body_text.to_owned(),
            post_status: 200,
        }
    }

    fn denied(detail_body_text: &str) -> Self {
        Self {
            post_status: 403,
            ..Self::new(detail_body_text)
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for RouteRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: 200,
            body: self.detail_body_text.clone(),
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
        if self.post_status == 200 {
            return Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"ok":true},"context":{}}"#.to_owned(),
            });
        }
        Ok(TransportResponse {
            status: self.post_status,
            body: r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#.to_owned(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("unused".to_owned())
    }
}

fn http(rec: RouteRec) -> HttpPmsPort<RouteRec> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(ctx)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn account_detail_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"state":"open"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_account_actions_use_facts() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent("", create()))).expect("create");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=guest-accounts"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest_account.create""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestId":"g1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reservationId":"res1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""name":"Ada bill""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent("ga1", transfer()))).expect("transfer");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"guest_account.transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""entryId":"e1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""toGuestAccountId":"ga2""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reason":"Split bill""#), "{}", calls[1].0);
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountClose {
            account_id: "ga1".to_owned(),
        },
    )))
    .expect("close");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"guest_account.close""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"ga1""#), "{}", calls[1].0);
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountMerge {
            account_id: "ga1".to_owned(),
            to_account_id: "ga2".to_owned(),
        },
    )))
    .expect("merge");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"guest_account.merge""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""toGuestAccountId":"ga2""#), "{}", calls[1].0);
}

#[test]
fn http_account_validation_posts_nothing() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let bad = intent(
        "ga1",
        SectionAction::GuestAccountTransfer {
            account_id: "ga1".to_owned(),
            entry_id: "e1".to_owned(),
            to_account_id: "ga1".to_owned(),
            reason: "Split bill".to_owned(),
        },
    );
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_account_denied_maps_to_forbidden() {
    let rec = RouteRec::denied(&account_detail_body());
    let port = http(rec);
    let err = run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountClose {
            account_id: "ga1".to_owned(),
        },
    )))
    .expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
}

struct RenderPort {
    permissions: Vec<String>,
}

fn guest() -> Guest {
    Guest {
        id: "g1".to_owned(),
        name: "Ada Lovelace".to_owned(),
        email: "ada@example.com".to_owned(),
        phone: "0812345678".to_owned(),
        nationality: "TH".to_owned(),
        document_ref: String::new(),
        notes: String::new(),
        preferred_language: String::new(),
        room_preference: String::new(),
        requests: Vec::new(),
    }
}

fn reservation() -> Reservation {
    Reservation {
        id: "res1".to_owned(),
        number: "R-1".to_owned(),
        guest_id: "g1".to_owned(),
        guest_name: "Ada Lovelace".to_owned(),
        source: "direct".to_owned(),
        state: "confirmed".to_owned(),
        external_ref: String::new(),
        group_name: String::new(),
        campaign_code: String::new(),
        notes: String::new(),
        has_booking_policy: false,
    }
}

impl PmsPort for RenderPort {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            Ok(RoomPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Room>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, StayPage> {
        Box::pin(async move {
            Ok(StayPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<crate::port::Stay>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_cashier<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CashierPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(CashierPage {
                items: Vec::new(),
                next_cursor: None,
                permissions,
                user_id: "u1".to_owned(),
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
                currency: "THB".to_owned(),
                staff: Vec::new(),
            })
        })
    }

    fn list_guest_accounts_in<'a>(
        &'a self,
        _filter: &'a AccountFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestAccountPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(GuestAccountPage {
                items: vec![
                    account("ga1", "open", Some(1500), Some(500), Some(200)),
                    account("ga2", "open", Some(0), Some(0), Some(0)),
                ],
                next_cursor: None,
                permissions,
            })
        })
    }

    fn get_guest_account<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<GuestAccountDetail>> {
        let found = (id == "ga1").then(|| GuestAccountDetail {
            account: account("ga1", "open", Some(1500), Some(500), Some(200)),
            entries: vec![entry("e1", "charge", 1053)],
        });
        Box::pin(async move { Ok(found) })
    }

    fn list_guests_in<'a>(
        &'a self,
        _filter: &'a GuestFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, GuestPage> {
        Box::pin(async move {
            Ok(GuestPage {
                items: vec![guest()],
                next_cursor: None,
                permissions: vec!["pms.cashier".to_owned()],
                property_state: "open".to_owned(),
            })
        })
    }

    fn list_reservations_in<'a>(
        &'a self,
        _filter: &'a ReservationFilter,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, ReservationPage> {
        Box::pin(async move {
            Ok(ReservationPage {
                items: vec![reservation()],
                next_cursor: None,
                stays: Vec::new(),
                guests: Vec::new(),
                room_types: Vec::new(),
                rates: Vec::new(),
                blocks: Vec::new(),
                permissions: vec!["pms.cashier".to_owned()],
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
            })
        })
    }
}

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
    slug: String,
}

fn root(props: RootProps) -> Element {
    GuestAccounts(props.port, props.slug)
}

fn mutation_text(mutations: &Mutations) -> String {
    let mut out = String::new();
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                if !value.starts_with(".pms-root") {
                    out.push_str(value);
                    out.push('\n');
                }
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => {
                out.push_str(value);
                out.push('\n');
            }
            _ => {}
        }
    }
    out
}

fn render_text(mut dom: VirtualDom) -> String {
    let mut out = String::new();
    out.push_str(&mutation_text(&dom.rebuild_to_vec()));
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        out.push_str(&mutation_text(&mutations));
        if done {
            break;
        }
    }
    out
}

fn guest_accounts_text(permissions: Vec<String>) -> String {
    let port: Arc<dyn PmsPort> = Arc::new(RenderPort { permissions });
    let dom = VirtualDom::new_with_props(root, RootProps {
        port,
        slug: "acme".to_owned(),
    });
    render_text(dom)
}

#[test]
fn rendered_guest_account_create_form_by_role() {
    let allowed = guest_accounts_text(vec!["pms.cashier".to_owned()]);
    assert!(allowed.contains("New guest account"), "{allowed}");
    assert!(allowed.contains("Create guest account"), "{allowed}");
    assert!(allowed.contains("Ada Lovelace"), "{allowed}");
    let denied = guest_accounts_text(vec!["pms.frontdesk".to_owned()]);
    assert!(denied.contains("New guest account"), "{denied}");
    assert!(
        denied.contains("New guest accounts need the cashier permission"),
        "{denied}"
    );
}
