use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    AccountFilter, CashierPage, Fut, GuestAccount, GuestAccountDetail, GuestAccountPage,
    HttpPmsPort, PmsError, PmsPort, RoomPage, SectionAction, SectionIntent, Shift, StayPage,
    TransferPage, build_section_command, can_apply_deposit, can_payment, can_refund_request,
};
use crate::screens::{GuestAccounts, own_open_shifts};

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

fn account(state: &str, due: Option<i64>, advance: Option<i64>, deposit: Option<i64>) -> GuestAccount {
    GuestAccount {
        id: "ga1".to_owned(),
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

fn intent(action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: "ga1".to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn payment_receive() -> SectionAction {
    SectionAction::PaymentReceive {
        account_id: "ga1".to_owned(),
        amount_minor: 250_050,
        method: "transfer".to_owned(),
        reference: "bank-ref-1".to_owned(),
        shift_id: "sh1".to_owned(),
    }
}

#[test]
fn payment_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    assert!(can_payment(&cashier, "open"));
    assert!(can_payment(&cashier, "credit"));
    assert!(!can_payment(&cashier, "closed"));
    assert!(!can_payment(&frontdesk, "open"));
    assert!(!can_payment(&[], "open"));
    let held = account("open", Some(1500), Some(500), Some(200));
    assert!(can_apply_deposit(&held, 200));
    assert!(can_apply_deposit(&held, 1));
    assert!(!can_apply_deposit(&held, 201));
    assert!(!can_apply_deposit(&account("open", Some(100), Some(0), Some(200)), 150));
    assert!(!can_apply_deposit(&held, 0));
    assert!(!can_apply_deposit(&account("open", None, None, None), 1));
    assert!(can_refund_request(&held, "advance", 500));
    assert!(can_refund_request(&held, "deposit", 200));
    assert!(!can_refund_request(&held, "advance", 501));
    assert!(!can_refund_request(&held, "deposit", 201));
    assert!(!can_refund_request(&held, "other", 1));
    assert!(!can_refund_request(&account("open", None, None, None), "advance", 1));
}

#[test]
fn build_payment_commands_envelope_and_validation_hold() {
    let command = build_section_command("prop1", 1, Some(1), &intent(payment_receive()))
        .expect("payment command");
    assert_eq!(command["operation"], "payment.receive");
    assert_eq!(command["propertyId"], "prop1");
    assert_eq!(command["expectedVersion"], 1);
    assert_eq!(command["input"]["guestAccountId"], "ga1");
    assert_eq!(command["input"]["amount"], 250_050);
    assert_eq!(command["input"]["method"], "transfer");
    assert_eq!(command["input"]["reference"], "bank-ref-1");
    assert_eq!(command["input"]["shiftId"], "sh1");
    let deposit = build_section_command(
        "prop1",
        1,
        Some(1),
        &intent(SectionAction::PaymentDeposit {
            account_id: "ga1".to_owned(),
            amount_minor: 10_000,
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: "sh1".to_owned(),
        }),
    )
    .expect("deposit command");
    assert_eq!(deposit["operation"], "payment.deposit");
    assert_eq!(deposit["input"]["reference"], "");
    let applied = build_section_command(
        "prop1",
        1,
        Some(1),
        &intent(SectionAction::PaymentApplyDeposit {
            account_id: "ga1".to_owned(),
            amount_minor: 20_000,
            reason: "Damage".to_owned(),
        }),
    )
    .expect("apply deposit command");
    assert_eq!(applied["operation"], "payment.apply_deposit");
    assert_eq!(applied["input"]["amount"], 20_000);
    assert_eq!(applied["input"]["reason"], "Damage");
    let refund = build_section_command(
        "prop1",
        1,
        Some(1),
        &intent(SectionAction::RefundRequest {
            account_id: "ga1".to_owned(),
            amount_minor: 30_000,
            pocket: "advance".to_owned(),
            reason: "Guest left early".to_owned(),
        }),
    )
    .expect("refund command");
    assert_eq!(refund["operation"], "refund.request");
    assert_eq!(refund["input"]["pocket"], "advance");
    assert_eq!(refund["input"]["reason"], "Guest left early");
    let bad_cases = [
        SectionAction::PaymentReceive {
            account_id: "ga1".to_owned(),
            amount_minor: 0,
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::PaymentReceive {
            account_id: "ga1".to_owned(),
            amount_minor: 100,
            method: "card".to_owned(),
            reference: "x".to_owned(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::PaymentReceive {
            account_id: "ga1".to_owned(),
            amount_minor: 100,
            method: "transfer".to_owned(),
            reference: "  ".to_owned(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::PaymentReceive {
            account_id: "ga1".to_owned(),
            amount_minor: 100,
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: String::new(),
        },
        SectionAction::PaymentApplyDeposit {
            account_id: "ga1".to_owned(),
            amount_minor: 100,
            reason: " ".to_owned(),
        },
        SectionAction::RefundRequest {
            account_id: "ga1".to_owned(),
            amount_minor: 100,
            pocket: "other".to_owned(),
            reason: "x".to_owned(),
        },
        SectionAction::RefundRequest {
            account_id: "ga1".to_owned(),
            amount_minor: -5,
            pocket: "advance".to_owned(),
            reason: "x".to_owned(),
        },
    ];
    for action in bad_cases {
        let built = build_section_command("prop1", 1, Some(1), &intent(action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    detail_body_text: String,
    post_status: u16,
    post_body_text: String,
}

impl RouteRec {
    fn new(detail_body_text: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            detail_body_text: detail_body_text.to_owned(),
            post_status: 200,
            post_body_text: r#"{"data":{"ok":true},"context":{}}"#.to_owned(),
        }
    }

    fn rejecting(detail_body_text: &str, post_status: u16, post_body_text: &str) -> Self {
        Self {
            post_status,
            post_body_text: post_body_text.to_owned(),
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
        Ok(TransportResponse {
            status: self.post_status,
            body: self.post_body_text.clone(),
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
fn http_payment_actions_use_account_detail_facts() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent(payment_receive()))).expect("payment");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"payment.receive""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""amount":250050"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""method":"transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reference":"bank-ref-1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let refund = intent(SectionAction::RefundRequest {
        account_id: "ga1".to_owned(),
        amount_minor: 30_000,
        pocket: "deposit".to_owned(),
        reason: "Guest left early".to_owned(),
    });
    run(port.section_action(&refund)).expect("refund");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"refund.request""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""pocket":"deposit""#), "{}", calls[1].0);
}

#[test]
fn http_payment_validation_posts_nothing() {
    let rec = RouteRec::new(&account_detail_body());
    let port = http(rec.clone());
    let bad = intent(SectionAction::PaymentReceive {
        account_id: "ga1".to_owned(),
        amount_minor: 100,
        method: "edc".to_owned(),
        reference: String::new(),
        shift_id: "sh1".to_owned(),
    });
    let err = run(port.section_action(&bad)).expect_err("must reject");
    assert!(matches!(err, PmsError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_payment_missing_version_posts_nothing() {
    for body in [
        account_detail_body().replace(r#""version":3"#, r#""version":0"#),
        account_detail_body().replace(r#""version":1,"config""#, r#""version":0,"config""#),
    ] {
        let rec = RouteRec::new(&body);
        let port = http(rec.clone());
        let err = run(port.section_action(&intent(payment_receive()))).expect_err("must reject");
        assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0].0, "GET");
    }
}

#[test]
fn http_payment_server_conflict_posts_once_only() {
    let rec = RouteRec::rejecting(
        &account_detail_body(),
        409,
        r#"{"error":{"code":"VERSION_CONFLICT","message":"stale expectedVersion"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(payment_receive()))).expect_err("must reject");
    assert!(matches!(err, PmsError::Conflict(_)), "{err:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(
        calls[1].0.contains(r#""operation":"payment.receive""#),
        "{}",
        calls[1].0
    );
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
}

#[test]
fn http_payment_denied_role_posts_once_only() {
    let rec = RouteRec::rejecting(
        &account_detail_body(),
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"pms.cashier required"}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(payment_receive()))).expect_err("must reject");
    assert!(matches!(err, PmsError::Forbidden), "{err:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].0.starts_with("POST"), "{}", calls[1].0);
    assert!(
        calls[1].0.contains(r#""operation":"payment.receive""#),
        "{}",
        calls[1].0
    );
}

fn shift(id: &str, user_id: &str, date: &str, state: &str) -> Shift {
    Shift {
        id: id.to_owned(),
        name: format!("Shift {id}"),
        user_id: user_id.to_owned(),
        date: date.to_owned(),
        state: state.to_owned(),
        opening_minor: 0,
        cash_minor: 0,
        counted_minor: 0,
        variance_minor: 0,
        handover: String::new(),
        reviewed_by: String::new(),
    }
}

#[test]
fn own_open_shifts_keep_only_mine_open_today() {
    let page = CashierPage {
        items: vec![
            shift("sh1", "u1", "2026-01-01", "open"),
            shift("sh2", "u2", "2026-01-01", "open"),
            shift("sh3", "u1", "2026-01-01", "closed"),
            shift("sh4", "u1", "2025-12-31", "open"),
        ],
        next_cursor: None,
        permissions: vec!["pms.cashier".to_owned()],
        user_id: "u1".to_owned(),
        business_date: "2026-01-01".to_owned(),
        property_state: "open".to_owned(),
        currency: "THB".to_owned(),
        staff: Vec::new(),
    };
    let kept = own_open_shifts(&page);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, "sh1");
}

struct RenderPort {
    permissions: Vec<String>,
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
                items: vec![shift("sh1", "u1", "2026-01-01", "open")],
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
                items: vec![account("open", Some(1500), Some(500), Some(200))],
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
            account: account("open", Some(1500), Some(500), Some(200)),
            entries: Vec::new(),
        });
        Box::pin(async move { Ok(found) })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        let permissions = self.permissions.clone();
        Box::pin(async move {
            Ok(TransferPage {
                items: Vec::new(),
                bank_evidence: Vec::new(),
                permissions,
                user_id: "u1".to_owned(),
                business_date: "2026-01-01".to_owned(),
                property_state: "open".to_owned(),
                currency: "THB".to_owned(),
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
fn rendered_guest_accounts_rows_load_with_cashier_shifts() {
    let text = guest_accounts_text(vec!["pms.cashier".to_owned()]);
    assert!(text.contains("Ada bill"), "{text}");
    assert!(text.contains("Guest accounts"), "{text}");
    let denied = guest_accounts_text(vec!["pms.frontdesk".to_owned()]);
    assert!(denied.contains("Guest accounts"), "{denied}");
}
