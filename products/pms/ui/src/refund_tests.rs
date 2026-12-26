use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    GuestAccount, HttpPmsPort, PmsError, PmsPort, Refund, SectionAction, SectionIntent, Shift,
    build_section_command, can_refund_decide, can_refund_pay,
};
use crate::screens::{refund_row, refund_state_label, refunds_for_account};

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

fn account(state: &str, advance: Option<i64>, deposit: Option<i64>) -> GuestAccount {
    GuestAccount {
        id: "ga1".to_owned(),
        name: "Ada bill".to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: state.to_owned(),
        due_minor: Some(1500),
        advance_minor: advance,
        deposit_minor: deposit,
        currency: "THB".to_owned(),
    }
}

fn refund(state: &str, pocket: &str, amount_minor: i64, requested_by: &str) -> Refund {
    Refund {
        id: "rf1".to_owned(),
        guest_account_id: "ga1".to_owned(),
        amount_minor,
        pocket: pocket.to_owned(),
        reason: "Guest left early".to_owned(),
        state: state.to_owned(),
        requested_by: requested_by.to_owned(),
        approved_by: String::new(),
    }
}

fn shift(cash_minor: i64) -> Shift {
    Shift {
        id: "sh1".to_owned(),
        name: "Morning".to_owned(),
        user_id: "u1".to_owned(),
        date: "2026-01-01".to_owned(),
        state: "open".to_owned(),
        opening_minor: 0,
        cash_minor,
        counted_minor: 0,
        variance_minor: 0,
        handover: String::new(),
        reviewed_by: String::new(),
    }
}

fn intent(action: SectionAction) -> SectionIntent {
    let target_id = action.target_id().unwrap_or_default().to_owned();
    SectionIntent {
        target_id,
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn refund_gates_match_server() {
    let approve = vec!["pms.approve".to_owned()];
    let cashier = vec!["pms.cashier".to_owned()];
    let held = account("open", Some(500), Some(200));
    let requested = refund("requested", "advance", 300, "u2");
    assert!(can_refund_decide(&requested, &approve, "u1"));
    assert!(!can_refund_decide(&requested, &approve, "u2"));
    assert!(!can_refund_decide(&requested, &approve, ""));
    assert!(!can_refund_decide(&requested, &cashier, "u1"));
    assert!(!can_refund_decide(&requested, &[], "u1"));
    assert!(!can_refund_decide(&refund("approved", "advance", 300, "u2"), &approve, "u1"));
    assert!(!can_refund_decide(&refund("paid", "advance", 300, "u2"), &approve, "u1"));
    let approved = refund("approved", "advance", 300, "u2");
    let rich = shift(10_000);
    assert!(can_refund_pay(&approved, &held, &cashier, "cash", Some(&rich)));
    assert!(can_refund_pay(&approved, &held, &cashier, "transfer", Some(&rich)));
    assert!(!can_refund_pay(&approved, &held, &cashier, "cash", Some(&shift(299))));
    assert!(can_refund_pay(&approved, &held, &cashier, "edc", Some(&shift(0))));
    assert!(!can_refund_pay(&approved, &held, &approve, "cash", Some(&rich)));
    assert!(!can_refund_pay(&requested, &held, &cashier, "cash", Some(&rich)));
    assert!(!can_refund_pay(&approved, &held, &cashier, "cash", None));
    assert!(!can_refund_pay(&approved, &held, &cashier, "card", Some(&rich)));
    assert!(!can_refund_pay(&approved, &account("closed", Some(500), Some(200)), &cashier, "cash", Some(&rich)));
    let too_big = refund("approved", "deposit", 201, "u2");
    assert!(!can_refund_pay(&too_big, &held, &cashier, "transfer", Some(&rich)));
    let mut other = refund("approved", "advance", 300, "u2");
    other.guest_account_id = "ga2".to_owned();
    assert!(!can_refund_pay(&other, &held, &cashier, "cash", Some(&rich)));
    assert!(!can_refund_pay(&approved, &account("open", None, None), &cashier, "cash", Some(&rich)));
}

#[test]
fn build_refund_commands_envelope_and_validation_hold() {
    let approved = build_section_command(
        "prop1",
        1,
        Some(2),
        &intent(SectionAction::RefundApprove {
            refund_id: "rf1".to_owned(),
        }),
    )
    .expect("approve command");
    assert_eq!(approved["operation"], "refund.approve");
    assert_eq!(approved["propertyId"], "prop1");
    assert_eq!(approved["expectedVersion"], 1);
    assert_eq!(approved["input"], serde_json::json!({"id": "rf1"}));
    let rejected = build_section_command(
        "prop1",
        1,
        Some(2),
        &intent(SectionAction::RefundReject {
            refund_id: "rf1".to_owned(),
        }),
    )
    .expect("reject command");
    assert_eq!(rejected["operation"], "refund.reject");
    assert_eq!(rejected["input"], serde_json::json!({"id": "rf1"}));
    let paid = build_section_command(
        "prop1",
        1,
        Some(2),
        &intent(SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "transfer".to_owned(),
            reference: "bank-ref-9".to_owned(),
            shift_id: "sh1".to_owned(),
        }),
    )
    .expect("pay command");
    assert_eq!(paid["operation"], "refund.pay");
    assert_eq!(paid["input"]["id"], "rf1");
    assert_eq!(paid["input"]["method"], "transfer");
    assert_eq!(paid["input"]["reference"], "bank-ref-9");
    assert_eq!(paid["input"]["shiftId"], "sh1");
    let cash = build_section_command(
        "prop1",
        1,
        Some(2),
        &intent(SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: "sh1".to_owned(),
        }),
    )
    .expect("cash pay command");
    assert_eq!(cash["input"]["reference"], "");
    assert_eq!(
        SectionAction::RefundApprove {
            refund_id: "rf1".to_owned()
        }
        .target_kind(),
        Some("refund")
    );
    assert_eq!(
        SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: "sh1".to_owned(),
        }
        .operation(),
        "refund.pay"
    );
    let bad_cases = [
        SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "card".to_owned(),
            reference: "x".to_owned(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "transfer".to_owned(),
            reference: "  ".to_owned(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: String::new(),
        },
    ];
    for action in bad_cases {
        let built = build_section_command("prop1", 1, Some(2), &intent(action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
    let mismatched = SectionIntent {
        target_id: "rf9".to_owned(),
        action: SectionAction::RefundApprove {
            refund_id: "rf1".to_owned(),
        },
        key: "key-12345678".to_owned(),
    };
    let built = build_section_command("prop1", 1, Some(2), &mismatched);
    assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
}

#[test]
fn refund_helpers_filter_and_label() {
    let list = vec![
        refund("requested", "advance", 300, "u2"),
        refund("approved", "deposit", 200, "u2"),
        refund("paid", "advance", 100, "u2"),
        refund("rejected", "advance", 50, "u2"),
    ];
    let mine = refunds_for_account(&list, "ga1");
    assert_eq!(mine.len(), 4);
    assert!(refunds_for_account(&list, "ga9").is_empty());
    assert_eq!(refund_state_label("requested"), "Requested");
    assert_eq!(refund_state_label("approved"), "Approved");
    assert_eq!(refund_state_label("rejected"), "Rejected");
    assert_eq!(refund_state_label("paid"), "Paid");
    assert_eq!(refund_state_label("queued"), "queued");
    let row = refund_row(&list[0], "THB");
    assert_eq!(row.id, "rf1");
    assert_eq!(row.title, "advance refund");
    assert!(row.sub.contains("Requested"), "{}", row.sub);
    assert!(row.sub.contains("Guest left early"), "{}", row.sub);
    assert!(row.amount.contains("3"), "{}", row.amount);
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    body_text: String,
    status: u16,
    post_status: u16,
    post_body: String,
}

impl RouteRec {
    fn new(body_text: &str) -> Self {
        Self::new_status(body_text, 200)
    }

    fn new_status(body_text: &str, status: u16) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            body_text: body_text.to_owned(),
            status,
            post_status: 200,
            post_body: r#"{"data":{"ok":true},"context":{}}"#.to_owned(),
        }
    }

    fn new_post_status(body_text: &str, post_status: u16, post_body: &str) -> Self {
        Self {
            post_status,
            post_body: post_body.to_owned(),
            ..Self::new(body_text)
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
            status: self.status,
            body: self.body_text.clone(),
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
            body: self.post_body.clone(),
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

fn refund_detail_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":500,"deposit":200}},{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga1","amount":300,"pocket":"advance","reason":"Guest left early","state":"requested","requestedBy":"u2","approvedBy":""}},{"id":"rf2","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga2","amount":100,"pocket":"deposit","reason":"Other bill","state":"approved","requestedBy":"u2","approvedBy":"u3"}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","pms.approve"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_refund_actions_use_refund_detail_facts() {
    let rec = RouteRec::new(&refund_detail_body());
    let port = http(rec.clone());
    let approve = intent(SectionAction::RefundApprove {
        refund_id: "rf1".to_owned(),
    });
    let data = run(port.section_action(&approve)).expect("approve");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"refund.approve""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"rf1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let rec = RouteRec::new(&refund_detail_body());
    let port = http(rec.clone());
    let pay = intent(SectionAction::RefundPay {
        refund_id: "rf1".to_owned(),
        method: "cash".to_owned(),
        reference: String::new(),
        shift_id: "sh1".to_owned(),
    });
    run(port.section_action(&pay)).expect("pay");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"refund.pay""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""method":"cash""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
}

#[test]
fn http_list_refunds_reads_snapshot_rows() {
    let rec = RouteRec::new(&refund_detail_body());
    let port = http(rec.clone());
    let list = run(port.list_refunds()).expect("refund read");
    assert_eq!(list.len(), 2);
    let found = &list[0];
    assert_eq!(found.id, "rf1");
    assert_eq!(found.guest_account_id, "ga1");
    assert_eq!(found.amount_minor, 300);
    assert_eq!(found.pocket, "advance");
    assert_eq!(found.state, "requested");
    assert_eq!(found.requested_by, "u2");
    assert_eq!(found.approved_by, "");
    assert_eq!(list[1].guest_account_id, "ga2");
    let calls = rec.calls();
    assert!(calls[0].1.contains("guest-accounts"), "{}", calls[0].1);
}

#[test]
fn http_booking_refund_detail_rejects_counter_and_foreign_rows() {
    let matching = RouteRec::new(&refund_detail_body());
    let port = http(matching.clone());
    let approve = intent(SectionAction::RefundApprove {
        refund_id: "rf1".to_owned(),
    });
    run(port.section_action(&approve)).expect("matching approve");
    let calls = matching.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"refund.approve""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"rf1""#), "{}", calls[1].0);
    let counter = refund_detail_body()
        .replace("\"id\":\"rf1\"", "\"id\":\"rf-counter\"")
        .replace(
            "\"guestAccountId\":\"ga1\",\"amount\":300",
            "\"guestAccountId\":\"ga-counter\",\"amount\":300",
        );
    assert!(counter.contains("rf-counter") && counter.contains("ga-counter"));
    let foreign = refund_detail_body().replace(
        r#"{"id":"rf1","kind":"refund","version":2,"updatedAt":100,"data":{"guestAccountId":"ga1","amount":300,"pocket":"advance","reason":"Guest left early","state":"requested","requestedBy":"u2","approvedBy":""}}"#,
        r#"{"id":"rf1","kind":"reservation","version":2,"updatedAt":100,"data":{"guestId":"g9","state":"confirmed"}}"#,
    );
    assert!(foreign.contains("\"kind\":\"reservation\""));
    for body in [counter, foreign] {
        let rec = RouteRec::new(&body);
        let port = http(rec.clone());
        let approve = intent(SectionAction::RefundApprove {
            refund_id: "rf1".to_owned(),
        });
        let err = run(port.section_action(&approve)).expect_err("mismatched detail must deny");
        assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    }
}

#[test]
fn http_booking_refund_detail_denied_never_posts() {
    let actions = [
        intent(SectionAction::RefundApprove {
            refund_id: "rf1".to_owned(),
        }),
        intent(SectionAction::RefundPay {
            refund_id: "rf1".to_owned(),
            method: "cash".to_owned(),
            reference: String::new(),
            shift_id: "sh1".to_owned(),
        }),
    ];
    for action in actions {
        let rec = RouteRec::new_status(
            r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
            403,
        );
        let port = http(rec.clone());
        let err = run(port.section_action(&action)).expect_err("denied detail must deny");
        assert!(matches!(err, PmsError::Forbidden), "{err:?}");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    }
}

#[test]
fn http_refund_post_rejections_send_one_mutation_only() {
    let stale = RouteRec::new_post_status(
        &refund_detail_body(),
        409,
        r#"{"error":{"code":"PMS_STALE_VERSION","message":"stale hotel version"}}"#,
    );
    let port = http(stale.clone());
    let approve = intent(SectionAction::RefundApprove {
        refund_id: "rf1".to_owned(),
    });
    let err = run(port.section_action(&approve)).expect_err("stale approve must deny");
    assert!(
        matches!(&err, PmsError::Conflict(message) if message.contains("PMS_STALE_VERSION")),
        "{err:?}"
    );
    let calls = stale.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"refund.approve""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"rf1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    assert_eq!(
        calls.iter().filter(|call| call.0.starts_with("POST")).count(),
        1,
        "{calls:?}"
    );
    let denied = RouteRec::new_post_status(
        &refund_detail_body(),
        403,
        r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#,
    );
    let port = http(denied.clone());
    let pay = intent(SectionAction::RefundPay {
        refund_id: "rf1".to_owned(),
        method: "cash".to_owned(),
        reference: String::new(),
        shift_id: "sh1".to_owned(),
    });
    let err = run(port.section_action(&pay)).expect_err("denied pay must deny");
    assert!(matches!(err, PmsError::Forbidden), "{err:?}");
    let calls = denied.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0].0, "GET");
    assert!(calls[0].1.contains("view=detail&id=rf1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"refund.pay""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""method":"cash""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert_eq!(
        calls.iter().filter(|call| call.0.starts_with("POST")).count(),
        1,
        "{calls:?}"
    );
}
