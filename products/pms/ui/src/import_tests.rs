use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::{Value, json};

use crate::port::{
    BookingReadiness, Fut, HttpPmsPort, ImportAction, ImportBatch, ImportCounts, ImportIntent,
    ImportReport, ImportReportError, ImportTotals, PmsError, PmsPort, PropertySettings,
    PropertySummary, Room, RoomPage, SettingsPage, Stay, StayPage, ACCOUNT_KEYS,
    build_import_body, can_import_approve, can_import_prepare, import_apply_receipt,
    import_decision_receipt, import_definition_totals, import_preview_receipt,
    validate_import_definition,
};
use crate::screens::{
    Import, batch_row, can_apply_batch, can_approve_batch, import_counts_line,
    import_state_label, import_template, import_totals_line, money,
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

fn definition() -> Value {
    json!({
        "propertyId": "prop1",
        "expectedVersion": 7,
        "cutoverDate": "2026-06-10",
        "source": "legacy-cutover",
        "currency": "THB",
        "roomTypes": [{"key": "deluxe", "name": "Deluxe", "capacity": 2}],
        "rooms": [{"key": "room-101", "number": "101", "typeKey": "deluxe"}],
        "rates": [{
            "key": "flex",
            "name": "Flex",
            "typeKey": "deluxe",
            "from": "2026-06-10",
            "to": "2026-12-31",
            "priceMinor": 250000
        }],
        "guests": [{"key": "guest-ada", "name": "Ada"}],
        "reservations": [{
            "key": "res-1",
            "guestKey": "guest-ada",
            "typeKey": "deluxe",
            "rateKey": "flex",
            "arrival": "2026-06-10",
            "departure": "2026-06-12",
            "adults": 2,
            "state": "in_house",
            "opening": {"due": 150000, "advance": 50000, "advanceTax": 3500, "deposit": 20000}
        }]
    })
}

fn report(can_approve: bool) -> ImportReport {
    ImportReport {
        errors: Vec::new(),
        counts: ImportCounts {
            room_types: 1,
            rooms: 1,
            rates: 1,
            guests: 1,
            reservations: 1,
        },
        totals: ImportTotals {
            due: 150_000,
            advance: 50_000,
            advance_tax: 3_500,
            deposit: 20_000,
        },
        can_approve,
    }
}

fn batch(state: &str, created_by: &str) -> ImportBatch {
    ImportBatch {
        id: "pms-import-0123456789abcdef0123456789abcdef01".to_owned(),
        state: state.to_owned(),
        version: 1,
        created_by: created_by.to_owned(),
        approved_by: None,
        opening_journal_id: None,
        created_at: 1_767_225_600_000,
        report: report(state == "preview"),
    }
}

fn perms(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn import_role_gates_match_server() {
    assert!(can_import_prepare(&perms(&["pms.configure", "pms.reservations"])));
    assert!(!can_import_prepare(&perms(&["pms.configure"])));
    assert!(!can_import_prepare(&perms(&["pms.reservations"])));
    assert!(!can_import_prepare(&perms(&[])));
    assert!(can_import_approve(&perms(&["pms.accounting.approve", "finance.read"])));
    assert!(!can_import_approve(&perms(&["pms.accounting.approve"])));
    assert!(!can_import_approve(&perms(&["finance.read"])));
    assert!(!can_import_approve(&perms(&["pms.accounting.prepare", "finance.read"])));
    assert!(!can_import_approve(&perms(&[])));
}

#[test]
fn import_definition_validation_holds() {
    let ok = validate_import_definition(&definition()).expect("valid definition");
    assert_eq!(ok["propertyId"], "prop1");
    let (counts, totals) = import_definition_totals(&definition()).expect("totals");
    assert_eq!(counts.rooms, 1);
    assert_eq!(counts.reservations, 1);
    assert_eq!(totals.due, 150_000);
    assert_eq!(totals.advance_tax, 3_500);
    assert_eq!(totals.deposit, 20_000);

    let mut bare = definition();
    bare["reservations"][0]["opening"] = json!({});
    let (counts, totals) = import_definition_totals(&bare).expect("bare totals");
    assert_eq!(counts.reservations, 1);
    assert_eq!(
        totals,
        ImportTotals {
            due: 0,
            advance: 0,
            advance_tax: 0,
            deposit: 0
        }
    );
}

#[test]
fn import_definition_validation_rejects() {
    let cases: Vec<Value> = vec![
        json!({"propertyId": "prop1"}),
        {
            let mut value = definition();
            value["currency"] = json!("USD");
            value
        },
        {
            let mut value = definition();
            value["expectedVersion"] = json!(0);
            value
        },
        {
            let mut value = definition();
            value["cutoverDate"] = json!("2026-02-30");
            value
        },
        {
            let mut value = definition();
            value["extra"] = json!(true);
            value
        },
        {
            let mut value = definition();
            value["roomTypes"] = json!(vec![json!({"key": "t", "name": "T", "capacity": 0})]);
            value
        },
        {
            let mut value = definition();
            value["rates"][0]["priceMinor"] = json!(0);
            value
        },
        {
            let mut value = definition();
            value["reservations"][0]["adults"] = json!(0);
            value
        },
        {
            let mut value = definition();
            value["reservations"][0]["state"] = json!("checked_out");
            value
        },
        {
            let mut value = definition();
            value["reservations"][0]["opening"]["due"] = json!(-1);
            value
        },
        {
            let mut value = definition();
            value["rooms"][0]["surprise"] = json!(1);
            value
        },
        {
            let mut value = definition();
            value["guests"] = json!(vec![json!({"key": "g", "name": "G"}); 2001]);
            value
        },
    ];
    for case in &cases {
        let err = validate_import_definition(case).expect_err("must reject");
        assert!(
            matches!(err, PmsError::Invalid(_)),
            "expected invalid for {case}: {err:?}"
        );
    }
}

fn intent(action: ImportAction) -> ImportIntent {
    ImportIntent {
        action,
        key: "key-12345678".to_owned(),
    }
}

#[test]
fn build_import_bodies_envelope_and_validation_hold() {
    let preview = build_import_body(&intent(ImportAction::Preview {
        definition: definition(),
    }))
    .expect("preview body");
    assert_eq!(preview["action"], "preview");
    assert_eq!(preview["input"]["propertyId"], "prop1");
    assert_eq!(preview["input"]["reservations"][0]["opening"]["due"], 150000);

    let approve = build_import_body(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 1,
        opening_journal_id: Some("journal-9".to_owned()),
    }))
    .expect("approve body");
    assert_eq!(approve["action"], "approve");
    assert_eq!(approve["input"]["id"], "batch1");
    assert_eq!(approve["input"]["expectedVersion"], 1);
    assert_eq!(approve["input"]["openingJournalId"], "journal-9");

    let approve_bare = build_import_body(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 1,
        opening_journal_id: None,
    }))
    .expect("approve bare body");
    assert_eq!(approve_bare["input"]["openingJournalId"], Value::Null);

    let apply = build_import_body(&intent(ImportAction::Apply {
        id: "batch1".to_owned(),
        expected_version: 2,
        property_id: "prop1".to_owned(),
        property_version: 7,
    }))
    .expect("apply body");
    assert_eq!(apply["action"], "apply");
    assert_eq!(apply["input"]["id"], "batch1");
    assert_eq!(apply["input"]["expectedVersion"], 2);
    assert!(apply["input"].get("propertyId").is_none());

    let stale = build_import_body(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 0,
        opening_journal_id: None,
    }));
    assert!(matches!(stale, Err(PmsError::Invalid(_))), "{stale:?}");

    let mut bad_key = intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 1,
        opening_journal_id: None,
    });
    bad_key.key = String::new();
    assert!(matches!(
        build_import_body(&bad_key),
        Err(PmsError::Invalid(_))
    ));
}

fn report_json(error_count: usize, can_approve: bool) -> Value {
    let errors: Vec<Value> = (0..error_count)
        .map(|index| {
            json!({
                "row": format!("reservations[{index}]"),
                "code": "PMS_IMPORT_GUEST",
                "message": "Unknown guest key"
            })
        })
        .collect();
    json!({
        "errors": errors,
        "counts": {"roomTypes": 1, "rooms": 1, "rates": 1, "guests": 1, "reservations": 1},
        "totals": {"due": 150000, "advance": 50000, "advanceTax": 3500, "deposit": 20000},
        "canApprove": can_approve
    })
}

#[test]
fn import_receipt_validation_holds() {
    let definition = definition();
    let good = json!({
        "id": "pms-import-0123456789abcdef0123456789abcdef01",
        "version": 1,
        "state": "preview",
        "report": report_json(0, true)
    });
    let parsed = import_preview_receipt(&good, &definition).expect("preview receipt");
    assert!(parsed.can_approve);
    assert_eq!(parsed.totals.due, 150_000);

    let with_errors = json!({
        "id": "pms-import-0123456789abcdef0123456789abcdef01",
        "version": 1,
        "state": "preview",
        "report": report_json(1, false)
    });
    let parsed = import_preview_receipt(&with_errors, &definition).expect("preview with errors");
    assert!(!parsed.can_approve);
    assert_eq!(parsed.errors.len(), 1);
    assert_eq!(parsed.errors[0].code, "PMS_IMPORT_GUEST");

    let lying_counts = json!({
        "id": "pms-import-0123456789abcdef0123456789abcdef01",
        "version": 1,
        "state": "preview",
        "report": {
            "errors": [],
            "counts": {"roomTypes": 9, "rooms": 1, "rates": 1, "guests": 1, "reservations": 1},
            "totals": {"due": 150000, "advance": 50000, "advanceTax": 3500, "deposit": 20000},
            "canApprove": true
        }
    });
    let err = import_preview_receipt(&lying_counts, &definition).expect_err("counts must bind");
    assert!(matches!(err, PmsError::Unavailable(_)), "{err:?}");

    let lying_approve = json!({
        "id": "pms-import-0123456789abcdef0123456789abcdef01",
        "version": 1,
        "state": "preview",
        "report": report_json(1, true)
    });
    assert!(import_preview_receipt(&lying_approve, &definition).is_err());

    let approved = json!({"id": "batch1", "version": 2, "state": "approved"});
    import_decision_receipt(&approved, "batch1", 1, "approved").expect("approve receipt");
    assert!(import_decision_receipt(&approved, "batch1", 2, "approved").is_err());
    assert!(import_decision_receipt(&approved, "batch2", 1, "approved").is_err());

    let applied = json!({
        "id": "batch1",
        "version": 3,
        "state": "applied",
        "propertyId": "prop1",
        "propertyVersion": 8
    });
    import_apply_receipt(&applied, "batch1", 2, "prop1", 7).expect("apply receipt");
    assert!(import_apply_receipt(&applied, "batch1", 2, "prop1", 6).is_err());
    assert!(import_apply_receipt(&applied, "batch1", 2, "prop2", 7).is_err());
}

#[test]
fn import_batch_helpers_and_gates_hold() {
    let approver = perms(&["pms.accounting.approve", "finance.read"]);
    let preparer = perms(&["pms.configure", "pms.reservations"]);
    let preview = batch("preview", "preparer1");
    assert!(can_approve_batch(&preview, &approver, "approver1"));
    assert!(!can_approve_batch(&preview, &approver, "preparer1"));
    assert!(!can_approve_batch(&preview, &approver, ""));
    assert!(!can_approve_batch(&preview, &perms(&["pms.accounting.approve"]), "approver1"));

    let mut blocked = batch("preview", "preparer1");
    blocked.report.errors = vec![ImportReportError {
        row: "rooms[0]".to_owned(),
        code: "PMS_IMPORT_TYPE".to_owned(),
        message: "Unknown room type key".to_owned(),
    }];
    blocked.report.can_approve = false;
    assert!(!can_approve_batch(&blocked, &approver, "approver1"));

    let approved = batch("approved", "preparer1");
    assert!(!can_approve_batch(&approved, &approver, "approver1"));
    assert!(can_apply_batch(&approved, &preparer));
    assert!(!can_apply_batch(&preview, &preparer));
    assert!(!can_apply_batch(&approved, &approver));

    assert_eq!(import_state_label("preview"), "Preview");
    assert_eq!(import_state_label("weird"), "Unknown");
    let row = batch_row(&preview);
    assert!(row.title.ends_with("Preview"), "{}", row.title);
    assert!(row.title.starts_with("abcdef01"), "{}", row.title);
    assert_eq!(row.amount, money(150_000, "THB"));
    assert!(import_counts_line(&preview.report).contains("Rooms: 1"));
    let totals = import_totals_line(&preview.report);
    assert!(totals.contains("1,500.00 THB"), "{totals}");
    assert!(totals.contains("35.00 THB"), "{totals}");

    let template: Value = serde_json::from_str(&import_template("prop1", 7, "2026-06-10"))
        .expect("template json");
    assert_eq!(template["propertyId"], "prop1");
    assert_eq!(template["expectedVersion"], 7);
    assert_eq!(template["cutoverDate"], "2026-06-10");
    assert_eq!(template["currency"], "THB");
    assert!(validate_import_definition(&template).is_ok());
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct ImportRec {
    log: Arc<Mutex<Calls>>,
    get_body: String,
    post_body: String,
    post_status: u16,
}

impl ImportRec {
    fn new(get_body: &str, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: get_body.to_owned(),
            post_body: post_body.to_owned(),
            post_status: 200,
        }
    }

    fn rejected(status: u16, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: "{}".to_owned(),
            post_body: post_body.to_owned(),
            post_status: status,
        }
    }

    fn calls(&self) -> Calls {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for ImportRec {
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

fn http(rec: ImportRec) -> HttpPmsPort<ImportRec> {
    let ctx = Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context");
    HttpPmsPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec).with_context(ctx)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn batch_json(state: &str) -> Value {
    json!({
        "id": "pms-import-0123456789abcdef0123456789abcdef01",
        "cutover_date": "2026-06-10",
        "state": state,
        "version": 1,
        "created_by": "preparer1",
        "approved_by": Value::Null,
        "opening_journal_id": Value::Null,
        "created_at": 1767225600000i64,
        "report": report_json(0, true)
    })
}

#[test]
fn http_import_list_and_actions_post() {
    let list_body = json!({"data": [batch_json("preview")]}).to_string();
    let rec = ImportRec::new(&list_body, "{}");
    let port = http(rec.clone());
    let batches = run(port.list_import_batches("prop1")).expect("batch list");
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].state, "preview");
    assert_eq!(batches[0].created_by, "preparer1");
    assert_eq!(batches[0].report.totals.due, 150_000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("/pms/imports?property=prop1"), "{}", calls[0].1);

    let preview_body = json!({
        "data": {
            "id": "pms-import-0123456789abcdef0123456789abcdef01",
            "version": 1,
            "state": "preview",
            "report": report_json(0, true)
        },
        "context": {}
    })
    .to_string();
    let rec = ImportRec::new("{}", &preview_body);
    let port = http(rec.clone());
    run(port.import_action(&intent(ImportAction::Preview {
        definition: definition(),
    })))
    .expect("preview post");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.ends_with("/pms/imports"), "{}", calls[0].1);
    assert!(calls[0].0.contains(r#""action":"preview""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""propertyId":"prop1""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-12345678"));

    let approve_body = r#"{"data":{"id":"batch1","version":2,"state":"approved"},"context":{}}"#;
    let rec = ImportRec::new("{}", approve_body);
    let port = http(rec.clone());
    run(port.import_action(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 1,
        opening_journal_id: Some("journal-9".to_owned()),
    })))
    .expect("approve post");
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"approve""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""openingJournalId":"journal-9""#), "{}", calls[0].0);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-12345678"));

    let apply_body = r#"{"data":{"id":"batch1","version":3,"state":"applied","propertyId":"prop1","propertyVersion":8},"context":{}}"#;
    let rec = ImportRec::new("{}", apply_body);
    let port = http(rec.clone());
    run(port.import_action(&intent(ImportAction::Apply {
        id: "batch1".to_owned(),
        expected_version: 2,
        property_id: "prop1".to_owned(),
        property_version: 7,
    })))
    .expect("apply post");
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"apply""#), "{}", calls[0].0);
    assert!(calls[0].0.contains(r#""expectedVersion":2"#), "{}", calls[0].0);

    let lying_body = json!({
        "data": {
            "id": "pms-import-0123456789abcdef0123456789abcdef01",
            "version": 1,
            "state": "preview",
            "report": {
                "errors": [],
                "counts": {"roomTypes": 3, "rooms": 1, "rates": 1, "guests": 1, "reservations": 1},
                "totals": {"due": 150000, "advance": 50000, "advanceTax": 3500, "deposit": 20000},
                "canApprove": true
            }
        },
        "context": {}
    })
    .to_string();
    let rec = ImportRec::new("{}", &lying_body);
    let port = http(rec.clone());
    let err = run(port.import_action(&intent(ImportAction::Preview {
        definition: definition(),
    })))
    .expect_err("mismatched receipt must fail");
    assert!(
        matches!(&err, PmsError::Conflict(message) if message.contains("nothing was resent")),
        "{err:?}"
    );
    assert_eq!(
        rec.calls().len(),
        1,
        "mismatched receipt must not resend the mutation: {:?}",
        rec.calls()
    );
}

#[test]
fn http_import_rejections_send_once() {
    let stale_body =
        r#"{"error":{"code":"PMS_IMPORT_STALE","message":"Import batch changed. Refresh it."}}"#;
    let rec = ImportRec::rejected(409, stale_body);
    let port = http(rec.clone());
    let err = run(port.import_action(&intent(ImportAction::Apply {
        id: "batch1".to_owned(),
        expected_version: 2,
        property_id: "prop1".to_owned(),
        property_version: 7,
    })))
    .expect_err("stale apply must fail");
    assert!(
        matches!(&err, PmsError::Conflict(message) if message.contains("PMS_IMPORT_STALE")),
        "{err:?}"
    );
    let calls = rec.calls();
    assert_eq!(
        calls.len(),
        1,
        "rejected apply must not send a second mutation: {calls:?}"
    );
    assert!(calls[0].0.contains(r#""action":"apply""#), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(r#""expectedVersion":2"#),
        "{}",
        calls[0].0
    );

    let denied_body = r#"{"error":{"code":"PMS_IMPORT_INDEPENDENT","message":"Finance approval must be independent of the preparer."}}"#;
    let rec = ImportRec::rejected(403, denied_body);
    let port = http(rec.clone());
    let err = run(port.import_action(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 1,
        opening_journal_id: None,
    })))
    .expect_err("denied approve must fail");
    assert!(matches!(err, PmsError::Forbidden), "{err:?}");
    let calls = rec.calls();
    assert_eq!(
        calls.len(),
        1,
        "denied approve must not send a second mutation: {calls:?}"
    );
    assert!(
        calls[0].0.contains(r#""action":"approve""#),
        "{}",
        calls[0].0
    );

    let rec = ImportRec::new("{}", "{}");
    let port = http(rec.clone());
    let err = run(port.import_action(&intent(ImportAction::Approve {
        id: "batch1".to_owned(),
        expected_version: 0,
        opening_journal_id: None,
    })))
    .expect_err("locally stale approve must fail");
    assert!(matches!(err, PmsError::Invalid(_)), "{err:?}");
    assert!(
        rec.calls().is_empty(),
        "locally stale approve must not reach transport: {:?}",
        rec.calls()
    );
}

fn settings_page(permissions: Vec<String>, user_id: &str) -> SettingsPage {
    SettingsPage {
        properties: vec![PropertySummary {
            id: "prop1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            branch_id: "b1".to_owned(),
            state: "setup".to_owned(),
            business_date: "2026-06-10".to_owned(),
        }],
        property: Some(PropertySettings {
            id: "prop1".to_owned(),
            branch_id: "b1".to_owned(),
            name: "Seaside Hotel".to_owned(),
            business_date: "2026-06-10".to_owned(),
            state: "setup".to_owned(),
            version: 7,
            country: "TH".to_owned(),
            currency: "THB".to_owned(),
            timezone: "Asia/Bangkok".to_owned(),
            check_in: "14:00".to_owned(),
            check_out: "12:00".to_owned(),
            cancellation_policy: "Free cancellation".to_owned(),
            chart_id: "chart1".to_owned(),
            accounts: ACCOUNT_KEYS
                .iter()
                .map(|key| (key.to_string(), format!("acct-{key}")))
                .collect(),
            tax_bps: 700,
            service_bps: 1000,
            tax_inclusive: false,
            advance_tax: true,
            prepared_by: "preparer1".to_owned(),
            approved_by: None,
            booking_fees_prepared: true,
            booking_fees_prepared_by: "preparer1".to_owned(),
            online_prepared: false,
            online_prepared_by: String::new(),
        }),
        room_types: Vec::new(),
        rooms: Vec::new(),
        rates: Vec::new(),
        readiness: Vec::new(),
        booking_readiness: BookingReadiness {
            email: false,
            accounting: false,
            online_accounting: false,
            fees: false,
            connect: false,
        },
        can_manage_setup: true,
        permissions,
        user_id: user_id.to_owned(),
        default_date: "2026-06-10".to_owned(),
    }
}

struct ImportRenderPort {
    page: SettingsPage,
    batches: Vec<ImportBatch>,
}

impl PmsPort for ImportRenderPort {
    fn list_rooms<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, RoomPage> {
        Box::pin(async move {
            Ok(RoomPage {
                items: Vec::new(),
                next_cursor: None,
            })
        })
    }

    fn get_room<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Room>> {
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

    fn get_stay<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Stay>> {
        Box::pin(async move { Ok(None) })
    }

    fn get_settings<'a>(&'a self, _property_id: Option<&'a str>) -> Fut<'a, SettingsPage> {
        let page = self.page.clone();
        Box::pin(async move { Ok(page) })
    }

    fn list_import_batches<'a>(&'a self, _property_id: &'a str) -> Fut<'a, Vec<ImportBatch>> {
        let batches = self.batches.clone();
        Box::pin(async move { Ok(batches) })
    }
}

#[derive(Clone)]
struct RootProps {
    port: Arc<dyn PmsPort>,
}

fn root(props: RootProps) -> Element {
    Import(props.port, "acme".to_owned())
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

fn import_text(permissions: &[&str], user_id: &str, batches: Vec<ImportBatch>) -> String {
    let page = settings_page(perms(permissions), user_id);
    let port: Arc<dyn PmsPort> = Arc::new(ImportRenderPort { page, batches });
    let dom = VirtualDom::new_with_props(root, RootProps { port });
    render_text(dom)
}

#[test]
fn rendered_import_by_role() {
    let both = &[
        "pms.configure",
        "pms.reservations",
        "pms.accounting.approve",
        "finance.read",
    ];
    let ready = import_text(both, "approver1", vec![batch("preview", "preparer1")]);
    assert!(ready.contains("Hotel cutover import"), "{ready}");
    assert!(ready.contains("Start with this hotel's template"), "{ready}");
    assert!(ready.contains("Import JSON"), "{ready}");
    assert!(ready.contains("Posted opening journal ID"), "{ready}");
    assert!(ready.contains("Finance: approve this preview"), "{ready}");
    assert!(ready.contains("Room types: 1"), "{ready}");
    assert!(ready.contains("1,500.00 THB"), "{ready}");

    let same_person = import_text(both, "preparer1", vec![batch("preview", "preparer1")]);
    assert!(!same_person.contains("Finance: approve this preview"), "{same_person}");
    assert!(
        same_person.contains("The preparer cannot approve this batch"),
        "{same_person}"
    );

    let denied = import_text(&[], "approver1", vec![batch("approved", "preparer1")]);
    assert!(!denied.contains("Preview only"), "{denied}");
    assert!(!denied.contains("Apply approved batch"), "{denied}");
    assert!(
        denied.contains("Previewing a cutover import needs the configure and reservations permissions"),
        "{denied}"
    );
    assert!(denied.contains("Approved"), "{denied}");

    let preparer = import_text(
        &["pms.configure", "pms.reservations"],
        "preparer1",
        vec![batch("approved", "preparer1")],
    );
    assert!(preparer.contains("Apply approved batch"), "{preparer}");
    assert!(
        preparer.contains("Approving a preview needs the accounting approve and finance read permissions"),
        "{preparer}"
    );

    let applied = import_text(both, "approver1", vec![batch("applied", "preparer1")]);
    assert!(applied.contains("Applied successfully"), "{applied}");
}
