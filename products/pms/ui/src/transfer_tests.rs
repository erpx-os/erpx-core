use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    BankEvidence, GuestAccount, HttpPmsPort, PmsError, PmsPort, SectionAction, SectionIntent,
    Shift, TransferPage, TransferRequest, build_section_command, can_transfer_cancel,
    can_transfer_request, can_transfer_verify,
};
use crate::screens::{
    matching_evidence, pending_transfers, transfer_request_terms, transfer_row,
    transfer_state_label, transfers_for_account,
};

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

fn account(state: &str) -> GuestAccount {
    GuestAccount {
        id: "ga1".to_owned(),
        name: "Ada bill".to_owned(),
        guest_id: "g1".to_owned(),
        reservation_id: "res1".to_owned(),
        state: state.to_owned(),
        due_minor: Some(1500),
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

fn transfer(state: &str, kind: &str, recorded_by: &str, amount_minor: i64) -> TransferRequest {
    TransferRequest {
        id: "tr1".to_owned(),
        guest_account_id: "ga1".to_owned(),
        shift_id: "sh1".to_owned(),
        kind: kind.to_owned(),
        business_date: "2026-01-01".to_owned(),
        currency: "THB".to_owned(),
        amount_minor,
        reference: "bank-ref-9".to_owned(),
        state: state.to_owned(),
        version: 1,
        recorded_by: recorded_by.to_owned(),
    }
}

fn evidence(amount_minor: i64, external_id: &str, date: &str) -> BankEvidence {
    BankEvidence {
        id: "bank1".to_owned(),
        transaction_date: date.to_owned(),
        external_id: external_id.to_owned(),
        amount_minor,
        currency: "THB".to_owned(),
        version: 4,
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
fn transfer_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let cashier_approve = vec!["pms.cashier".to_owned(), "pms.approve".to_owned()];
    let approve = vec!["pms.approve".to_owned()];
    let finance = vec!["finance.approve".to_owned()];
    let open = account("open");
    let shift = open_shift("open");
    assert!(can_transfer_request(&cashier, "open", &open, Some(&shift)));
    assert!(!can_transfer_request(&cashier, "setup", &open, Some(&shift)));
    assert!(!can_transfer_request(&cashier, "open", &account("closed"), Some(&shift)));
    assert!(!can_transfer_request(&cashier, "open", &open, None));
    assert!(!can_transfer_request(&cashier, "open", &open, Some(&open_shift("closed"))));
    assert!(!can_transfer_request(&finance, "open", &open, Some(&shift)));
    assert!(!can_transfer_request(&[], "open", &open, Some(&shift)));
    let pending = transfer("pending", "receipt", "u2", 2500);
    assert!(can_transfer_cancel(&pending, &cashier, "u2"));
    assert!(can_transfer_cancel(&pending, &cashier_approve, "u1"));
    assert!(!can_transfer_cancel(&pending, &cashier, "u1"));
    assert!(!can_transfer_cancel(&pending, &approve, "u1"));
    assert!(!can_transfer_cancel(&pending, &cashier, ""));
    assert!(!can_transfer_cancel(&transfer("verified", "receipt", "u2", 2500), &cashier, "u2"));
    assert!(!can_transfer_cancel(&transfer("cancelled", "receipt", "u2", 2500), &cashier, "u2"));
    assert!(can_transfer_verify(&pending, &finance, "open", "2026-01-01", "u1"));
    assert!(!can_transfer_verify(&pending, &finance, "open", "2026-01-01", "u2"));
    assert!(!can_transfer_verify(&pending, &finance, "open", "2026-01-02", "u1"));
    assert!(!can_transfer_verify(&pending, &finance, "setup", "2026-01-01", "u1"));
    assert!(!can_transfer_verify(&pending, &cashier_approve, "open", "2026-01-01", "u1"));
    assert!(!can_transfer_verify(&pending, &finance, "open", "2026-01-01", ""));
    assert!(!can_transfer_verify(
        &transfer("cancelled", "receipt", "u2", 2500),
        &finance,
        "open",
        "2026-01-01",
        "u1"
    ));
}

#[test]
fn build_transfer_commands_envelope_and_validation_hold() {
    let requested = build_section_command(
        "prop1",
        1,
        Some(2),
        &intent(SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 2500,
            reference: " bank-ref-9 ".to_owned(),
            kind: "deposit".to_owned(),
        }),
    )
    .expect("request command");
    assert_eq!(requested["operation"], "payment.request_transfer");
    assert_eq!(requested["propertyId"], "prop1");
    assert_eq!(requested["expectedVersion"], 1);
    assert_eq!(
        requested["input"],
        serde_json::json!({
            "guestAccountId": "ga1",
            "shiftId": "sh1",
            "amount": 2500,
            "reference": "bank-ref-9",
            "kind": "deposit",
        })
    );
    let cancelled = build_section_command(
        "prop1",
        1,
        None,
        &intent(SectionAction::PaymentTransferCancel {
            transfer_id: "tr1".to_owned(),
            expected_version: 3,
        }),
    )
    .expect("cancel command");
    assert_eq!(cancelled["operation"], "payment.cancel_transfer");
    assert_eq!(
        cancelled["input"],
        serde_json::json!({"id": "tr1", "expectedTransferVersion": 3})
    );
    let verified = build_section_command(
        "prop1",
        1,
        None,
        &intent(SectionAction::PaymentTransferVerify {
            transfer_id: "tr1".to_owned(),
            expected_version: 3,
            bank_transaction_id: "bank1".to_owned(),
            bank_version: 4,
        }),
    )
    .expect("verify command");
    assert_eq!(verified["operation"], "payment.verify_transfer");
    assert_eq!(
        verified["input"],
        serde_json::json!({
            "id": "tr1",
            "expectedTransferVersion": 3,
            "bankTransactionId": "bank1",
            "bankVersion": 4,
        })
    );
    assert_eq!(
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 1,
            reference: "ab".to_owned(),
            kind: "receipt".to_owned(),
        }
        .target_kind(),
        Some("guest_account")
    );
    assert_eq!(
        SectionAction::PaymentTransferCancel {
            transfer_id: "tr1".to_owned(),
            expected_version: 1,
        }
        .target_id(),
        None
    );
    assert_eq!(
        SectionAction::PaymentTransferVerify {
            transfer_id: "tr1".to_owned(),
            expected_version: 1,
            bank_transaction_id: "bank1".to_owned(),
            bank_version: 1,
        }
        .operation(),
        "payment.verify_transfer"
    );
    let long_reference = "x".repeat(151);
    let bad_cases = [
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 0,
            reference: "bank-ref-9".to_owned(),
            kind: "receipt".to_owned(),
        },
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 100_000_000_000,
            reference: "bank-ref-9".to_owned(),
            kind: "receipt".to_owned(),
        },
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: String::new(),
            amount_minor: 100,
            reference: "bank-ref-9".to_owned(),
            kind: "receipt".to_owned(),
        },
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 100,
            reference: " x ".to_owned(),
            kind: "receipt".to_owned(),
        },
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 100,
            reference: long_reference,
            kind: "receipt".to_owned(),
        },
        SectionAction::PaymentTransferRequest {
            account_id: "ga1".to_owned(),
            shift_id: "sh1".to_owned(),
            amount_minor: 100,
            reference: "bank-ref-9".to_owned(),
            kind: "card".to_owned(),
        },
        SectionAction::PaymentTransferCancel {
            transfer_id: String::new(),
            expected_version: 1,
        },
        SectionAction::PaymentTransferCancel {
            transfer_id: "tr1".to_owned(),
            expected_version: 0,
        },
        SectionAction::PaymentTransferVerify {
            transfer_id: "tr1".to_owned(),
            expected_version: 1,
            bank_transaction_id: String::new(),
            bank_version: 1,
        },
        SectionAction::PaymentTransferVerify {
            transfer_id: "tr1".to_owned(),
            expected_version: 1,
            bank_transaction_id: "bank1".to_owned(),
            bank_version: 0,
        },
    ];
    for action in bad_cases {
        let built = build_section_command("prop1", 1, None, &intent(action));
        assert!(matches!(built, Err(PmsError::Invalid(_))), "{built:?}");
    }
}

#[test]
fn transfer_helpers_filter_match_and_label() {
    let mut other_account = transfer("pending", "deposit", "u2", 900);
    other_account.id = "tr2".to_owned();
    other_account.guest_account_id = "ga2".to_owned();
    let page = TransferPage {
        items: vec![
            transfer("pending", "receipt", "u2", 2500),
            transfer("verified", "receipt", "u2", 2500),
            other_account.clone(),
        ],
        bank_evidence: Vec::new(),
        permissions: Vec::new(),
        user_id: "u1".to_owned(),
        business_date: "2026-01-01".to_owned(),
        property_state: "open".to_owned(),
        currency: "THB".to_owned(),
    };
    let pending = pending_transfers(&page);
    assert_eq!(pending.len(), 2);
    assert_eq!(transfers_for_account(&page.items, "ga1").len(), 2);
    assert_eq!(transfers_for_account(&page.items, "ga2").len(), 1);
    assert!(transfers_for_account(&page.items, "ga9").is_empty());
    assert_eq!(transfer_state_label("pending"), "Pending verification");
    assert_eq!(transfer_state_label("verified"), "Verified");
    assert_eq!(transfer_state_label("cancelled"), "Cancelled");
    assert_eq!(transfer_state_label("queued"), "queued");
    let first = transfer("pending", "receipt", "u2", 2500);
    let row = transfer_row(&first);
    assert_eq!(row.id, "tr1");
    assert_eq!(row.title, "bank transfer");
    assert!(row.sub.contains("Pending verification"), "{}", row.sub);
    assert!(row.sub.contains("bank-ref-9"), "{}", row.sub);
    assert_eq!(transfer_row(&other_account).title, "deposit transfer");
    let rows = vec![
        evidence(2500, "bank-ref-9", "2026-01-01"),
        evidence(2501, "bank-ref-9", "2026-01-01"),
        evidence(2500, "bank-ref-8", "2026-01-01"),
        evidence(2500, "bank-ref-9", "2025-12-31"),
    ];
    let mut wrong_currency = evidence(2500, "bank-ref-9", "2026-01-01");
    wrong_currency.currency = "USD".to_owned();
    let mut with_currency = rows.clone();
    with_currency.push(wrong_currency);
    let matched = matching_evidence(&first, &with_currency);
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].id, "bank1");
    assert_eq!(matched[0].version, 4);
    let terms = transfer_request_terms("25.00", " bank-ref-9 ", "sh1", "deposit")
        .expect("valid terms");
    assert_eq!(terms, (2500, "bank-ref-9".to_owned(), "deposit".to_owned()));
    assert!(transfer_request_terms("0", "bank-ref-9", "sh1", "deposit").is_err());
    assert!(transfer_request_terms("25", "x", "sh1", "deposit").is_err());
    assert!(transfer_request_terms("25", "bank-ref-9", "", "deposit").is_err());
    assert!(transfer_request_terms("25", "bank-ref-9", "sh1", "card").is_err());
    let long_reference = "x".repeat(151);
    assert!(transfer_request_terms("25", &long_reference, "sh1", "receipt").is_err());
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    get_body: String,
    post_body: String,
}

impl RouteRec {
    fn new(get_body: &str, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: get_body.to_owned(),
            post_body: post_body.to_owned(),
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
            status: 200,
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

fn transfers_body() -> String {
    r#"{"data":{"properties":[],"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":1,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"name":"Ada bill","guestId":"g1","reservationId":"res1","state":"open","due":1500,"advance":0,"deposit":0}}]},"defaultDate":"2026-01-01","permissions":["pms.cashier","finance.approve"],"userId":"u1","transferRequests":[{"id":"tr1","guest_account_id":"ga1","shift_id":"sh1","kind":"deposit","business_date":"2026-01-01","currency":"THB","amount_minor":2500,"reference":"bank-ref-9","state":"pending","version":1,"recorded_by":"u2"},{"id":"tr2","guest_account_id":"ga1","shift_id":"sh1","kind":"receipt","business_date":"2026-01-01","currency":"THB","amount_minor":900,"reference":"bank-ref-7","state":"verified","version":2,"recorded_by":"u2"}],"transferBankEvidence":[{"id":"bank1","transaction_date":"2026-01-01","external_id":"bank-ref-9","amount_minor":2500,"currency":"THB","version":4}]},"context":{}}"#.to_owned()
}

#[test]
fn http_list_transfers_reads_rows_and_evidence() {
    let rec = RouteRec::new(&transfers_body(), "{}");
    let port = http(rec.clone());
    let page = run(port.list_transfers()).expect("transfer read");
    assert_eq!(page.items.len(), 2);
    let found = &page.items[0];
    assert_eq!(found.id, "tr1");
    assert_eq!(found.guest_account_id, "ga1");
    assert_eq!(found.shift_id, "sh1");
    assert_eq!(found.kind, "deposit");
    assert_eq!(found.business_date, "2026-01-01");
    assert_eq!(found.currency, "THB");
    assert_eq!(found.amount_minor, 2500);
    assert_eq!(found.reference, "bank-ref-9");
    assert_eq!(found.state, "pending");
    assert_eq!(found.version, 1);
    assert_eq!(found.recorded_by, "u2");
    assert_eq!(page.items[1].state, "verified");
    assert_eq!(page.bank_evidence.len(), 1);
    assert_eq!(page.bank_evidence[0].id, "bank1");
    assert_eq!(page.bank_evidence[0].external_id, "bank-ref-9");
    assert_eq!(page.bank_evidence[0].version, 4);
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.business_date, "2026-01-01");
    assert_eq!(page.property_state, "open");
    assert_eq!(page.currency, "THB");
    assert_eq!(
        page.permissions,
        vec!["pms.cashier".to_owned(), "finance.approve".to_owned()]
    );
    let calls = rec.calls();
    assert!(calls[0].1.contains("guest-accounts"), "{}", calls[0].1);
    let malformed = transfers_body().replace(r#""amount_minor":2500"#, r#""amount_minor":"2500""#);
    let rec = RouteRec::new(&malformed, "{}");
    let port = http(rec);
    let read = run(port.list_transfers());
    assert!(matches!(read, Err(PmsError::Unavailable(_))), "{read:?}");
}

#[test]
fn http_transfer_actions_use_facts_and_receipts() {
    let pending_receipt =
        r#"{"data":{"id":"tr1","propertyId":"prop1","version":1,"state":"pending","transferVersion":1},"context":{}}"#;
    let rec = RouteRec::new(&transfers_body(), pending_receipt);
    let port = http(rec.clone());
    let request = intent(SectionAction::PaymentTransferRequest {
        account_id: "ga1".to_owned(),
        shift_id: "sh1".to_owned(),
        amount_minor: 2500,
        reference: "bank-ref-9".to_owned(),
        kind: "deposit".to_owned(),
    });
    let data = run(port.section_action(&request)).expect("transfer request");
    assert_eq!(data.get("state").and_then(Value::as_str), Some("pending"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("view=detail&id=ga1"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"payment.request_transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":1"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""guestAccountId":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""shiftId":"sh1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""amount":2500"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""kind":"deposit""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
    let cancelled_receipt =
        r#"{"data":{"id":"tr1","propertyId":"prop1","version":1,"state":"cancelled","transferVersion":2},"context":{}}"#;
    let rec = RouteRec::new(&transfers_body(), cancelled_receipt);
    let port = http(rec.clone());
    let cancel = intent(SectionAction::PaymentTransferCancel {
        transfer_id: "tr1".to_owned(),
        expected_version: 1,
    });
    run(port.section_action(&cancel)).expect("transfer cancel");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("guest-accounts"), "{}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"payment.cancel_transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedTransferVersion":1"#), "{}", calls[1].0);
    let verified_receipt =
        r#"{"data":{"id":"tr1","propertyId":"prop1","version":2,"state":"verified","transferVersion":2,"entryId":"e1","bankTransactionId":"bank1"},"context":{}}"#;
    let rec = RouteRec::new(&transfers_body(), verified_receipt);
    let port = http(rec.clone());
    let verify = intent(SectionAction::PaymentTransferVerify {
        transfer_id: "tr1".to_owned(),
        expected_version: 1,
        bank_transaction_id: "bank1".to_owned(),
        bank_version: 4,
    });
    run(port.section_action(&verify)).expect("transfer verify");
    let calls = rec.calls();
    assert!(calls[1].0.contains(r#""operation":"payment.verify_transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""bankTransactionId":"bank1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""bankVersion":4"#), "{}", calls[1].0);
    let stale_receipt =
        r#"{"data":{"id":"tr1","propertyId":"prop1","version":2,"state":"verified","transferVersion":1,"entryId":"e1","bankTransactionId":"bank1"},"context":{}}"#;
    let rec = RouteRec::new(&transfers_body(), stale_receipt);
    let port = http(rec.clone());
    let stale = run(port.section_action(&verify));
    assert!(matches!(stale, Err(PmsError::Conflict(_))), "{stale:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(calls[1].0.contains(r#""operation":"payment.verify_transfer""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedTransferVersion":1"#), "{}", calls[1].0);
    let retry = run(port.section_action(&verify));
    assert!(matches!(retry, Err(PmsError::Conflict(_))), "{retry:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls.iter().filter(|call| call.0.starts_with("POST")).count(), 1);
}

#[test]
fn default_port_rejects_transfers() {
    struct Bare;
    impl PmsPort for Bare {
        fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, crate::port::RoomPage> {
            Box::pin(async move { Err(PmsError::Unavailable("unused".to_owned())) })
        }
        fn get_room<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<crate::port::Room>> {
            Box::pin(async move { Ok(None) })
        }
        fn list_stays<'a>(&'a self, _cursor: Option<&'a str>) -> crate::port::Fut<'a, crate::port::StayPage> {
            Box::pin(async move { Err(PmsError::Unavailable("unused".to_owned())) })
        }
        fn get_stay<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<crate::port::Stay>> {
            Box::pin(async move { Ok(None) })
        }
    }
    let read = run(Bare.list_transfers());
    assert!(matches!(read, Err(PmsError::Invalid(_))));
}
