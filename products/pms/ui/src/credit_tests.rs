use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    AccountFilter, Credit, CreditPage, Fut, GuestAccount, GuestAccountPage, HttpPmsPort,
    MAX_CREDIT_LIMIT_MINOR, PartyOption, PmsError, PmsPort, RoomPage, SectionAction,
    SectionIntent, StayPage, TransferPage, build_section_command, can_credit_apply,
    can_credit_decide,
    can_credit_request,
};
use crate::screens::{GuestAccounts, next_section_intent, section_terms_changed};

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

fn credit(id: &str, state: &str, requested_by: &str) -> Credit {
    Credit {
        id: id.to_owned(),
        party_id: "party-1".to_owned(),
        limit_minor: 500_000,
        terms: 30,
        state: state.to_owned(),
        requested_by: requested_by.to_owned(),
        approved_by: String::new(),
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

fn intent(target: &str, action: SectionAction) -> SectionIntent {
    SectionIntent {
        target_id: target.to_owned(),
        action,
        key: "key-12345678".to_owned(),
    }
}

fn request() -> SectionAction {
    SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: 500_000,
        terms: 30,
    }
}

#[test]
fn credit_gates_match_server() {
    let cashier = vec!["pms.cashier".to_owned()];
    let approve = vec!["pms.approve".to_owned()];
    assert!(can_credit_request(&cashier));
    assert!(!can_credit_request(&approve));
    assert!(!can_credit_request(&[]));
    let requested = credit("cr1", "requested", "u2");
    assert!(can_credit_decide(&requested, &approve, "u1"));
    assert!(!can_credit_decide(&requested, &approve, "u2"));
    assert!(!can_credit_decide(&requested, &approve, ""));
    assert!(!can_credit_decide(&requested, &cashier, "u1"));
    assert!(!can_credit_decide(&credit("cr1", "approved", "u2"), &approve, "u1"));
    assert!(!can_credit_decide(&credit("cr1", "rejected", "u2"), &approve, "u1"));
    let approved = credit("cr1", "approved", "u2");
    assert!(can_credit_apply(&account("open"), &approved));
    assert!(can_credit_apply(&account("credit"), &approved));
    assert!(!can_credit_apply(&account("closed"), &approved));
    assert!(!can_credit_apply(&account("open"), &requested));
    assert!(!can_credit_apply(&account("open"), &credit("cr1", "rejected", "u2")));
}

#[test]
fn credit_action_targets_match_server() {
    assert_eq!(request().operation(), "credit.request");
    assert_eq!(request().target_id(), None);
    assert_eq!(request().target_kind(), None);
    let approve = SectionAction::CreditApprove {
        credit_id: "cr1".to_owned(),
    };
    assert_eq!(approve.operation(), "credit.approve");
    assert_eq!(approve.target_id(), Some("cr1"));
    assert_eq!(approve.target_kind(), Some("credit"));
    let reject = SectionAction::CreditReject {
        credit_id: "cr1".to_owned(),
    };
    assert_eq!(reject.operation(), "credit.reject");
    assert_eq!(reject.target_id(), Some("cr1"));
    assert_eq!(reject.target_kind(), Some("credit"));
    let apply = SectionAction::GuestAccountCredit {
        account_id: "ga1".to_owned(),
        credit_id: "cr1".to_owned(),
    };
    assert_eq!(apply.operation(), "guest_account.credit");
    assert_eq!(apply.target_id(), Some("ga1"));
    assert_eq!(apply.target_kind(), Some("guest_account"));
}

#[test]
fn build_credit_commands_envelope_and_validation_hold() {
    let requested = build_section_command("prop1", 1, None, &intent("", request()))
        .expect("credit request command");
    assert_eq!(requested["operation"], "credit.request");
    assert_eq!(requested["propertyId"], "prop1");
    assert_eq!(requested["expectedVersion"], 1);
    assert_eq!(requested["input"]["partyId"], "party-1");
    assert_eq!(requested["input"]["limit"], 500_000);
    assert_eq!(requested["input"]["terms"], 30);
    let approved = build_section_command(
        "prop1",
        2,
        Some(3),
        &intent(
            "cr1",
            SectionAction::CreditApprove {
                credit_id: "cr1".to_owned(),
            },
        ),
    )
    .expect("credit approve command");
    assert_eq!(approved["operation"], "credit.approve");
    assert_eq!(approved["input"]["id"], "cr1");
    let rejected = build_section_command(
        "prop1",
        2,
        Some(3),
        &intent(
            "cr1",
            SectionAction::CreditReject {
                credit_id: "cr1".to_owned(),
            },
        ),
    )
    .expect("credit reject command");
    assert_eq!(rejected["operation"], "credit.reject");
    let applied = build_section_command(
        "prop1",
        4,
        Some(1),
        &intent(
            "ga1",
            SectionAction::GuestAccountCredit {
                account_id: "ga1".to_owned(),
                credit_id: "cr1".to_owned(),
            },
        ),
    )
    .expect("guest account credit command");
    assert_eq!(applied["operation"], "guest_account.credit");
    assert_eq!(applied["input"]["id"], "ga1");
    assert_eq!(applied["input"]["creditId"], "cr1");

    let zero_limit = SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: 0,
        terms: 30,
    };
    assert!(matches!(
        build_section_command("prop1", 1, None, &intent("", zero_limit)),
        Err(PmsError::Invalid(_))
    ));
    let huge_limit = SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: MAX_CREDIT_LIMIT_MINOR + 1,
        terms: 30,
    };
    assert!(build_section_command("prop1", 1, None, &intent("", huge_limit)).is_err());
    let zero_terms = SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: 500_000,
        terms: 0,
    };
    assert!(build_section_command("prop1", 1, None, &intent("", zero_terms)).is_err());
    let long_terms = SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: 500_000,
        terms: 366,
    };
    assert!(build_section_command("prop1", 1, None, &intent("", long_terms)).is_err());
    let no_party = SectionAction::CreditRequest {
        party_id: String::new(),
        limit_minor: 500_000,
        terms: 30,
    };
    assert!(build_section_command("prop1", 1, None, &intent("", no_party)).is_err());
    assert!(build_section_command(
        "prop1",
        1,
        Some(1),
        &intent(
            "cr1",
            SectionAction::CreditApprove {
                credit_id: "cr2".to_owned(),
            },
        ),
    )
    .is_err());
    assert!(build_section_command(
        "prop1",
        1,
        Some(1),
        &intent(
            "ga1",
            SectionAction::GuestAccountCredit {
                account_id: "ga1".to_owned(),
                credit_id: String::new(),
            },
        ),
    )
    .is_err());
}

#[test]
fn credit_idempotency_reuses_original_intent() {
    let first = next_section_intent(None, "", request(), false).expect("first intent");
    let retry = next_section_intent(Some(first.clone()), "", request(), true)
        .expect("retry keeps original key");
    assert_eq!(retry.key, first.key);
    assert_eq!(retry.action, first.action);
    let changed = SectionAction::CreditRequest {
        party_id: "party-1".to_owned(),
        limit_minor: 600_000,
        terms: 30,
    };
    assert!(next_section_intent(Some(first.clone()), "", changed.clone(), true).is_none());
    assert!(section_terms_changed(Some(&first), "", &changed, true));
    assert!(!section_terms_changed(Some(&first), "", &changed, false));
    let decided = next_section_intent(
        None,
        "cr1",
        SectionAction::CreditApprove {
            credit_id: "cr1".to_owned(),
        },
        false,
    )
    .expect("decision intent");
    let decision_retry = next_section_intent(
        Some(decided.clone()),
        "cr1",
        SectionAction::CreditApprove {
            credit_id: "cr1".to_owned(),
        },
        true,
    )
    .expect("decision retry keeps original key");
    assert_eq!(decision_retry.key, decided.key);
}

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct RouteRec {
    log: Arc<Mutex<Calls>>,
    get_body: String,
    post_status: u16,
    post_body: String,
}

impl RouteRec {
    fn new(get_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: get_body.to_owned(),
            post_status: 200,
            post_body: r#"{"data":{"ok":true},"context":{}}"#.to_owned(),
        }
    }

    fn rejecting(get_body: &str, status: u16, post_body: &str) -> Self {
        Self {
            post_status: status,
            post_body: post_body.to_owned(),
            ..Self::new(get_body)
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

fn complete_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":4,"config":{"currency":"THB"}},"records":[{"id":"cr1","kind":"credit","version":1,"updatedAt":100,"data":{"partyId":"party-1","limit":500000,"terms":30,"state":"requested","requestedBy":"u2","approvedBy":""}},{"id":"cr2","kind":"credit","version":2,"updatedAt":101,"data":{"partyId":"party-2","limit":900000,"terms":14,"state":"approved","requestedBy":"u2","approvedBy":"u3"}},{"id":"sh1","kind":"shift","version":1,"updatedAt":102,"data":{"name":"Morning","userId":"u1","date":"2026-01-01","state":"open","opening":100,"cash":100,"counted":0,"variance":0}}]},"permissions":["pms.cashier","pms.approve"],"userId":"u1","parties":[{"id":"party-1","name":"Acme Travel"},{"id":"party-2","name":""}]},"context":{}}"#.to_owned()
}

#[test]
fn http_list_credits_parses_complete_payload() {
    let rec = RouteRec::new(&complete_body());
    let port = http(rec.clone());
    let page = run(port.list_credits()).expect("credit page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "cr1");
    assert_eq!(page.items[0].party_id, "party-1");
    assert_eq!(page.items[0].limit_minor, 500_000);
    assert_eq!(page.items[0].terms, 30);
    assert_eq!(page.items[0].state, "requested");
    assert_eq!(page.items[0].requested_by, "u2");
    assert_eq!(page.items[1].state, "approved");
    assert_eq!(page.items[1].approved_by, "u3");
    assert_eq!(page.parties.len(), 2);
    assert_eq!(page.parties[0].name, "Acme Travel");
    assert_eq!(page.parties[1].name, "party-2");
    assert_eq!(page.permissions, vec!["pms.cashier", "pms.approve"]);
    assert_eq!(page.user_id, "u1");
    assert_eq!(page.currency, "THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0].1.ends_with("/api/v1/holdings/acme/pms"),
        "complete payload url: {}",
        calls[0].1
    );
}

#[test]
fn http_list_credits_rejects_malformed_credit_row() {
    let body = complete_body().replace(r#""limit":500000"#, r#""limit":"500000""#);
    let rec = RouteRec::new(&body);
    let port = http(rec);
    assert!(run(port.list_credits()).is_err());
    let broken = complete_body().replace(r#""partyId":"party-1""#, r#""partyId":7"#);
    let rec = RouteRec::new(&broken);
    let port = http(rec);
    assert!(run(port.list_credits()).is_err());
}

#[test]
fn http_credit_request_posts_with_cashier_facts() {
    let rec = RouteRec::new(&complete_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent("", request()))).expect("credit request");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("section=cashier"), "facts url: {}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"credit.request""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""propertyId":"prop1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":4"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""partyId":"party-1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""limit":500000"#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""terms":30"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_credit_decision_posts_with_credit_facts() {
    let rec = RouteRec::new(&complete_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent(
        "cr1",
        SectionAction::CreditApprove {
            credit_id: "cr1".to_owned(),
        },
    )))
    .expect("credit approve");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].1.contains("id=cr1"), "detail url: {}", calls[0].1);
    assert!(calls[1].0.contains(r#""operation":"credit.approve""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"cr1""#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

fn guest_account_body() -> String {
    r#"{"data":{"snapshot":{"property":{"id":"prop1","companyId":"co1","branchId":"b1","name":"Hotel","businessDate":"2026-01-01","state":"open","version":5,"config":{"currency":"THB"}},"records":[{"id":"ga1","kind":"guest_account","version":3,"updatedAt":100,"data":{"state":"open","name":"Ada bill","guestId":"g1","reservationId":"res1","due":1500,"advance":0,"deposit":0}}]},"permissions":["pms.cashier"],"userId":"u1"},"context":{}}"#.to_owned()
}

#[test]
fn http_guest_account_credit_posts_with_account_facts() {
    let rec = RouteRec::new(&guest_account_body());
    let port = http(rec.clone());
    let data = run(port.section_action(&intent(
        "ga1",
        SectionAction::GuestAccountCredit {
            account_id: "ga1".to_owned(),
            credit_id: "cr1".to_owned(),
        },
    )))
    .expect("guest account credit");
    assert_eq!(data.get("ok").and_then(Value::as_bool), Some(true));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[1].0.contains(r#""operation":"guest_account.credit""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""id":"ga1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""creditId":"cr1""#), "{}", calls[1].0);
    assert!(calls[1].0.contains(r#""expectedVersion":5"#), "{}", calls[1].0);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-12345678"));
}

#[test]
fn http_credit_server_rejections_send_one_mutation_only() {
    let rec = RouteRec::rejecting(
        &complete_body(),
        409,
        r#"{"error":{"code":"PMS_VERSION_CONFLICT","message":"stale version"}}"#,
    );
    let port = http(rec.clone());
    let stale = run(port.section_action(&intent(
        "cr1",
        SectionAction::CreditApprove {
            credit_id: "cr1".to_owned(),
        },
    )));
    assert!(
        matches!(&stale, Err(PmsError::Conflict(message)) if message.contains("PMS_VERSION_CONFLICT")),
        "{stale:?}"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(
        calls[1].0.contains(r#""operation":"credit.approve""#),
        "{}",
        calls[1].0
    );

    let rec = RouteRec::rejecting(
        &complete_body(),
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"cashier permission required"}}"#,
    );
    let port = http(rec.clone());
    let denied = run(port.section_action(&intent("", request())));
    assert!(matches!(denied, Err(PmsError::Forbidden)), "{denied:?}");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(
        calls[1].0.contains(r#""operation":"credit.request""#),
        "{}",
        calls[1].0
    );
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

    fn list_credits<'a>(&'a self) -> Fut<'a, CreditPage> {
        Box::pin(async move {
            Ok(CreditPage {
                items: vec![
                    credit("cr1", "requested", "u2"),
                    credit("cr2", "approved", "u2"),
                ],
                parties: vec![PartyOption {
                    id: "party-1".to_owned(),
                    name: "Acme Travel".to_owned(),
                }],
                permissions: vec!["pms.cashier".to_owned(), "pms.approve".to_owned()],
                user_id: "u1".to_owned(),
                currency: "THB".to_owned(),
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
                items: vec![account("open")],
                next_cursor: None,
                permissions,
            })
        })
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
fn rendered_company_credit_by_role() {
    let allowed = guest_accounts_text(vec![
        "pms.cashier".to_owned(),
        "pms.approve".to_owned(),
    ]);
    assert!(allowed.contains("Company credit"), "{allowed}");
    assert!(allowed.contains("Request company / agent credit"), "{allowed}");
    assert!(allowed.contains("Request credit"), "{allowed}");
    assert!(allowed.contains("Approve credit"), "{allowed}");
    assert!(allowed.contains("Reject credit"), "{allowed}");
    assert!(allowed.contains("Acme Travel"), "{allowed}");
    assert!(allowed.contains("Approved credit"), "{allowed}");
    let denied = guest_accounts_text(vec!["pms.frontdesk".to_owned()]);
    assert!(denied.contains("Company credit"), "{denied}");
}
