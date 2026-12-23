use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    GuestAccount, HttpPmsPort, PmsError, PmsPort, SectionAction, SectionIntent, Shift,
    build_section_command, can_ota_settle,
};
use crate::screens::{next_section_intent, ota_settle_terms, retryable};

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

fn account(state: &str, due_minor: Option<i64>) -> GuestAccount {
    GuestAccount {
        id: "ga1".to_owned(),
        name: "Company bill".to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: state.to_owned(),
        due_minor,
        advance_minor: Some(0),
        deposit_minor: Some(0),
        currency: "THB".to_owned(),
    }
}

fn open_shift(state: &str) -> Shift {
    Shift {
        id: "sh1".to_owned(),
        name: "Morning".to_owned(),
        user_id: "u1".to_owned(),
        date: "2026-01-01".to_owned(),
        state: state.to_owned(),
        opening_minor: 0,
        cash_minor: 0,
        counted_minor: 0,
        variance_minor: 0,
        handover: String::new(),
        reviewed_by: String::new(),
    }
}

fn settle(gross_minor: i64, commission_minor: i64, fees_minor: i64) -> SectionAction {
    SectionAction::OtaSettle {
        account_id: "ga1".to_owned(),
        gross_minor,
        commission_minor,
        fees_minor,
        reference: " ota-remit-42 ".to_owned(),
        shift_id: "sh1".to_owned(),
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
fn ota_settle_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let frontdesk = vec!["pms.frontdesk".to_owned()];
    let credit = account("credit", Some(150_000));
    let shift = open_shift("open");
    assert!(can_ota_settle(&cashier, "open", &credit, Some(&shift)));
    assert!(!can_ota_settle(&frontdesk, "open", &credit, Some(&shift)));
    assert!(!can_ota_settle(&[], "open", &credit, Some(&shift)));
    assert!(!can_ota_settle(&cashier, "setup", &credit, Some(&shift)));
    assert!(!can_ota_settle(&cashier, "closing", &credit, Some(&shift)));
    assert!(!can_ota_settle(&cashier, "open", &account("open", Some(150_000)), Some(&shift)));
    assert!(!can_ota_settle(&cashier, "open", &account("closed", Some(150_000)), Some(&shift)));
    assert!(!can_ota_settle(&cashier, "open", &account("credit", Some(0)), Some(&shift)));
    assert!(!can_ota_settle(&cashier, "open", &account("credit", None), Some(&shift)));
    assert!(!can_ota_settle(&cashier, "open", &credit, None));
    assert!(!can_ota_settle(&cashier, "open", &credit, Some(&open_shift("closed"))));
}

#[test]
fn build_ota_settle_command_envelope_and_validation_hold() {
    let built = build_section_command("prop1", 1, Some(3), &intent(settle(150_000, 22_500, 1_500)))
        .expect("settlement command");
    assert_eq!(built["operation"], "ota.settle");
    assert_eq!(built["propertyId"], "prop1");
    assert_eq!(built["expectedVersion"], 1);
    assert_eq!(
        built["input"],
        serde_json::json!({
            "guestAccountId": "ga1",
            "gross": 150000,
            "commission": 22500,
            "fees": 1500,
            "reference": "ota-remit-42",
            "shiftId": "sh1",
        })
    );
    assert_eq!(settle(1, 0, 0).operation(), "ota.settle");
    assert_eq!(settle(1, 0, 0).target_id(), Some("ga1"));
    assert_eq!(settle(1, 0, 0).target_kind(), Some("guest_account"));
    let long_reference = "x".repeat(2001);
    let bad_cases = [
        settle(0, 0, 0),
        settle(100_000_000_000, 0, 0),
        settle(1000, -1, 0),
        settle(1000, 0, -1),
        settle(1000, 100_000_000_000, 0),
        settle(1000, 600, 400),
        settle(1000, 600, 500),
        SectionAction::OtaSettle {
            account_id: "ga1".to_owned(),
            gross_minor: 1000,
            commission_minor: 0,
            fees_minor: 0,
            reference: "ota-remit-42".to_owned(),
            shift_id: String::new(),
        },
        SectionAction::OtaSettle {
            account_id: "ga1".to_owned(),
            gross_minor: 1000,
            commission_minor: 0,
            fees_minor: 0,
            reference: "  ".to_owned(),
            shift_id: "sh1".to_owned(),
        },
        SectionAction::OtaSettle {
            account_id: "ga1".to_owned(),
            gross_minor: 1000,
            commission_minor: 0,
            fees_minor: 0,
            reference: long_reference,
            shift_id: "sh1".to_owned(),
        },
    ];
    for action in bad_cases {
        let built = build_section_command("prop1", 1, None, &intent(action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
    let mut wrong_target = intent(settle(1000, 0, 0));
    wrong_target.target_id = "ga9".to_owned();
    let built = build_section_command("prop1", 1, None, &wrong_target);
    assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
}

#[test]
fn ota_settle_terms_parse_and_reject() {
    let credit = account("credit", Some(150_000));
    let terms = ota_settle_terms(&credit, "1500.00", "225", "", " ota-remit-42 ", "sh1")
        .expect("valid terms");
    assert_eq!(terms, (150_000, 22_500, 0, "ota-remit-42".to_owned()));
    let terms = ota_settle_terms(&credit, "100", "", "2.50", "ref", "sh1").expect("kept defaults");
    assert_eq!(terms, (10_000, 0, 250, "ref".to_owned()));
    assert!(ota_settle_terms(&credit, "0", "", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "abc", "", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "1500.01", "", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&account("credit", None), "10", "", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&account("credit", Some(0)), "10", "", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "100", "-1", "", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "100", "", "x", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "100", "60", "40", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "100", "60", "50", "ref", "sh1").is_err());
    assert!(ota_settle_terms(&credit, "100", "", "", "ref", " ").is_err());
    assert!(ota_settle_terms(&credit, "100", "", "", "  ", "sh1").is_err());
    let long_reference = "x".repeat(2001);
    assert!(ota_settle_terms(&credit, "100", "", "", &long_reference, "sh1").is_err());
}

#[test]
fn ota_settle_intent_reuse_holds_same_key() {
    let first = intent(settle(150_000, 22_500, 1_500));
    let held = next_section_intent(Some(first.clone()), "ga1", settle(150_000, 22_500, 1_500), true)
        .expect("held intent");
    assert_eq!(held.key, first.key);
    assert!(next_section_intent(Some(first.clone()), "ga1", settle(149_000, 22_500, 1_500), true).is_none());
    let changed = next_section_intent(Some(first.clone()), "ga1", settle(149_000, 22_500, 1_500), false)
        .expect("fresh intent");
    assert_ne!(changed.key, first.key);
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    get_body: String,
    get_status: u16,
    post_body: String,
    post_status: u16,
}

impl RouteRec {
    fn new(get_body: &str, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: get_body.to_owned(),
            get_status: 200,
            post_body: post_body.to_owned(),
            post_status: 200,
        }
    }

    fn denied(get_body: &str) -> Self {
        Self {
            post_status: 403,
            ..Self::new(get_body, r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#)
        }
    }

    fn denied_read() -> Self {
        Self {
            get_status: 403,
            ..Self::new(r#"{"error":{"code":"PMS_FORBIDDEN","message":"denied"}}"#, "{}")
        }
    }

    fn stale(get_body: &str) -> Self {
        Self {
            post_status: 409,
            ..Self::new(
                get_body,
                r#"{"error":{"code":"PMS_VERSION_CONFLICT","message":"Hotel data changed. Load the latest version and review again."}}"#,
            )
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
            status: self.get_status,
            body: self.get_body.clone(),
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

fn settlement_detail_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Company bill","guestId":"g1","reservationId":"res1","state":"credit","due":150000,"advance":0,"deposit":0}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_ota_settle_posts_facts_and_key() {
    let receipt = r#"{"data":{"id":"e9","propertyId":"prop1","version":2},"context":{}}"#;
    let rec = RouteRec::new(&settlement_detail_body(), receipt);
    let port = http(rec.clone());
    let data = run(port.section_action(&intent(settle(150_000, 22_500, 1_500))))
        .expect("ota settlement post");
    assert_eq!(data.get("id").and_then(Value::as_str), Some("e9"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"ota.settle""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""gross":150000"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""commission":22500"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""fees":1500"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""reference":"ota-remit-42""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));

    let rec = RouteRec::denied(&settlement_detail_body());
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(settle(150_000, 22_500, 1_500))))
        .expect_err("must deny");
    assert_eq!(err, PmsError::Forbidden);
    assert!(!retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].0.contains(r#""operation":"ota.settle""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));

    let rec = RouteRec::new(&settlement_detail_body(), "{}");
    let port = http(rec.clone());
    let want = intent(settle(150_000, 22_500, 1_500));
    let err = run(port.section_action(&want)).expect_err("acked bad receipt must settle");
    assert!(
        matches!(&err, PmsError::Conflict(m) if m.contains("nothing was resent")),
        "{err:?}"
    );
    let retry = run(port.section_action(&want)).expect_err("acked retry must not resend");
    assert!(
        matches!(&retry, PmsError::Conflict(m) if m.contains("nothing was resent")),
        "{retry:?}"
    );
    assert_eq!(rec.calls().len(), 2);

    let rec = RouteRec::new(&settlement_detail_body(), receipt);
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(settle(0, 0, 0)))).expect_err("validation holds");
    assert!(matches!(err, PmsError::Invalid(_)), "{err:?}");
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_ota_settle_stale_version_conflicts_once() {
    let rec = RouteRec::stale(&settlement_detail_body());
    let port = http(rec.clone());
    let err = run(port.section_action(&intent(settle(150_000, 22_500, 1_500))))
        .expect_err("stale version must conflict");
    assert!(
        matches!(&err, PmsError::Conflict(m) if m.contains("PMS_VERSION_CONFLICT")),
        "{err:?}"
    );
    assert!(!retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"ota.settle""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_ota_settle_denied_detail_never_posts() {
    let rec = RouteRec::denied_read();
    let port = http(rec.clone());
    let want = intent(settle(150_000, 22_500, 1_500));
    let err = run(port.section_action(&want)).expect_err("denied detail must deny");
    assert_eq!(err, PmsError::Forbidden);
    assert!(!retryable(&err));
    let err = run(port.section_action(&want)).expect_err("retry must still deny");
    assert_eq!(err, PmsError::Forbidden);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls.iter().all(|call| call.0 == "GET"), "{calls:?}");
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
}
