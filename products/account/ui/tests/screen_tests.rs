use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_account_product_ui::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, DeviceAccount,
    DeviceAccounts, DeviceInitializeInput, DeviceSelection, EmergencyAccessRow, EmergencyActivated,
    EmergencyInput, EmergencyRevoked, EmergencyStatus, FirstAdminInput, HttpAccountPort, Invitation,
    InvitationActionInput, InvitationListScope, ListedSession, MfaEnrollInput, MfaEnrollment,
    MfaVerified, MfaVerifyInput,
    OnboardingInput, Profile, ProfileSave,
    ProviderChoice, ProviderContext, QuickAccess,
    QuickArea, QuickSave, RevokeInput, RevokeScope, Revoked, RoleSelected, RoleSelection,
    RoleVersion, SessionReceipt, SessionRevoke, SwitcherContext, SwitcherRole, SwitcherUser,
    SwitcherWorkspace, TimePreference, TimePreferenceSave, WorkContextQuery, quick_from_ok,
};
use erpx_account_product_ui::screens::{
    QuickItem, all_signed_out_line, assignment_row, assignment_rows, can_revoke, can_revoke_all,
    can_revoke_others, can_select_device, clears_attempt, code_issue, decision_line, device_row,
    device_rows,
    device_selected_line, device_selection, emergency_activated_line, emergency_issue,
    emergency_revoked_line, emergency_row, emergency_unavailable_line, enrolled_line, error_line,
    family_row, first_admin_created_line, first_admin_issue, live_view, mint_key,
    others_signed_out_line,
    password_issue, profile_issue, profile_saved_line, provider_row, provider_selection,
    quick_dirty, quick_issue, quick_items, quick_pins, quick_row, quick_saved_line, reason_issue,
    retryable, revoked_line, role_row, role_selected_line, security_rows, session_row,
    session_rows, time_issue, time_saved_line, toggle_pin, verified_line, view, visible_decisions,
    workspace_row,
};
use erpx_account_product_ui::{AccountRoute, parse_account_route};
use erpx_client::{Transport, TransportResponse};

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

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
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
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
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
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

#[derive(Clone)]
struct SeqRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<std::collections::VecDeque<Result<(u16, String), String>>>>,
}

impl SeqRec {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn reply(&self) -> Result<TransportResponse, String> {
        match self
            .replies
            .lock()
            .expect("replies lock")
            .pop_front()
        {
            Some(Ok((status, body))) => Ok(TransportResponse { status, body }),
            Some(Err(message)) => Err(message),
            None => Err("no reply queued".to_owned()),
        }
    }
}

impl Transport for SeqRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        self.reply()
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
        self.reply()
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
        self.reply()
    }
}

fn stale_headers() -> Vec<(String, String)> {
    vec![
        ("cookie".to_owned(), "session=abc".to_owned()),
        ("x-erpx-context-company".to_owned(), "co-1".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "as-1".to_owned()),
        ("x-custom".to_owned(), "keep".to_owned()),
    ]
}

fn port(rec: Rec) -> HttpAccountPort<Rec> {
    HttpAccountPort::new("https://account.example.test", stale_headers(), rec)
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

const PROFILE_BODY: &str = r#"{"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":0}}}"#;

fn security_body() -> String {
    format!(
        r#"{{"data":{{"accountKey":"{}","revision":"{}","mfaEnabled":true,"mfaFreshUntil":1800000300000,"families":[{{"handle":"{}","current":true,"createdAt":1800000000000,"expiresAt":1800043200000,"userAgent":"UA","audiences":["account"]}}],"legacySessions":0}}}}"#,
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64)
    )
}

#[test]
fn profile_reads_exact_route_and_strips_context_headers() {
    let rec = Rec::new(200, PROFILE_BODY);
    let got = run(port(rec.clone()).get_profile());
    assert_eq!(
        got,
        Ok(Profile {
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
            language: "en".to_owned(),
            appearance: "system".to_owned(),
            version: 0,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/profile"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
}

#[test]
fn profile_preserves_not_found_denied_and_transport_semantics() {
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).get_profile()),
        Err(AccountError::NotFound)
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in to read your account."}}"#,
        );
        assert_eq!(
            run(port(denied).get_profile()),
            Err(AccountError::Unauthorized)
        );
    }
    let down = Rec::new(
        503,
        r#"{"error":{"code":"ACCOUNT_PROFILE_UNAVAILABLE","message":"The native Account profile service is unavailable."}}"#,
    );
    assert_eq!(
        run(port(down).get_profile()),
        Err(AccountError::Unavailable(
            "The native Account profile service is unavailable.".to_owned()
        ))
    );
    let broken = Rec::down("connection refused");
    assert_eq!(
        run(port(broken).get_profile()),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn profile_rejects_malformed_bodies_without_fabricating_fields() {
    for body in [
        "not json",
        r#"{"result":{}}"#,
        r#"{"data":{"name":"Ada","email":"ada@example.test"}}"#,
        r#"{"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":-1}}}"#,
        r#"{"data":{"name":"","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":0}}}"#,
    ] {
        let rec = Rec::new(200, body);
        let got = run(port(rec).get_profile());
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn security_reads_exact_route_and_parses_families() {
    let rec = Rec::new(200, &security_body());
    let got = run(port(rec.clone()).get_security()).expect("security");
    assert_eq!(got.account_key, "a".repeat(64));
    assert_eq!(got.revision, "b".repeat(64));
    assert!(got.mfa_enabled);
    assert_eq!(got.mfa_fresh_until, Some(1_800_000_300_000));
    assert_eq!(got.legacy_sessions, 0);
    assert_eq!(got.families.len(), 1);
    assert_eq!(got.families[0].handle, "c".repeat(64));
    assert!(got.families[0].current);
    assert_eq!(got.families[0].created_at, 1_800_000_000_000);
    assert_eq!(got.families[0].expires_at, 1_800_043_200_000);
    assert_eq!(got.families[0].user_agent.as_deref(), Some("UA"));
    assert_eq!(got.families[0].audiences, vec!["account".to_owned()]);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/security"
    );
}

#[test]
fn security_preserves_denied_not_found_and_rejects_duplicates() {
    let denied = Rec::new(
        401,
        r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
    );
    assert_eq!(
        run(port(denied).get_security()),
        Err(AccountError::Unauthorized)
    );
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).get_security()),
        Err(AccountError::NotFound)
    );
    let duplicate = format!(
        r#"{{"data":{{"accountKey":"{}","revision":"r","mfaEnabled":false,"mfaFreshUntil":null,"families":[{{"handle":"h1","current":true,"createdAt":1,"expiresAt":2,"userAgent":null,"audiences":[]}},{{"handle":"h1","current":false,"createdAt":1,"expiresAt":2,"userAgent":null,"audiences":[]}}],"legacySessions":0}}}}"#,
        "a".repeat(64)
    );
    let rec = Rec::new(200, &duplicate);
    assert!(matches!(
        run(port(rec).get_security()),
        Err(AccountError::Unavailable(_))
    ));
    let incomplete = Rec::new(
        200,
        r#"{"data":{"accountKey":"k","revision":"r","mfaEnabled":false,"mfaFreshUntil":null,"legacySessions":0}}"#,
    );
    assert!(matches!(
        run(port(incomplete).get_security()),
        Err(AccountError::Unavailable(_))
    ));
}

#[test]
fn invitation_inspect_reads_by_token_with_exact_escaping() {
    let rec = Rec::new(
        200,
        r#"{"data":{"name":"Ada","email":"ada@example.test","existingAccount":true}}"#,
    );
    let got = run(port(rec.clone()).inspect_invitation("tok&en=# x"));
    assert_eq!(
        got,
        Ok(Invitation {
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
            existing_account: true,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account-invitations?token=tok%26en%3D%23%20x"
    );
}

#[test]
fn invitation_preserves_denied_not_found_and_transport_semantics() {
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"INVITATION_REQUIRED","message":"Use a current approved invitation to create an Account."}}"#,
    );
    assert_eq!(
        run(port(denied).inspect_invitation("tok")),
        Err(AccountError::Unauthorized)
    );
    let missing = Rec::new(404, "Not found.");
    assert_eq!(
        run(port(missing).inspect_invitation("tok")),
        Err(AccountError::NotFound)
    );
    let down = Rec::down("dns failure");
    assert_eq!(
        run(port(down).inspect_invitation("tok")),
        Err(AccountError::Unavailable("dns failure".to_owned()))
    );
    let malformed = Rec::new(200, r#"{"data":{"email":"ada@example.test"}}"#);
    assert!(matches!(
        run(port(malformed).inspect_invitation("tok")),
        Err(AccountError::Unavailable(_))
    ));
}

#[test]
fn invitation_rejects_unusable_tokens_without_a_transport_call() {
    let long = "t".repeat(4097);
    for token in ["", "tok\nen", long.as_str()] {
        let rec = Rec::new(200, PROFILE_BODY);
        let got = run(port(rec.clone()).inspect_invitation(token));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{token:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{token:?}");
    }
}

fn holding_port(rec: Rec) -> HttpAccountPort<Rec> {
    HttpAccountPort::with_holding("https://account.example.test", stale_headers(), rec, "acme")
}

const ASSIGNMENTS_BODY: &str = r#"{"data":{"assignments":[{"id":"assignment-1","company":"Acme · Acme HQ","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"identity":"local","holdingId":"holding-1","companyId":"company-1","decisions":[{"result":"allowed","permission":"finance.read","role":"finance","revision":3,"assignmentId":"assignment-1","scope":"company","reasons":["Granted by the selected role."],"conditions":[]},{"result":"unavailable","permission":"people.read","role":"finance","revision":3,"assignmentId":"assignment-1","scope":"company","reasons":["This capability is unavailable."],"conditions":[]}]}],"context":{"userId":"user-1"}}}"#;

fn sample_read_assignment() -> Assignment {
    Assignment {
        id: "assignment-1".to_owned(),
        company: "Acme · Acme HQ".to_owned(),
        role: "Finance".to_owned(),
        scope: "Company".to_owned(),
        expires_at: 1_800_000_000_000,
        active: true,
        identity: "local".to_owned(),
        holding_id: Some("holding-1".to_owned()),
        company_id: Some("company-1".to_owned()),
        decisions: vec![
            Decision {
                permission: "finance.read".to_owned(),
                result: "allowed".to_owned(),
                reasons: vec!["Granted by the selected role.".to_owned()],
                conditions: Vec::new(),
            },
            Decision {
                permission: "people.read".to_owned(),
                result: "unavailable".to_owned(),
                reasons: vec!["This capability is unavailable.".to_owned()],
                conditions: Vec::new(),
            },
        ],
    }
}

#[test]
fn assignments_require_holding_slug_without_a_transport_call() {
    let rec = Rec::new(200, ASSIGNMENTS_BODY);
    let http = port(rec.clone());
    assert_eq!(
        run(http.list_assignments()),
        Err(AccountError::Invalid(
            "Open a workspace to view your access.".to_owned()
        ))
    );
    assert_eq!(
        run(http.get_assignment("assignment-1")),
        Err(AccountError::Invalid(
            "Open a workspace to view your access.".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 0);
    let long = "a".repeat(129);
    for slug in ["", "Acme", "acme/x", "acme x", "acme\nx", long.as_str()] {
        let rec = Rec::new(200, ASSIGNMENTS_BODY);
        let http = HttpAccountPort::with_holding(
            "https://account.example.test",
            stale_headers(),
            rec.clone(),
            slug,
        );
        assert_eq!(
            run(http.list_assignments()),
            Err(AccountError::Invalid(
                "Open a workspace to view your access.".to_owned()
            )),
            "{slug:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{slug:?}");
    }
}

#[test]
fn assignments_read_exact_route_and_parse_rows_and_decisions() {
    let rec = Rec::new(200, ASSIGNMENTS_BODY);
    let got = run(holding_port(rec.clone()).list_assignments());
    assert_eq!(got, Ok(vec![sample_read_assignment()]));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/holdings/acme/iam/my-access"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
}

#[test]
fn assignments_empty_list_and_get_assignment_found_or_absent() {
    let empty = Rec::new(
        200,
        r#"{"data":{"assignments":[]},"context":{"userId":"user-1"}}"#,
    );
    assert_eq!(run(holding_port(empty).list_assignments()), Ok(Vec::new()));
    let rec = Rec::new(200, ASSIGNMENTS_BODY);
    assert_eq!(
        run(holding_port(rec.clone()).get_assignment("assignment-1")),
        Ok(Some(sample_read_assignment()))
    );
    assert_eq!(rec.calls().len(), 1);
    let absent = Rec::new(200, ASSIGNMENTS_BODY);
    assert_eq!(
        run(holding_port(absent).get_assignment("assignment-9")),
        Ok(None)
    );
}

#[test]
fn assignments_preserve_denied_not_found_and_transport_semantics() {
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(holding_port(missing.clone()).list_assignments()),
        Err(AccountError::NotFound)
    );
    assert_eq!(
        run(holding_port(missing).get_assignment("assignment-1")),
        Err(AccountError::NotFound)
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in to read your access."}}"#,
        );
        assert_eq!(
            run(holding_port(denied).list_assignments()),
            Err(AccountError::Unauthorized)
        );
    }
    let broken = Rec::down("connection refused");
    assert_eq!(
        run(holding_port(broken).list_assignments()),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn assignments_reject_malformed_bodies_without_fabricating_fields() {
    let row = r#"{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"identity":"local","decisions":[]}"#;
    let syntax = Rec::new(200, "not json");
    assert!(matches!(
        run(holding_port(syntax.clone()).list_assignments()),
        Err(AccountError::Unavailable(_))
    ));
    assert_eq!(syntax.calls().len(), 1);
    let bodies = [
        r#"{"data":{"context":{"userId":"user-1"}}}"#.to_owned(),
        r#"{"data":{"assignments":{}}}"#.to_owned(),
        format!(
            r#"{{"data":{{"assignments":[{{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"decisions":[]}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"assignments":[{{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":"soon","active":true,"identity":"local","decisions":[]}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"assignments":[{{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":"yes","identity":"local","decisions":[]}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"assignments":[{{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"identity":"local","decisions":[{{"result":"allowed","reasons":[],"conditions":[]}}]}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"assignments":[{{"id":"assignment-1","company":"Acme","role":"Finance","scope":"Company","expiresAt":1800000000000,"active":true,"identity":"local","decisions":[{{"result":"allowed","permission":"finance.read","reasons":[1],"conditions":[]}}]}}]}}}}"#
        ),
        format!(r#"{{"data":{{"assignments":[{row},{row}]}}}}"#),
    ];
    for body in &bodies {
        let rec = Rec::new(200, body);
        assert_eq!(
            run(holding_port(rec.clone()).list_assignments()),
            Err(AccountError::Unavailable(
                "malformed assignments in Account response".to_owned()
            )),
            "{body}"
        );
        assert_eq!(rec.calls().len(), 1, "{body}");
    }
}

#[test]
fn get_assignment_rejects_unusable_ids_without_a_transport_call() {
    let long = "a".repeat(201);
    for id in ["", "a/b", "a b", "a\nb", long.as_str()] {
        let rec = Rec::new(200, ASSIGNMENTS_BODY);
        assert_eq!(
            run(holding_port(rec.clone()).get_assignment(id)),
            Err(AccountError::Invalid(
                "Select a current assignment.".to_owned()
            )),
            "{id:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{id:?}");
    }
}

fn sample_assignment() -> Assignment {
    Assignment {
        id: "assignment-1".to_owned(),
        company: "Acme".to_owned(),
        role: "Finance".to_owned(),
        scope: "Company".to_owned(),
        expires_at: 1_800_000_000_000,
        active: true,
        identity: "user-1".to_owned(),
        holding_id: None,
        company_id: None,
        decisions: vec![
            Decision {
                permission: "finance.read".to_owned(),
                result: "allowed".to_owned(),
                reasons: vec!["Granted by the selected role.".to_owned()],
                conditions: Vec::new(),
            },
            Decision {
                permission: "people.read".to_owned(),
                result: "unavailable".to_owned(),
                reasons: vec!["This capability is unavailable.".to_owned()],
                conditions: Vec::new(),
            },
            Decision {
                permission: "sales.write".to_owned(),
                result: "conditional".to_owned(),
                reasons: vec!["Identity-based participation.".to_owned()],
                conditions: vec!["Branch scope".to_owned()],
            },
        ],
    }
}

#[test]
fn screen_helpers_keep_loaded_assignment_decisions_display_only() {
    let assignment = sample_assignment();
    let visible = visible_decisions(&assignment);
    assert_eq!(visible.len(), 2);
    assert_eq!(
        decision_line(visible[0]),
        "finance.read: allowed. Granted by the selected role."
    );
    assert_eq!(
        decision_line(visible[1]),
        "sales.write: conditional. Identity-based participation. Branch scope"
    );
    let row = assignment_row(&assignment);
    assert_eq!(row.id, "assignment-1");
    assert_eq!(row.title, "Finance");
    assert_eq!(row.sub, "Acme · Company · Active · user-1");
    assert_eq!(row.amount, "1800000000000");
    assert_eq!(assignment_rows(&[assignment.clone(), assignment]).len(), 2);
}

#[test]
fn my_access_hides_assignments_from_a_previous_holding_port() {
    let current: Arc<dyn AccountPort> = Arc::new(holding_port(Rec::new(200, ASSIGNMENTS_BODY)));
    let previous: Arc<dyn AccountPort> =
        Arc::new(holding_port(Rec::new(200, ASSIGNMENTS_BODY)));
    let stale: Option<(Arc<dyn AccountPort>, Result<Vec<Assignment>, AccountError>)> =
        Some((previous, Ok(vec![sample_read_assignment()])));
    assert!(matches!(
        live_view(&stale, &current),
        erpx_account_product_ui::screens::View::Wait
    ));
    let live: Option<(Arc<dyn AccountPort>, Result<Vec<Assignment>, AccountError>)> = Some((
        current.clone(),
        Ok(vec![sample_read_assignment()]),
    ));
    let assignments = match live_view(&live, &current) {
        erpx_account_product_ui::screens::View::Ready(assignments) => assignments,
        erpx_account_product_ui::screens::View::Wait
        | erpx_account_product_ui::screens::View::Fail(_) => {
            panic!("current port assignments must render")
        }
    };
    let rows = assignment_rows(assignments);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Finance");
    assert_eq!(rows[0].sub, "Acme · Acme HQ · Company · Active · local");
}

#[test]
fn screen_helpers_map_security_families_and_errors() {
    let rec = Rec::new(200, &security_body());
    let security = run(port(rec).get_security()).expect("security");
    let rows = security_rows(&security);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Current session");
    assert_eq!(rows[0].sub, "UA");
    let mut other = security.families[0].clone();
    other.current = false;
    other.user_agent = None;
    let row = family_row(&other);
    assert_eq!(row.title, "Session");
    assert_eq!(row.sub, "Unknown device");
    assert_eq!(
        error_line(&AccountError::Unauthorized),
        "Sign-in required — your session has expired. Sign in again, then try again."
    );
    assert_eq!(
        error_line(&AccountError::NotFound),
        "That record was not found."
    );
    assert_eq!(
        error_line(&AccountError::Unavailable("down".to_owned())),
        "down"
    );
    assert_eq!(
        error_line(&AccountError::Invalid("bad token".to_owned())),
        "bad token"
    );
    assert!(retryable(&AccountError::Unauthorized));
    assert!(retryable(&AccountError::Unavailable("x".to_owned())));
    assert!(!retryable(&AccountError::NotFound));
    assert!(!retryable(&AccountError::Invalid("x".to_owned())));
    assert!(matches!(
        view::<Profile>(None),
        erpx_account_product_ui::screens::View::Wait
    ));
    let failed: Result<Profile, AccountError> = Err(AccountError::NotFound);
    assert!(matches!(
        view(Some(&failed)),
        erpx_account_product_ui::screens::View::Fail(&AccountError::NotFound)
    ));
}

#[test]
fn accept_posts_exact_route_body_and_headers() {
    let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
    let got = run(port(rec.clone()).accept_invitation(
        "tok&en",
        "correct horse battery",
        "erpx-v1-0123456789abcdef0123456789abcdef",
    ));
    assert_eq!(got, Ok(()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account-invitations"
    );
    assert!(
        calls[0]
            .0
            .starts_with("POST {\"password\":\"correct horse battery\",\"token\":\"tok&en\"}"),
        "{}",
        calls[0].0
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn accept_preserves_denied_conflict_and_malformed() {
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"INVITATION_REQUIRED","message":"Use a current approved invitation."}}"#,
    );
    assert_eq!(
        run(port(denied).accept_invitation(
            "tok",
            "password123456",
            "erpx-v1-0123456789abcdef0123456789abcdef"
        )),
        Err(AccountError::Unauthorized)
    );
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"INVITATION_USED","message":"This invitation was already used."}}"#,
    );
    assert_eq!(
        run(port(conflict).accept_invitation(
            "tok",
            "password123456",
            "erpx-v1-0123456789abcdef0123456789abcdef"
        )),
        Err(AccountError::Conflict(
            "This invitation was already used.".to_owned()
        ))
    );
    for body in [
        r#"{"data":{"activated":false}}"#,
        r#"{"data":{"activated":true,"extra":true}}"#,
        r#"{"data":{}}"#,
        "not json",
    ] {
        let rec = Rec::new(200, body);
        assert!(matches!(
            run(port(rec).accept_invitation(
                "tok",
                "password123456",
                "erpx-v1-0123456789abcdef0123456789abcdef"
            )),
            Err(AccountError::Unavailable(_))
        ));
    }
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).accept_invitation(
            "tok",
            "password123456",
            "erpx-v1-0123456789abcdef0123456789abcdef"
        )),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn accept_rejects_unusable_passwords_without_a_transport_call() {
    let long = "p".repeat(129);
    for password in ["", long.as_str()] {
        let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
        let got = run(port(rec.clone()).accept_invitation(
            "tok",
            password,
            "erpx-v1-0123456789abcdef0123456789abcdef",
        ));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{password:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{password:?}");
    }
    let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
    assert!(matches!(
        run(port(rec.clone()).accept_invitation(
            "",
            "password123456",
            "erpx-v1-0123456789abcdef0123456789abcdef"
        )),
        Err(AccountError::Invalid(_))
    ));
    assert_eq!(rec.calls().len(), 0);
}

#[test]
fn enroll_legal_posts_exact_receipt_and_rejects_extra() {
    let rec = Rec::new(200, r#"{"data":{"enrolled":true}}"#);
    assert_eq!(
        run(port(rec.clone()).enroll_legal_invitation(
            "tok&en",
            " Ada Lovelace ",
            "correct horse battery",
            "erpx-v1-0123456789abcdef0123456789abcdef",
        )),
        Ok(())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/legal-portal/enroll"
    );
    let rec = Rec::new(200, r#"{"data":{"enrolled":true,"extra":true}}"#);
    assert_eq!(
        run(port(rec).enroll_legal_invitation(
            "tok",
            "Ada",
            "correct horse battery",
            "erpx-v1-0123456789abcdef0123456789abcdef",
        )),
        Err(AccountError::Unavailable(
            "malformed enrollment in Legal response".to_owned()
        ))
    );
}

#[test]
fn invitation_action_posts_empty_body_and_rejects_mismatched_receipt() {
    let retry = InvitationActionInput {
        person_id: "person-1".to_owned(),
        invitation_id: "inv-1".to_owned(),
        retry: true,
        key: "erpx-v1-0123456789abcdef0123456789abcdef".to_owned(),
    };
    let rec = Rec::new(200, r#"{"data":{"id":"inv-1","status":"queued"}}"#);
    let got = run(holding_port(rec.clone()).invitation_action(&retry)).expect("retry");
    assert_eq!(got.id.as_deref(), Some("inv-1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/holdings/acme/people/directory/person-1/invitations/inv-1/retry"
    );
    for body in [
        r#"{"data":{"id":"inv-1","status":"queued","extra":true}}"#,
        r#"{"data":{"id":"inv-2","status":"queued"}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert_eq!(
            run(holding_port(rec).invitation_action(&retry)),
            Err(AccountError::Unavailable(
                "malformed invitation result in Account response".to_owned()
            )),
            "{body}"
        );
    }
    let revoke = InvitationActionInput {
        retry: false,
        ..retry
    };
    let rec = Rec::new(200, r#"{"data":{"id":"inv-1","status":"queued"}}"#);
    assert_eq!(
        run(holding_port(rec).invitation_action(&revoke)),
        Err(AccountError::Unavailable(
            "malformed invitation result in Account response".to_owned()
        ))
    );
}

fn revoke_input() -> RevokeInput {
    RevokeInput {
        account_key: "a".repeat(64),
        expected_revision: "b".repeat(64),
        scope: RevokeScope::Family,
        family: Some("c".repeat(64)),
        reason: "  Lost device  ".to_owned(),
        key: "revoke-test-key-1".to_owned(),
    }
}

#[test]
fn revoke_posts_family_scope_with_key_and_trimmed_reason() {
    let rec = Rec::new(
        200,
        r#"{"data":{"revoked":true,"count":1,"reauthenticate":false}}"#,
    );
    let input = revoke_input();
    let got = run(port(rec.clone()).revoke_security(&input));
    assert_eq!(
        got,
        Ok(Revoked {
            revoked: true,
            count: 1,
            reauthenticate: false,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/security"
    );
    assert!(
        calls[0].0.contains("\"scope\":\"family\""),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0]
            .0
            .contains(&format!("\"family\":\"{}\"", "c".repeat(64))),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains("\"reason\":\"Lost device\""),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0]
            .0
            .contains(&format!("\"accountKey\":\"{}\"", "a".repeat(64))),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0]
            .0
            .contains(&format!("\"expectedRevision\":\"{}\"", "b".repeat(64))),
        "{}",
        calls[0].0
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("revoke-test-key-1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn revoke_posts_all_scope_without_family() {
    let rec = Rec::new(
        200,
        r#"{"data":{"revoked":true,"count":3,"reauthenticate":true}}"#,
    );
    let mut input = revoke_input();
    input.scope = RevokeScope::All;
    input.family = None;
    let got = run(port(rec.clone()).revoke_security(&input)).expect("revoke all");
    assert_eq!(got.count, 3);
    assert!(got.reauthenticate);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.contains("\"scope\":\"all\""), "{}", calls[0].0);
    assert!(!calls[0].0.contains("\"family\""), "{}", calls[0].0);
}

#[test]
fn revoke_preserves_conflict_denied_and_malformed() {
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"ACCOUNT_SECURITY_CHANGED","message":"Your sign-ins changed."}}"#,
    );
    assert_eq!(
        run(port(conflict).revoke_security(&revoke_input())),
        Err(AccountError::Conflict("Your sign-ins changed.".to_owned()))
    );
    let denied = Rec::new(
        401,
        r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
    );
    assert_eq!(
        run(port(denied).revoke_security(&revoke_input())),
        Err(AccountError::Unauthorized)
    );
    for body in [
        r#"{"data":{"revoked":false,"count":0,"reauthenticate":false}}"#,
        r#"{"data":{"revoked":true,"count":-1,"reauthenticate":false}}"#,
        r#"{"data":{"revoked":true,"count":1}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(matches!(
            run(port(rec).revoke_security(&revoke_input())),
            Err(AccountError::Unavailable(_))
        ));
    }
}

#[test]
fn revoke_rejects_invalid_inputs_without_a_transport_call() {
    let mut cases = Vec::new();
    let mut short_reason = revoke_input();
    short_reason.reason = "ab".to_owned();
    cases.push(short_reason);
    let mut upper_key = revoke_input();
    upper_key.account_key = "A".repeat(64);
    cases.push(upper_key);
    let mut short_revision = revoke_input();
    short_revision.expected_revision = "b".repeat(63);
    cases.push(short_revision);
    let mut no_family = revoke_input();
    no_family.family = None;
    cases.push(no_family);
    let mut bad_family = revoke_input();
    bad_family.family = Some("c".repeat(63));
    cases.push(bad_family);
    let mut family_all = revoke_input();
    family_all.scope = RevokeScope::All;
    cases.push(family_all);
    let mut dotted_key = revoke_input();
    dotted_key.key = "bad.key-123456".to_owned();
    cases.push(dotted_key);
    let mut short_idem = revoke_input();
    short_idem.key = "short".to_owned();
    cases.push(short_idem);
    for input in cases {
        let rec = Rec::new(
            200,
            r#"{"data":{"revoked":true,"count":1,"reauthenticate":false}}"#,
        );
        let got = run(port(rec.clone()).revoke_security(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{input:?}");
    }
}

#[test]
fn screen_validation_mirrors_activation_and_revoke_rules() {
    assert_eq!(
        password_issue(false, "password1234", "password1235"),
        Some("Passwords must match.".to_owned())
    );
    assert_eq!(
        password_issue(false, "short", "short"),
        Some("Use a password of 12 to 128 characters.".to_owned())
    );
    assert_eq!(password_issue(false, "password1234", "password1234"), None);
    assert_eq!(password_issue(true, "x", "ignored"), None);
    assert_eq!(
        password_issue(true, "", ""),
        Some("Use a password of 1 to 128 characters.".to_owned())
    );
    let long = "p".repeat(129);
    assert!(password_issue(false, &long, &long).is_some());
    assert!(reason_issue("ab").is_some());
    assert_eq!(reason_issue("abc"), None);
    assert_eq!(reason_issue("  abc  "), None);
    assert_eq!(reason_issue("\u{feff}abc"), None);
    assert_eq!(reason_issue("😀x"), None);
    assert!(reason_issue(&"x".repeat(1001)).is_some());
    assert_eq!(
        error_line(&AccountError::Conflict("changed".to_owned())),
        "changed"
    );
    assert_eq!(
        error_line(&AccountError::Conflict(String::new())),
        "This record changed. Refresh and review again."
    );
    assert!(retryable(&AccountError::Conflict("changed".to_owned())));
}

#[test]
fn revoke_visibility_and_notice_follow_server_seed() {
    let rec = Rec::new(200, &security_body());
    let mut security = run(port(rec).get_security()).expect("security");
    assert!(can_revoke(&security));
    security.mfa_fresh_until = None;
    assert!(!can_revoke(&security));
    security.mfa_fresh_until = Some(1_800_000_300_000);
    security.mfa_enabled = false;
    assert!(!can_revoke(&security));
    assert_eq!(
        revoked_line(&Revoked {
            revoked: true,
            count: 1,
            reauthenticate: false,
        }),
        "1 session signed out."
    );
    assert_eq!(
        revoked_line(&Revoked {
            revoked: true,
            count: 2,
            reauthenticate: true,
        }),
        "2 sessions signed out. Sign in again to continue."
    );
    let key = mint_key("account-security-revoke", &["a", "b"]).expect("key");
    assert_eq!(key.len(), 72);
    assert!(key.starts_with("erpx-v1-"));
}

fn workspace_json() -> String {
    r#"{"key":"https://acme.example.test/launch","label":"Acme · Operations","kind":"work","holding":"Acme","company":"Operations Co","workspace":"Operations","branch":null,"scope":{"kind":"holding","holdingSlug":"acme"},"purchasePurpose":null,"sourceRecord":false,"management":false,"productId":"operations","companyId":"co-1","target":"/launch"}"#.to_owned()
}

fn workspace_json_with_key(key: &str) -> String {
    workspace_json().replace(
        "\"https://acme.example.test/launch\"",
        &format!("\"{key}\""),
    )
}

fn switcher_body() -> String {
    format!(
        r#"{{"data":{{"user":{{"id":"user-1","name":"Ada","email":"ada@example.test"}},"workspaces":[{}],"workspace":null,"roles":[],"revision":0,"provider":{{"accountKey":"user-1","contextKey":"ctx-1","selectedId":"choice-1","revision":4,"choices":[{{"id":"choice-1","label":"Platform","version":"{}"}}]}}}}}}"#,
        workspace_json(),
        "d".repeat(64)
    )
}

fn switcher_roles_body() -> String {
    format!(
        r#"{{"data":{{"user":{{"id":"user-1","name":"Ada","email":"ada@example.test"}},"workspaces":[{}],"workspace":{},"roles":[{{"id":"as-1","label":"Finance","version":3,"selected":true}},{{"id":"as-2","label":"Platform","version":"{}","selected":false}}],"revision":7,"provider":null}}}}"#,
        workspace_json_with_key("https://x.test/launch?a=1&b=2"),
        workspace_json_with_key("https://x.test/launch?a=1&b=2"),
        "e".repeat(64)
    )
}

#[test]
fn switcher_context_reads_exact_route_and_parses_provider() {
    let rec = Rec::new(200, &switcher_body());
    let got = run(port(rec.clone()).get_switcher_context(None)).expect("switcher");
    assert_eq!(
        got.user,
        SwitcherUser {
            id: "user-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
        }
    );
    assert_eq!(got.workspaces.len(), 1);
    assert_eq!(got.workspaces[0].key, "https://acme.example.test/launch");
    assert_eq!(got.workspaces[0].branch, None);
    assert_eq!(got.workspaces[0].product_id, "operations");
    assert_eq!(got.workspace, None);
    assert!(got.roles.is_empty());
    assert_eq!(got.revision, 0);
    assert_eq!(
        got.provider,
        Some(ProviderContext {
            account_key: "user-1".to_owned(),
            context_key: "ctx-1".to_owned(),
            selected_id: "choice-1".to_owned(),
            revision: 4,
            choices: vec![erpx_account_product_ui::port::ProviderChoice {
                id: "choice-1".to_owned(),
                label: "Platform".to_owned(),
                version: "d".repeat(64),
            }],
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/switcher-context"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn switcher_context_with_workspace_escapes_key_and_parses_roles() {
    let rec = Rec::new(200, &switcher_roles_body());
    let got = run(port(rec.clone()).get_switcher_context(Some("https://x.test/launch?a=1&b=2")))
        .expect("switcher roles");
    assert_eq!(
        got.workspace.as_ref().map(|w| w.key.as_str()),
        Some("https://x.test/launch?a=1&b=2")
    );
    assert_eq!(got.workspaces[0].key, "https://x.test/launch?a=1&b=2");
    assert_eq!(
        got.roles,
        vec![
            SwitcherRole {
                id: "as-1".to_owned(),
                label: "Finance".to_owned(),
                version: RoleVersion::Number(3),
                selected: true,
            },
            SwitcherRole {
                id: "as-2".to_owned(),
                label: "Platform".to_owned(),
                version: RoleVersion::Text("e".repeat(64)),
                selected: false,
            },
        ]
    );
    assert_eq!(got.revision, 7);
    assert_eq!(got.provider, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/switcher-context?workspace=https%3A%2F%2Fx.test%2Flaunch%3Fa%3D1%26b%3D2"
    );
}

#[test]
fn switcher_context_preserves_denied_not_found_and_transport() {
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
        );
        assert_eq!(
            run(port(denied).get_switcher_context(None)),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).get_switcher_context(None)),
        Err(AccountError::NotFound)
    );
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).get_switcher_context(None)),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn switcher_context_rejects_malformed_bodies_and_duplicates() {
    let duplicate_workspace = format!(
        r#"{{"data":{{"user":{{"id":"u","name":"n","email":"e@x.test"}},"workspaces":[{},{}],"workspace":null,"roles":[],"revision":0,"provider":null}}}}"#,
        workspace_json(),
        workspace_json()
    );
    let bad_version = switcher_roles_body().replace(r#""version":3"#, r#""version":0"#);
    let upper_version = switcher_roles_body().replace(&"e".repeat(64), &"E".repeat(64));
    for body in [
        "not json".to_owned(),
        r#"{"data":{"user":{"id":"u","name":"n","email":"e@x.test"}}}"#.to_owned(),
        r#"{"data":{"user":{"id":"u","name":"n"},"workspaces":[],"workspace":null,"roles":[],"revision":0,"provider":null}}"#.to_owned(),
        r#"{"data":{"user":{"id":"u","name":"n","email":"e@x.test"},"workspaces":[],"workspace":null,"roles":[],"revision":-1,"provider":null}}"#.to_owned(),
        r#"{"data":{"user":{"id":"u","name":"n","email":"e@x.test"},"workspaces":[],"workspace":null,"roles":[],"revision":0}}"#.to_owned(),
        duplicate_workspace,
        bad_version,
        upper_version,
    ] {
        let rec = Rec::new(200, &body);
        let got = run(port(rec).get_switcher_context(None));
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn switcher_context_rejects_unusable_workspace_keys_without_transport() {
    let long = "w".repeat(4097);
    for key in ["", "bad\nkey", long.as_str()] {
        let rec = Rec::new(200, &switcher_body());
        let got = run(port(rec.clone()).get_switcher_context(Some(key)));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{key:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{key:?}");
    }
}

#[test]
fn switcher_context_pins_reply_identity_through_transport() {
    let key_a = "https://acme.example.test/launch";
    let row_a = workspace_json();
    let row_b = workspace_json_with_key("https://x.test/launch?a=1&b=2");
    let role = r#"{"id":"as-1","label":"Finance","version":3,"selected":true}"#;
    let body = |workspaces: &str, selected: &str, roles: &str, revision: u64| {
        format!(
            r#"{{"data":{{"user":{{"id":"user-1","name":"Ada","email":"ada@example.test"}},"workspaces":[{workspaces}],"workspace":{selected},"roles":[{roles}],"revision":{revision},"provider":null}}}}"#
        )
    };
    let malformed = || {
        AccountError::Unavailable("malformed role context in Account response".to_owned())
    };
    let rec = Rec::new(200, &body(&format!("{row_a},{row_b}"), &row_b, role, 7));
    assert_eq!(
        run(port(rec.clone()).get_switcher_context(Some(key_a))),
        Err(malformed())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/switcher-context?workspace=https%3A%2F%2Facme.example.test%2Flaunch"
    );
    let rec = Rec::new(200, &body(&row_a, &row_b, "", 7));
    assert_eq!(
        run(port(rec.clone()).get_switcher_context(None)),
        Err(malformed())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, &body(&row_a, "null", role, 7));
    assert_eq!(
        run(port(rec.clone()).get_switcher_context(Some(key_a))),
        Err(malformed())
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, &body(&row_a, "null", "", 0));
    let got = run(port(rec).get_switcher_context(Some("https://gone.example.test/launch")))
        .expect("stale selection clears");
    assert_eq!(got.workspace, None);
    assert!(got.roles.is_empty());
}

fn role_selection() -> RoleSelection {
    RoleSelection {
        workspace_key: "https://acme.example.test/launch".to_owned(),
        assignment_id: "as-1".to_owned(),
        revision: 7,
        version: RoleVersion::Number(3),
        account_key: "user-1".to_owned(),
        key: "role-test-key-1".to_owned(),
    }
}

#[test]
fn select_role_posts_exact_route_body_and_key() {
    let rec = Rec::new(200, r#"{"data":{"href":"/operations"}}"#);
    let got = run(port(rec.clone()).select_role(&role_selection()));
    assert_eq!(
        got,
        Ok(RoleSelected {
            href: Some("/operations".to_owned())
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/role-selection"
    );
    for fragment in [
        "\"workspaceKey\":\"https://acme.example.test/launch\"",
        "\"assignmentId\":\"as-1\"",
        "\"revision\":7",
        "\"version\":3",
        "\"accountKey\":\"user-1\"",
    ] {
        assert!(calls[0].0.contains(fragment), "{}: {fragment}", calls[0].0);
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("role-test-key-1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let null_href = Rec::new(200, r#"{"data":{"href":null}}"#);
    assert_eq!(
        run(port(null_href).select_role(&role_selection())),
        Ok(RoleSelected { href: None })
    );
}

#[test]
fn select_role_posts_text_version_for_provider_choices() {
    let rec = Rec::new(200, r#"{"data":{"href":"/provider"}}"#);
    let mut input = role_selection();
    input.workspace_key = "provider".to_owned();
    input.version = RoleVersion::Text("e".repeat(64));
    let got = run(port(rec.clone()).select_role(&input)).expect("select provider");
    assert_eq!(got.href.as_deref(), Some("/provider"));
    let calls = rec.calls();
    assert!(
        calls[0]
            .0
            .contains(&format!(r#""version":"{}""#, "e".repeat(64))),
        "{}",
        calls[0].0
    );
}

#[test]
fn provider_choices_capture_seed_cas_and_post_selected_choice() {
    let parsed =
        run(port(Rec::new(200, &switcher_body())).get_switcher_context(None)).expect("switcher");
    let seed = parsed.provider.expect("provider seed");
    assert_eq!(
        provider_selection(&seed, &seed.choices[0]).assignment_id,
        "choice-1"
    );
    let provider = ProviderContext {
        account_key: "user-1".to_owned(),
        context_key: "ctx-1".to_owned(),
        selected_id: "choice-1".to_owned(),
        revision: 4,
        choices: vec![
            ProviderChoice {
                id: "choice-1".to_owned(),
                label: "Platform".to_owned(),
                version: "d".repeat(64),
            },
            ProviderChoice {
                id: "choice-2".to_owned(),
                label: "Auditor".to_owned(),
                version: "f".repeat(64),
            },
        ],
    };
    let selected = provider_row(&provider, &provider.choices[0]);
    assert_eq!(selected.sub, "Selected");
    assert_eq!(selected.amount, "d".repeat(64));
    let available = provider_row(&provider, &provider.choices[1]);
    assert_eq!(available.title, "Auditor");
    assert_eq!(available.sub, "Available");
    assert_eq!(
        provider_selection(&provider, &provider.choices[1]),
        RoleSelection {
            workspace_key: "provider".to_owned(),
            assignment_id: "choice-2".to_owned(),
            revision: 4,
            version: RoleVersion::Text("f".repeat(64)),
            account_key: "user-1".to_owned(),
            key: String::new(),
        }
    );
    let rec = Rec::new(200, r#"{"data":{"href":"/provider"}}"#);
    let mut input = provider_selection(&provider, &provider.choices[1]);
    input.key = "provider-test-key-1".to_owned();
    let got = run(port(rec.clone()).select_role(&input)).expect("select provider choice");
    assert_eq!(got.href.as_deref(), Some("/provider"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/role-selection"
    );
    for fragment in [
        "\"workspaceKey\":\"provider\"",
        "\"assignmentId\":\"choice-2\"",
        "\"revision\":4",
        "\"accountKey\":\"user-1\"",
    ] {
        assert!(calls[0].0.contains(fragment), "{}: {fragment}", calls[0].0);
    }
    assert!(
        calls[0]
            .0
            .contains(&format!(r#""version":"{}""#, "f".repeat(64))),
        "{}",
        calls[0].0
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("provider-test-key-1")
    );
}

#[test]
fn select_role_preserves_conflict_denied_and_malformed() {
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your workspace access changed."}}"#,
    );
    assert_eq!(
        run(port(conflict).select_role(&role_selection())),
        Err(AccountError::Conflict(
            "Your workspace access changed.".to_owned()
        ))
    );
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Select a role in this application."}}"#,
    );
    assert_eq!(
        run(port(denied).select_role(&role_selection())),
        Err(AccountError::Unauthorized)
    );
    let invalid = Rec::new(
        422,
        r#"{"error":{"code":"VALIDATION_FAILED","message":"Select a current assigned role."}}"#,
    );
    assert_eq!(
        run(port(invalid).select_role(&role_selection())),
        Err(AccountError::Invalid(
            "Select a current assigned role.".to_owned()
        ))
    );
    for body in [r#"{"data":{}}"#, r#"{"data":{"href":""}}"#, "not json"] {
        let rec = Rec::new(200, body);
        assert!(matches!(
            run(port(rec).select_role(&role_selection())),
            Err(AccountError::Unavailable(_))
        ));
    }
}

#[test]
fn select_role_retry_after_denied_reuses_selection_and_key_without_duplicate() {
    let seq = SeqRec::new(vec![
        Ok((
            403,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Select a role in this application."}}"#
                .to_owned(),
        )),
        Ok((200, r#"{"data":{"href":"/operations"}}"#.to_owned())),
    ]);
    let http = HttpAccountPort::new(
        "https://account.example.test",
        stale_headers(),
        seq.clone(),
    );
    let input = role_selection();
    let first = run(http.select_role(&input));
    assert_eq!(first, Err(AccountError::Unauthorized));
    assert!(retryable(&AccountError::Unauthorized));
    assert!(!clears_attempt(&AccountError::Unauthorized));
    let second = run(http.select_role(&input));
    assert_eq!(
        second,
        Ok(RoleSelected {
            href: Some("/operations".to_owned())
        })
    );
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[1].1,
        "https://account.example.test/api/v1/account/role-selection"
    );
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("role-test-key-1")
    );
    for fragment in [
        "\"workspaceKey\":\"https://acme.example.test/launch\"",
        "\"assignmentId\":\"as-1\"",
        "\"revision\":7",
        "\"version\":3",
        "\"accountKey\":\"user-1\"",
    ] {
        assert!(calls[1].0.contains(fragment), "{}: {fragment}", calls[1].0);
    }
}

#[test]
fn select_role_rejects_invalid_inputs_without_a_transport_call() {
    let mut cases = Vec::new();
    let mut zero_version = role_selection();
    zero_version.version = RoleVersion::Number(0);
    cases.push(zero_version);
    let mut short_text = role_selection();
    short_text.version = RoleVersion::Text("e".repeat(63));
    cases.push(short_text);
    let mut upper_text = role_selection();
    upper_text.version = RoleVersion::Text("E".repeat(64));
    cases.push(upper_text);
    let mut negative_revision = role_selection();
    negative_revision.revision = -1;
    cases.push(negative_revision);
    let mut empty_workspace = role_selection();
    empty_workspace.workspace_key = String::new();
    cases.push(empty_workspace);
    let mut long_assignment = role_selection();
    long_assignment.assignment_id = "a".repeat(129);
    cases.push(long_assignment);
    let mut dotted_key = role_selection();
    dotted_key.key = "bad/key-123456".to_owned();
    cases.push(dotted_key);
    let mut short_key = role_selection();
    short_key.key = "short".to_owned();
    cases.push(short_key);
    for input in cases {
        let rec = Rec::new(200, r#"{"data":{"href":"/x"}}"#);
        let got = run(port(rec.clone()).select_role(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{input:?}");
    }
}

#[test]
fn first_admin_fails_closed_without_a_transport_call() {
    let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
    let got = run(
        port(rec.clone()).create_first_administrator(&FirstAdminInput {
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
            password: "password123456".to_owned(),
        }),
    );
    assert_eq!(
        got,
        Err(AccountError::Unavailable(
            "First administrator bootstrap runs from the operator CLI (erpx-server first-admin); no browser command exists."
                .to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 0);
}

#[test]
fn switcher_and_first_admin_screen_helpers_follow_server_shapes() {
    let workspace = SwitcherWorkspace {
        key: "https://acme.example.test/launch".to_owned(),
        label: "Acme · Operations".to_owned(),
        kind: "work".to_owned(),
        holding: "Acme".to_owned(),
        company: "Operations Co".to_owned(),
        workspace: "Operations".to_owned(),
        branch: None,
        product_id: "operations".to_owned(),
        company_id: "co-1".to_owned(),
        target: "/launch".to_owned(),
    };
    let row = workspace_row(&workspace);
    assert_eq!(row.title, "Acme · Operations");
    assert_eq!(
        row.sub,
        "work · Acme · Operations Co · Operations · operations"
    );
    assert_eq!(row.amount, "/launch");
    let role = SwitcherRole {
        id: "as-1".to_owned(),
        label: "Finance".to_owned(),
        version: RoleVersion::Number(3),
        selected: true,
    };
    let role_line = role_row(&role);
    assert_eq!(role_line.sub, "Selected");
    assert_eq!(role_line.amount, "3");
    let mut available = role.clone();
    available.selected = false;
    available.version = RoleVersion::Text("e".repeat(64));
    let available_line = role_row(&available);
    assert_eq!(available_line.sub, "Available");
    assert_eq!(available_line.amount, "e".repeat(64));
    assert_eq!(
        role_selected_line(&RoleSelected {
            href: Some("/provider".to_owned())
        }),
        "Role selected. Continue: /provider"
    );
    assert_eq!(
        role_selected_line(&RoleSelected { href: None }),
        "Role selected. Return to your workspace to continue."
    );
    assert_eq!(
        first_admin_created_line(&CreatedFirstAdmin {
            user_id: "usr_first_admin_1".to_owned(),
            assignment_id: "as-first".to_owned(),
            created_at: 1_800_000_000_000,
        }),
        "First administrator created for assignment as-first."
    );
    let _ = SwitcherContext {
        user: SwitcherUser {
            id: "user-1".to_owned(),
            name: "Ada".to_owned(),
            email: "ada@example.test".to_owned(),
        },
        workspaces: vec![workspace],
        workspace: None,
        roles: vec![role],
        revision: 7,
        provider: None,
    };
}

#[test]
fn first_admin_issue_mirrors_server_name_email_and_password_rules() {
    let ok_password = "password1234";
    assert_eq!(
        first_admin_issue("Ada", "ada@example.test", ok_password, ok_password),
        None
    );
    assert_eq!(
        first_admin_issue(
            "  Ada  ",
            " ADA+tag@Sub.Example.Test ",
            ok_password,
            ok_password
        ),
        None
    );
    assert_eq!(
        first_admin_issue("", "ada@example.test", ok_password, ok_password),
        Some("Enter a name of at most 100 characters.".to_owned())
    );
    assert!(
        first_admin_issue(
            &"n".repeat(101),
            "ada@example.test",
            ok_password,
            ok_password
        )
        .is_some()
    );
    assert!(
        first_admin_issue(
            "Ada\nLovelace",
            "ada@example.test",
            ok_password,
            ok_password
        )
        .is_some()
    );
    for email in [
        "",
        "ada",
        "ada@@example.test",
        "ada@example",
        "ada@example.t",
        "ada@example.12",
        "ada..x@example.test",
        ".ada@example.test",
        "ada.@example.test",
        "ada@-example.test",
        "ada@exam ple.test",
        "ád@example.test",
    ] {
        assert_eq!(
            first_admin_issue("Ada", email, ok_password, ok_password),
            Some("Enter a valid email address.".to_owned()),
            "{email}"
        );
    }
    assert_eq!(
        first_admin_issue("Ada", "ada@example.test", ok_password, "password1235"),
        Some("Passwords must match.".to_owned())
    );
    assert_eq!(
        first_admin_issue("Ada", "ada@example.test", "short", "short"),
        Some("Use at least 12 characters.".to_owned())
    );
    let emoji = "😀".repeat(6);
    assert_eq!(
        first_admin_issue("Ada", "ada@example.test", &emoji, &emoji),
        None
    );
    let long = "p".repeat(129);
    assert_eq!(
        first_admin_issue("Ada", "ada@example.test", &long, &long),
        Some("Use a password of at most 128 characters.".to_owned())
    );
    let key = mint_key("account-role-selection", &["w", "a", "u"]).expect("key");
    assert_eq!(key.len(), 72);
}

fn profile_save() -> ProfileSave {
    ProfileSave {
        account_key: "a".repeat(64),
        name: "  Ada Lovelace  ".to_owned(),
        expected_name: "Ada".to_owned(),
        language: "th".to_owned(),
        appearance: "dark".to_owned(),
        expected_version: 0,
        key: "erpx-v1-0123456789abcdef0123456789abcdef".to_owned(),
    }
}

const PROFILE_SAVED_BODY: &str = r#"{"data":{"name":"Ada Lovelace","email":"ada@example.test","preferences":{"language":"th","appearance":"dark","version":1}}}"#;

#[test]
fn save_profile_patches_exact_route_body_and_headers() {
    let rec = Rec::new(200, PROFILE_SAVED_BODY);
    let got = run(port(rec.clone()).save_profile(&profile_save()));
    assert_eq!(
        got,
        Ok(Profile {
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            language: "th".to_owned(),
            appearance: "dark".to_owned(),
            version: 1,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/profile"
    );
    let account_fragment = format!("\"accountKey\":\"{}\"", "a".repeat(64));
    for fragment in [
        account_fragment.as_str(),
        "\"name\":\"Ada Lovelace\"",
        "\"expectedName\":\"Ada\"",
        "\"language\":\"th\"",
        "\"appearance\":\"dark\"",
        "\"expectedVersion\":0",
    ] {
        assert!(calls[0].0.contains(fragment), "{}: {fragment}", calls[0].0);
    }
    assert!(calls[0].0.starts_with("PATCH {"), "{}", calls[0].0);
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn save_profile_preserves_conflict_denied_invalid_and_transport() {
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"ACCOUNT_PREFERENCES_CHANGED","message":"Your account settings changed. Reload and review the current settings."}}"#,
    );
    assert_eq!(
        run(port(conflict).save_profile(&profile_save())),
        Err(AccountError::Conflict(
            "Your account settings changed. Reload and review the current settings.".to_owned()
        ))
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use ERPX Account to change your settings."}}"#,
        );
        assert_eq!(
            run(port(denied).save_profile(&profile_save())),
            Err(AccountError::Unauthorized)
        );
    }
    let invalid = Rec::new(
        422,
        r#"{"error":{"code":"INVALID_ACCOUNT_PREFERENCES","message":"Review your name, language and theme."}}"#,
    );
    assert_eq!(
        run(port(invalid).save_profile(&profile_save())),
        Err(AccountError::Invalid(
            "Review your name, language and theme.".to_owned()
        ))
    );
    let down = Rec::new(
        503,
        r#"{"error":{"code":"ACCOUNT_PREFERENCES_FAILED","message":"Your account settings could not be saved."}}"#,
    );
    assert_eq!(
        run(port(down).save_profile(&profile_save())),
        Err(AccountError::Unavailable(
            "Your account settings could not be saved.".to_owned()
        ))
    );
    let broken = Rec::down("connection refused");
    assert_eq!(
        run(port(broken).save_profile(&profile_save())),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn save_profile_rejects_malformed_bodies_without_fabricating_fields() {
    for body in [
        "not json",
        r#"{"data":{}}"#,
        r#"{"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":-1}}}"#,
        r#"{"data":{"name":"","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":1}}}"#,
    ] {
        let rec = Rec::new(200, body);
        let got = run(port(rec).save_profile(&profile_save()));
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn save_profile_rejects_invalid_inputs_without_a_transport_call() {
    let mut cases = Vec::new();
    let mut upper_key = profile_save();
    upper_key.account_key = "A".repeat(64);
    cases.push(upper_key);
    let mut short_key = profile_save();
    short_key.account_key = "a".repeat(63);
    cases.push(short_key);
    let mut blank_name = profile_save();
    blank_name.name = "   ".to_owned();
    cases.push(blank_name);
    let mut control_name = profile_save();
    control_name.name = "Ada\u{1f}Lovelace".to_owned();
    cases.push(control_name);
    let mut long_name = profile_save();
    long_name.name = "n".repeat(161);
    cases.push(long_name);
    let mut long_expected = profile_save();
    long_expected.expected_name = "n".repeat(161);
    cases.push(long_expected);
    let mut bad_language = profile_save();
    bad_language.language = "fr".to_owned();
    cases.push(bad_language);
    let mut bad_appearance = profile_save();
    bad_appearance.appearance = "sepia".to_owned();
    cases.push(bad_appearance);
    let mut negative_version = profile_save();
    negative_version.expected_version = -1;
    cases.push(negative_version);
    let mut huge_version = profile_save();
    huge_version.expected_version = 9_007_199_254_740_992;
    cases.push(huge_version);
    for input in cases {
        let rec = Rec::new(200, PROFILE_SAVED_BODY);
        let got = run(port(rec.clone()).save_profile(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{input:?}");
    }
}

#[test]
fn profile_screen_helpers_mirror_save_rules() {
    assert_eq!(profile_issue("Ada", "en", "system"), None);
    assert_eq!(profile_issue("  Ada Lovelace  ", "th", "dark"), None);
    for (name, language, appearance) in [
        ("", "en", "system"),
        ("   ", "en", "system"),
        ("Ada\nLovelace", "en", "system"),
        ("Ada", "fr", "system"),
        ("Ada", "en", "sepia"),
    ] {
        assert_eq!(
            profile_issue(name, language, appearance),
            Some("Review your name, language and theme.".to_owned()),
            "{name:?} {language} {appearance}"
        );
    }
    let long = "n".repeat(161);
    assert!(profile_issue(&long, "en", "system").is_some());
    assert_eq!(
        profile_saved_line(&Profile {
            name: "Ada Lovelace".to_owned(),
            email: "ada@example.test".to_owned(),
            language: "th".to_owned(),
            appearance: "dark".to_owned(),
            version: 1,
        }),
        "Profile saved. Preferences version 1."
    );
}

const QUICK_KEY: &str = "quick-test-key-0001";

fn quick_save(pins: Option<Vec<String>>) -> QuickSave {
    QuickSave {
        area: QuickArea::MyAccess,
        from: None,
        pinned_ids: pins,
        expected_version: 1,
        key: QUICK_KEY.to_owned(),
    }
}

fn item_ids(items: &[QuickItem]) -> Vec<&str> {
    items.iter().map(|item| item.id).collect()
}

#[test]
fn quick_reads_exact_routes_per_area() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["roles"],"version":2}}"#);
    let got = run(port(rec.clone()).get_quick_access(QuickArea::MyAccess, None));
    assert_eq!(
        got,
        Ok(QuickAccess {
            pinned_ids: Some(vec!["roles".to_owned()]),
            version: 2,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/quick-access/my-access"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":null,"version":0}}"#);
    let got = run(port(rec.clone()).get_quick_access(QuickArea::Security, None));
    assert_eq!(
        got,
        Ok(QuickAccess {
            pinned_ids: None,
            version: 0,
        })
    );
    assert_eq!(
        rec.calls()[0].1,
        "https://account.example.test/api/v1/account/quick-access/security"
    );
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["access"],"version":1}}"#);
    let got = run(port(rec.clone()).get_quick_access(
        QuickArea::WorkRole,
        Some("/holdings/acme/branches/east?tab=roles"),
    ));
    assert!(got.is_ok());
    assert_eq!(
        rec.calls()[0].1,
        "https://account.example.test/api/v1/account/quick-access/work-role?from=%2Fholdings%2Facme%2Fbranches%2Feast%3Ftab%3Droles"
    );
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":[],"version":0}}"#);
    assert!(
        run(port(rec.clone()).get_quick_access(QuickArea::MyAccess, Some("/holdings/acme")))
            .is_ok()
    );
    assert_eq!(
        rec.calls()[0].1,
        "https://account.example.test/api/v1/account/quick-access/my-access"
    );
}

#[test]
fn quick_read_rejects_malformed_bodies_without_fabricating_pins() {
    let long_pin = "p".repeat(201);
    let bodies = [
        "not json".to_owned(),
        r#"{"result":{}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles"]}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles"],"version":1,"extra":true}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles"],"version":-1}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles"],"version":1.5}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles"],"version":"1"}}"#.to_owned(),
        r#"{"data":{"pinnedIds":"roles","version":1}}"#.to_owned(),
        r#"{"data":{"pinnedIds":[1],"version":1}}"#.to_owned(),
        r#"{"data":{"pinnedIds":[""],"version":1}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["roles","roles"],"version":1}}"#.to_owned(),
        r#"{"data":{"pinnedIds":["a","b","c","d","e","f","g"],"version":1}}"#.to_owned(),
        format!(r#"{{"data":{{"pinnedIds":["{long_pin}"],"version":1}}}}"#),
    ];
    for body in bodies {
        let rec = Rec::new(200, &body);
        let got = run(port(rec).get_quick_access(QuickArea::MyAccess, None));
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn quick_read_preserves_denied_not_found_and_transport_semantics() {
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
        );
        assert_eq!(
            run(port(denied).get_quick_access(QuickArea::Security, None)),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Unknown account area."}}"#,
    );
    assert_eq!(
        run(port(missing).get_quick_access(QuickArea::MyAccess, None)),
        Err(AccountError::NotFound)
    );
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).get_quick_access(QuickArea::MyAccess, None)),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn quick_save_posts_exact_body_key_and_route() {
    let rec = Rec::new(
        200,
        r#"{"data":{"pinnedIds":["roles","security"],"version":2}}"#,
    );
    let input = quick_save(Some(vec!["roles".to_owned(), "security".to_owned()]));
    let got = run(port(rec.clone()).save_quick_access(&input));
    assert_eq!(
        got,
        Ok(QuickAccess {
            pinned_ids: Some(vec!["roles".to_owned(), "security".to_owned()]),
            version: 2,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "method: {}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/quick-access/my-access"
    );
    for fragment in [
        "\"pinnedIds\":[\"roles\",\"security\"]",
        "\"expectedVersion\":1",
    ] {
        assert!(calls[0].0.contains(fragment), "{}: {fragment}", calls[0].0);
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("quick-test-key-0001")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn quick_save_null_pins_round_trip_and_reply_mismatch_fails_closed() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":null,"version":2}}"#);
    let got = run(port(rec.clone()).save_quick_access(&quick_save(None)));
    assert_eq!(
        got,
        Ok(QuickAccess {
            pinned_ids: None,
            version: 2,
        })
    );
    assert!(
        rec.calls()[0].0.contains("\"pinnedIds\":null"),
        "{}",
        rec.calls()[0].0
    );
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["security"],"version":2}}"#);
    let input = quick_save(Some(vec!["roles".to_owned()]));
    assert!(matches!(
        run(port(rec).save_quick_access(&input)),
        Err(AccountError::Unavailable(_))
    ));
    let rec = Rec::new(
        409,
        r#"{"error":{"code":"VERSION_CONFLICT","message":"Refresh quick access."}}"#,
    );
    match run(port(rec).save_quick_access(&quick_save(None))) {
        Err(AccountError::Conflict(message)) => assert_eq!(message, "Refresh quick access."),
        other => panic!("expected conflict, got {other:?}"),
    }
}

#[test]
fn quick_save_work_role_sends_from_and_gates_without_transport() {
    let rec = Rec::new(200, r#"{"data":{"pinnedIds":["access"],"version":2}}"#);
    let mut input = quick_save(Some(vec!["access".to_owned()]));
    input.area = QuickArea::WorkRole;
    input.from = Some("/holdings/acme".to_owned());
    assert!(run(port(rec.clone()).save_quick_access(&input)).is_ok());
    assert_eq!(
        rec.calls()[0].1,
        "https://account.example.test/api/v1/account/quick-access/work-role?from=%2Fholdings%2Facme"
    );
    for from in [
        None,
        Some(""),
        Some("/my-access"),
        Some("/holdings/"),
        Some("/holdings//x"),
        Some("/holdings/ac me"),
    ] {
        let rec = Rec::new(200, r#"{"data":{"pinnedIds":[],"version":0}}"#);
        let mut input = quick_save(Some(Vec::new()));
        input.area = QuickArea::WorkRole;
        input.from = from.map(str::to_owned);
        assert_eq!(
            run(port(rec.clone()).save_quick_access(&input)),
            Err(AccountError::Invalid(
                "Select a current workspace to save your shortcuts.".to_owned()
            )),
            "from={from:?}"
        );
        assert_eq!(
            run(port(rec.clone()).get_quick_access(QuickArea::WorkRole, from)),
            Err(AccountError::Invalid(
                "Select a current workspace to save your shortcuts.".to_owned()
            )),
            "from={from:?}"
        );
        assert_eq!(rec.calls().len(), 0, "from={from:?}");
    }
}

#[test]
fn quick_save_rejects_invalid_inputs_without_a_transport_call() {
    let mut cases = Vec::new();
    let mut bad_key = quick_save(None);
    bad_key.key = "short".to_owned();
    cases.push(bad_key);
    let mut spaced_key = quick_save(None);
    spaced_key.key = "has space key".to_owned();
    cases.push(spaced_key);
    let mut negative = quick_save(None);
    negative.expected_version = -1;
    cases.push(negative);
    let mut huge = quick_save(None);
    huge.expected_version = 9_007_199_254_740_992;
    cases.push(huge);
    cases.push(quick_save(Some(
        (0..7).map(|index| format!("pin-{index}")).collect(),
    )));
    cases.push(quick_save(Some(vec![
        "roles".to_owned(),
        "roles".to_owned(),
    ])));
    cases.push(quick_save(Some(vec![String::new()])));
    cases.push(quick_save(Some(vec!["p".repeat(201)])));
    for input in cases {
        let rec = Rec::new(200, r#"{"data":{"pinnedIds":null,"version":2}}"#);
        let got = run(port(rec.clone()).save_quick_access(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{input:?}");
    }
}

#[test]
fn quick_from_gate_matches_work_role_scope_only() {
    for from in [
        "/holdings/acme",
        "/holdings/acme/branches/east",
        "/holdings/acme?tab=roles",
        "/holdings/acme#roles",
    ] {
        assert!(quick_from_ok(QuickArea::WorkRole, Some(from)), "{from}");
    }
    for from in [
        "",
        "/my-access",
        "holdings/acme",
        "/Holdings/acme",
        "/holdings/",
        "/holdings/?tab=roles",
        "/holdings//branches/east",
        "/holdings/ac me",
        "/holdings/acme\t",
        "/holdings\\acme",
        "/holdings/acme\\x",
        "/holdings/acme%2f..%2fsecret",
        "/holdings/acme%5cevil",
        "/holdings/acme%01",
    ] {
        assert!(!quick_from_ok(QuickArea::WorkRole, Some(from)), "{from:?}");
    }
    assert!(!quick_from_ok(QuickArea::WorkRole, None));
    assert!(quick_from_ok(QuickArea::MyAccess, None));
    assert!(quick_from_ok(QuickArea::Security, Some("anything")));
}

#[test]
fn quick_catalogue_matches_account_areas_and_facts() {
    assert_eq!(
        item_ids(&quick_items(QuickArea::MyAccess, false, false)),
        vec!["roles", "security"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::MyAccess, true, true)),
        vec!["roles", "security", "workspace"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::Security, false, true)),
        vec!["authenticator", "access"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::Security, true, false)),
        vec!["authenticator", "access", "workspace"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::WorkRole, false, false)),
        vec!["access", "security"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::WorkRole, false, true)),
        vec!["choose-role", "access", "security"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::WorkRole, true, false)),
        vec!["workspaces", "access", "security"]
    );
    assert_eq!(
        item_ids(&quick_items(QuickArea::WorkRole, true, true)),
        vec!["choose-role", "workspaces", "access", "security"]
    );
    let roles = quick_items(QuickArea::MyAccess, true, false);
    assert_eq!(roles[0].title, "Roles & permissions");
    assert_eq!(roles[0].desc, Some("Review your current assignments"));
    assert_eq!(roles[0].href, "/my-access?widget=account-roles");
    assert_eq!(roles[2].title, "Open workspace");
    assert_eq!(roles[2].desc, None);
    assert_eq!(roles[2].href, "/");
    let work_role = quick_items(QuickArea::WorkRole, true, true);
    assert_eq!(work_role[0].href, "#role-picker");
    assert_eq!(work_role[1].desc, None);
    assert_eq!(work_role[3].desc, None);
}

#[test]
fn quick_screen_helpers_toggle_validate_and_report() {
    let none: Vec<String> = Vec::new();
    assert_eq!(toggle_pin(&none, "roles"), vec!["roles".to_owned()]);
    assert_eq!(
        toggle_pin(&["roles".to_owned()], "roles"),
        Vec::<String>::new()
    );
    let full: Vec<String> = (0..6).map(|index| format!("pin-{index}")).collect();
    assert_eq!(toggle_pin(&full, "extra"), full);
    let mut five = full.clone();
    five.remove(0);
    assert_eq!(toggle_pin(&five, "extra").len(), 6);
    assert!(!quick_dirty(&full, &full));
    let mut reordered = full.clone();
    reordered.reverse();
    assert!(quick_dirty(&full, &reordered));
    let items = quick_items(QuickArea::MyAccess, true, false);
    assert_eq!(quick_issue(&["roles".to_owned()], &items), None);
    assert_eq!(quick_issue(&none, &items), None);
    assert_eq!(
        quick_issue(&["missing".to_owned()], &items),
        Some("Review your selected shortcuts.".to_owned())
    );
    assert_eq!(
        quick_issue(&["roles".to_owned(), "roles".to_owned()], &items),
        Some("Review your selected shortcuts.".to_owned())
    );
    assert_eq!(
        quick_issue(&[String::new()], &items),
        Some("Review your selected shortcuts.".to_owned())
    );
    assert_eq!(
        quick_issue(
            &(0..7)
                .map(|index| format!("pin-{index}"))
                .collect::<Vec<_>>(),
            &items
        ),
        Some("Choose at most 6 shortcuts.".to_owned())
    );
    assert_eq!(
        quick_pins(&QuickAccess {
            pinned_ids: None,
            version: 0,
        }),
        Vec::<String>::new()
    );
    assert_eq!(
        quick_pins(&QuickAccess {
            pinned_ids: Some(vec!["roles".to_owned()]),
            version: 1,
        }),
        vec!["roles".to_owned()]
    );
    assert_eq!(
        quick_saved_line(&QuickAccess {
            pinned_ids: None,
            version: 3,
        }),
        "Shortcuts saved. Version 3."
    );
    let roles_row = quick_row(&items[0]);
    assert_eq!(roles_row.id, "roles");
    assert_eq!(roles_row.title, "Roles & permissions");
    assert_eq!(roles_row.sub, "Review your current assignments");
    assert_eq!(roles_row.amount, "/my-access?widget=account-roles");
    let workspace_row = quick_row(&items[2]);
    assert_eq!(workspace_row.sub, "/");
    assert_eq!(workspace_row.amount, "/");
}

const MFA_SECRET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

fn enrollment_uri(secret: &str) -> String {
    format!("otpauth://totp/ERPX:Ada?secret={secret}&issuer=ERPX&algorithm=SHA1&digits=6&period=30")
}

fn enrollment_body(secret: &str, uri: &str) -> String {
    format!(r#"{{"data":{{"secret":"{secret}","uri":"{uri}"}}}}"#)
}

fn mfa_key() -> String {
    "erpx-v1-0123456789abcdef0123456789abcdef".to_owned()
}

fn enroll_input() -> MfaEnrollInput {
    MfaEnrollInput { key: mfa_key() }
}

fn verify_input(code: &str) -> MfaVerifyInput {
    MfaVerifyInput {
        code: code.to_owned(),
        key: mfa_key(),
    }
}

#[test]
fn enroll_posts_empty_body_and_parses_strict_receipt() {
    let uri = enrollment_uri(MFA_SECRET);
    let rec = Rec::new(200, &enrollment_body(MFA_SECRET, &uri));
    let got = run(port(rec.clone()).enroll_mfa(&enroll_input()));
    assert_eq!(
        got,
        Ok(MfaEnrollment {
            secret: MFA_SECRET.to_owned(),
            uri: uri.clone(),
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/iam/mfa/enroll"
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn enroll_rejects_malformed_receipts_without_fabricating_setup() {
    let uri = enrollment_uri(MFA_SECRET);
    let cases = [
        enrollment_body("short", &uri),
        enrollment_body(&MFA_SECRET.to_lowercase(), &uri),
        enrollment_body(MFA_SECRET, "https://example.test/setup"),
        enrollment_body(
            MFA_SECRET,
            &enrollment_uri("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
        ),
        enrollment_body(MFA_SECRET, &uri.replace("issuer=ERPX", "issuer=Other")),
        enrollment_body(MFA_SECRET, &uri.replace("digits=6", "digits=8")),
        enrollment_body(MFA_SECRET, &format!("{uri}&extra=1")),
        enrollment_body(MFA_SECRET, &uri.replace("&period=30", "")),
        enrollment_body(MFA_SECRET, &format!("{uri}#frag")),
        r#"{"data":{"secret":"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567"}}"#.to_owned(),
    ];
    for body in cases {
        let rec = Rec::new(200, &body);
        assert!(
            matches!(
                run(port(rec).enroll_mfa(&enroll_input())),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn enroll_preserves_denied_not_found_conflict_and_transport() {
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"REAUTHENTICATION_REQUIRED","message":"Sign in again."}}"#,
        );
        assert_eq!(
            run(port(denied).enroll_mfa(&enroll_input())),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).enroll_mfa(&enroll_input())),
        Err(AccountError::NotFound)
    );
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"MFA_ALREADY_ENABLED","message":"Authenticator is already enabled."}}"#,
    );
    assert_eq!(
        run(port(conflict).enroll_mfa(&enroll_input())),
        Err(AccountError::Conflict(
            "Authenticator is already enabled.".to_owned()
        ))
    );
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).enroll_mfa(&enroll_input())),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn enroll_same_key_reused_verbatim_on_retry() {
    let uri = enrollment_uri(MFA_SECRET);
    let rec = Rec::new(200, &enrollment_body(MFA_SECRET, &uri));
    let http = port(rec.clone());
    let input = enroll_input();
    let first = run(http.enroll_mfa(&input)).expect("first enroll");
    let second = run(http.enroll_mfa(&input)).expect("replay enroll");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
}

#[test]
fn enroll_rejects_bad_key_without_transport() {
    let uri = enrollment_uri(MFA_SECRET);
    let rec = Rec::new(200, &enrollment_body(MFA_SECRET, &uri));
    let got = run(port(rec.clone()).enroll_mfa(&MfaEnrollInput {
        key: "x".to_owned(),
    }));
    assert!(matches!(got, Err(AccountError::Invalid(_))));
    assert!(rec.calls().is_empty());
}

#[test]
fn verify_posts_exact_code_and_parses_receipt() {
    let rec = Rec::new(200, r#"{"data":{"verifiedUntil":1800000300000}}"#);
    let got = run(port(rec.clone()).verify_mfa(&verify_input("123456")));
    assert_eq!(
        got,
        Ok(MfaVerified {
            verified_until: 1_800_000_300_000,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {\"code\":\"123456\"}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/iam/mfa/verify"
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
}

#[test]
fn verify_rejects_unusable_codes_without_a_transport_call() {
    for code in ["", "12345", "1234567", "12345a", " 12345", "123 56"] {
        let rec = Rec::new(200, r#"{"data":{"verifiedUntil":1}}"#);
        let got = run(port(rec.clone()).verify_mfa(&verify_input(code)));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{code:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{code:?}");
    }
}

#[test]
fn verify_preserves_forbidden_conflict_and_malformed() {
    let forbidden = Rec::new(
        403,
        r#"{"error":{"code":"FRESH_MFA_REQUIRED","message":"Verify your authenticator."}}"#,
    );
    assert_eq!(
        run(port(forbidden).verify_mfa(&verify_input("123456"))),
        Err(AccountError::Unauthorized)
    );
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"MFA_CODE_REJECTED","message":"That code did not match."}}"#,
    );
    assert_eq!(
        run(port(conflict).verify_mfa(&verify_input("123456"))),
        Err(AccountError::Conflict(
            "That code did not match.".to_owned()
        ))
    );
    for body in [
        r#"{"data":{}}"#,
        r#"{"data":{"verifiedUntil":-1}}"#,
        r#"{"data":{"verifiedUntil":"1800000300000"}}"#,
        r#"{"data":{"verifiedUntil":1.5}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(port(rec).verify_mfa(&verify_input("123456"))),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn verify_same_key_reused_verbatim_on_retry() {
    let rec = Rec::new(200, r#"{"data":{"verifiedUntil":1800000300000}}"#);
    let http = port(rec.clone());
    let input = verify_input("123456");
    let first = run(http.verify_mfa(&input)).expect("first verify");
    let second = run(http.verify_mfa(&input)).expect("replay verify");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
}

#[test]
fn verify_rejects_bad_key_without_transport() {
    let rec = Rec::new(200, r#"{"data":{"verifiedUntil":1800000300000}}"#);
    let got = run(port(rec.clone()).verify_mfa(&MfaVerifyInput {
        code: "123456".to_owned(),
        key: "x".to_owned(),
    }));
    assert!(matches!(got, Err(AccountError::Invalid(_))));
    assert!(rec.calls().is_empty());
}

const EMERGENCY_ACTIVE_BODY: &str = r#"{"data":{"access":[{"companyId":"co-1","holdingSlug":"acme","scopeLabel":"Acme · co-1","reason":"Reviewed outage response drill","expiresAt":1800003600000},{"companyId":"platform","holdingSlug":null,"scopeLabel":"Platform administration","reason":"Reviewed platform recovery","expiresAt":1800003600000}],"unavailableScopes":["Missing · co-9"]}}"#;

fn sample_emergency_status() -> EmergencyStatus {
    EmergencyStatus {
        access: vec![
            EmergencyAccessRow {
                company_id: "co-1".to_owned(),
                holding_slug: Some("acme".to_owned()),
                scope_label: "Acme · co-1".to_owned(),
                reason: "Reviewed outage response drill".to_owned(),
                expires_at: 1_800_003_600_000,
            },
            EmergencyAccessRow {
                company_id: "platform".to_owned(),
                holding_slug: None,
                scope_label: "Platform administration".to_owned(),
                reason: "Reviewed platform recovery".to_owned(),
                expires_at: 1_800_003_600_000,
            },
        ],
        unavailable_scopes: vec!["Missing · co-9".to_owned()],
    }
}

#[test]
fn emergency_reads_exact_route_and_parses_rows_and_unavailable() {
    let rec = Rec::new(200, EMERGENCY_ACTIVE_BODY);
    let got = run(port(rec.clone()).get_emergency());
    assert_eq!(got, Ok(sample_emergency_status()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/iam/emergency/active"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn emergency_rejects_malformed_bodies_without_fabricating_access() {
    for body in [
        r#"{"data":{"access":[{"companyId":"co-1","holdingSlug":"acme","scopeLabel":"Acme","reason":"Reviewed outage","expiresAt":1},{"companyId":"co-1","holdingSlug":"acme","scopeLabel":"Acme","reason":"Reviewed outage","expiresAt":2}],"unavailableScopes":[]}}"#,
        r#"{"data":{"access":[],"unavailableScopes":"Missing"}}"#,
        r#"{"data":{"access":[{"companyId":"co-1","holdingSlug":"","scopeLabel":"Acme","reason":"Reviewed outage","expiresAt":1}],"unavailableScopes":[]}}"#,
        r#"{"data":{"access":[{"companyId":"co-1","holdingSlug":null,"scopeLabel":"Acme","reason":"Reviewed outage","expiresAt":"soon"}],"unavailableScopes":[]}}"#,
        r#"{"data":{"access":[{"companyId":"co-1","holdingSlug":null,"reason":"Reviewed outage","expiresAt":1}],"unavailableScopes":[]}}"#,
        r#"{"data":{"unavailableScopes":[]}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(port(rec).get_emergency()),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn emergency_read_preserves_denied_not_found_and_transport() {
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in required."}}"#,
        );
        assert_eq!(
            run(port(denied).get_emergency()),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).get_emergency()),
        Err(AccountError::NotFound)
    );
    let down = Rec::down("dns failure");
    assert_eq!(
        run(port(down).get_emergency()),
        Err(AccountError::Unavailable("dns failure".to_owned()))
    );
}

fn emergency_input() -> EmergencyInput {
    EmergencyInput {
        holding_slug: Some("acme".to_owned()),
        company_id: "co-1".to_owned(),
        reason: "  Reviewed outage response drill  ".to_owned(),
        key: "emergency-test-key-1".to_owned(),
    }
}

#[test]
fn activate_posts_exact_route_body_key_and_trimmed_reason() {
    let rec = Rec::new(
        200,
        r#"{"data":{"expiresAt":1800003600000,"message":"Emergency access activated for up to one hour."}}"#,
    );
    let input = emergency_input();
    let got = run(port(rec.clone()).activate_emergency(&input));
    assert_eq!(
        got,
        Ok(EmergencyActivated {
            expires_at: 1_800_003_600_000,
            message: "Emergency access activated for up to one hour.".to_owned(),
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/iam/emergency/activate"
    );
    assert!(
        calls[0].0.contains("\"companyId\":\"co-1\""),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0].0.contains("\"holdingSlug\":\"acme\""),
        "{}",
        calls[0].0
    );
    assert!(
        calls[0]
            .0
            .contains("\"reason\":\"Reviewed outage response drill\""),
        "{}",
        calls[0].0
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("emergency-test-key-1")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn activate_platform_omits_holding_slug() {
    let rec = Rec::new(
        200,
        r#"{"data":{"expiresAt":1800003600000,"message":"Emergency access activated for up to one hour."}}"#,
    );
    let mut input = emergency_input();
    input.holding_slug = None;
    input.company_id = "platform".to_owned();
    let got = run(port(rec.clone()).activate_emergency(&input)).expect("activate platform");
    assert_eq!(got.expires_at, 1_800_003_600_000);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].0.contains("holdingSlug"), "{}", calls[0].0);
    assert!(
        calls[0].0.contains("\"companyId\":\"platform\""),
        "{}",
        calls[0].0
    );
}

#[test]
fn emergency_replay_sends_same_key_and_body_twice() {
    let rec = Rec::new(
        200,
        r#"{"data":{"expiresAt":1800003600000,"message":"Emergency access activated for up to one hour."}}"#,
    );
    let input = emergency_input();
    let http = port(rec.clone());
    let first = run(http.activate_emergency(&input)).expect("first activate");
    let second = run(http.activate_emergency(&input)).expect("replay activate");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("emergency-test-key-1")
    );
}

#[test]
fn activate_preserves_recovery_gate_conflict_and_malformed() {
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"RECOVERY_UNAVAILABLE","message":"This account is not a designated recovery administrator in this workspace."}}"#,
    );
    assert_eq!(
        run(port(denied).activate_emergency(&emergency_input())),
        Err(AccountError::Unauthorized)
    );
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This request key was already used for a different emergency access action."}}"#,
    );
    assert_eq!(
        run(port(conflict).activate_emergency(&emergency_input())),
        Err(AccountError::Conflict(
            "This request key was already used for a different emergency access action.".to_owned()
        ))
    );
    for body in [
        r#"{"data":{"expiresAt":1800003600000}}"#,
        r#"{"data":{"expiresAt":-1,"message":"Emergency access activated for up to one hour."}}"#,
        r#"{"data":{"expiresAt":"1800003600000","message":"Emergency access activated for up to one hour."}}"#,
        r#"{"data":{"expiresAt":1800003600000,"message":""}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(port(rec).activate_emergency(&emergency_input())),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn revoke_emergency_posts_exact_route_and_parses_receipt() {
    let rec = Rec::new(
        200,
        r#"{"data":{"revoked":true,"message":"Temporary emergency access was revoked for this session."}}"#,
    );
    let got = run(port(rec.clone()).revoke_emergency(&emergency_input()));
    assert_eq!(
        got,
        Ok(EmergencyRevoked {
            revoked: true,
            message: "Temporary emergency access was revoked for this session.".to_owned(),
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/iam/emergency/revoke"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("emergency-test-key-1")
    );
    assert!(
        calls[0]
            .0
            .contains("\"reason\":\"Reviewed outage response drill\""),
        "{}",
        calls[0].0
    );
}

#[test]
fn revoke_emergency_preserves_not_active_and_malformed() {
    let inactive = Rec::new(
        404,
        r#"{"error":{"code":"EMERGENCY_ACCESS_NOT_ACTIVE","message":"No active temporary access exists for this session and workspace."}}"#,
    );
    assert_eq!(
        run(port(inactive).revoke_emergency(&emergency_input())),
        Err(AccountError::NotFound)
    );
    for body in [
        r#"{"data":{"revoked":false,"message":"Temporary emergency access was revoked for this session."}}"#,
        r#"{"data":{"revoked":true}}"#,
        r#"{"data":{"revoked":true,"message":""}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(port(rec).revoke_emergency(&emergency_input())),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn emergency_rejects_invalid_inputs_without_a_transport_call() {
    let mut cases = Vec::new();
    let mut short_reason = emergency_input();
    short_reason.reason = "too short".to_owned();
    cases.push(short_reason);
    let mut nine_reason = emergency_input();
    nine_reason.reason = "  abcdefghi  ".to_owned();
    cases.push(nine_reason);
    let mut long_reason = emergency_input();
    long_reason.reason = "x".repeat(1001);
    cases.push(long_reason);
    let mut empty_company = emergency_input();
    empty_company.company_id = String::new();
    cases.push(empty_company);
    let mut long_company = emergency_input();
    long_company.company_id = "c".repeat(161);
    cases.push(long_company);
    let mut empty_holding = emergency_input();
    empty_holding.holding_slug = Some(String::new());
    cases.push(empty_holding);
    let mut long_holding = emergency_input();
    long_holding.holding_slug = Some("h".repeat(121));
    cases.push(long_holding);
    let mut short_key = emergency_input();
    short_key.key = "short".to_owned();
    cases.push(short_key);
    let mut spaced_key = emergency_input();
    spaced_key.key = "has space key".to_owned();
    cases.push(spaced_key);
    let mut slashed_key = emergency_input();
    slashed_key.key = "bad/key-123456".to_owned();
    cases.push(slashed_key);
    let mut long_key = emergency_input();
    long_key.key = "k".repeat(181);
    cases.push(long_key);
    for input in cases {
        let rec = Rec::new(
            200,
            r#"{"data":{"expiresAt":1800003600000,"message":"Emergency access activated for up to one hour."}}"#,
        );
        let got = run(port(rec.clone()).activate_emergency(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "activate {input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "activate {input:?}");
        let rec = Rec::new(
            200,
            r#"{"data":{"revoked":true,"message":"Temporary emergency access was revoked for this session."}}"#,
        );
        let got = run(port(rec.clone()).revoke_emergency(&input));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "revoke {input:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "revoke {input:?}");
    }
}

#[test]
fn mfa_and_emergency_screen_helpers_follow_server_rules() {
    assert_eq!(code_issue("123456"), None);
    assert_eq!(
        code_issue("12345"),
        Some("Enter a six-digit authenticator code.".to_owned())
    );
    assert!(code_issue("12345a").is_some());
    let enrollment = MfaEnrollment {
        secret: MFA_SECRET.to_owned(),
        uri: enrollment_uri(MFA_SECRET),
    };
    assert_eq!(
        enrolled_line(&enrollment),
        "Add the setup key to your authenticator, then verify a code."
    );
    assert_eq!(
        verified_line(&MfaVerified {
            verified_until: 1_800_000_300_000,
        }),
        "Authenticator verified until 1800000300000. Sensitive actions are available for five minutes."
    );
    assert_eq!(
        emergency_issue("co-1", "Reviewed outage response drill"),
        None
    );
    assert_eq!(
        emergency_issue("co-1", "  abcdefghi  "),
        Some("Describe the reviewed emergency reason.".to_owned())
    );
    assert_eq!(
        emergency_issue("", "Reviewed outage response drill"),
        Some("Choose the Company and Holding for emergency access.".to_owned())
    );
    assert_eq!(
        emergency_issue(&"c".repeat(161), "Reviewed outage response drill"),
        Some("Choose the Company and Holding for emergency access.".to_owned())
    );
    let status = sample_emergency_status();
    let row = emergency_row(&status.access[0]);
    assert_eq!(row.id, "acme:co-1");
    assert_eq!(row.title, "Acme · co-1");
    assert_eq!(row.sub, "Reviewed outage response drill");
    assert_eq!(row.amount, "1800003600000");
    let platform_row = emergency_row(&status.access[1]);
    assert_eq!(platform_row.id, "platform:platform");
    assert_eq!(
        emergency_activated_line(&EmergencyActivated {
            expires_at: 1_800_003_600_000,
            message: "Emergency access activated for up to one hour.".to_owned(),
        }),
        "Emergency access activated for up to one hour."
    );
    assert_eq!(
        emergency_revoked_line(&EmergencyRevoked {
            revoked: true,
            message: "Temporary emergency access was revoked for this session.".to_owned(),
        }),
        "Temporary emergency access was revoked for this session."
    );
    assert_eq!(
        emergency_unavailable_line(&status),
        Some("Status could not be checked for: Missing · co-9".to_owned())
    );
    assert_eq!(
        emergency_unavailable_line(&EmergencyStatus {
            access: Vec::new(),
            unavailable_scopes: Vec::new(),
        }),
        None
    );
}

const DEVICE_HANDLE_A: &str = "11111111-1111-4111-8111-111111111111";
const DEVICE_HANDLE_B: &str = "22222222-2222-4222-a222-222222222222";

fn device_account_json(
    handle: &str,
    name: &str,
    email: &str,
    image: &str,
    current: bool,
) -> String {
    format!(
        r#"{{"handle":"{handle}","name":"{name}","email":"{email}","image":{image},"current":{current}}}"#
    )
}

fn devices_body(initialized: bool, revision: i64, maximum: i64, accounts: &[String]) -> String {
    format!(
        r#"{{"data":{{"initialized":{initialized},"revision":{revision},"maximum":{maximum},"accounts":[{}]}}}}"#,
        accounts.join(",")
    )
}

fn sample_device_accounts() -> DeviceAccounts {
    DeviceAccounts {
        initialized: true,
        revision: 7,
        maximum: 5,
        accounts: vec![
            DeviceAccount {
                handle: DEVICE_HANDLE_A.to_owned(),
                name: "Ada Lovelace".to_owned(),
                email: "ada@example.test".to_owned(),
                image: None,
                current: true,
            },
            DeviceAccount {
                handle: DEVICE_HANDLE_B.to_owned(),
                name: "Grace Hopper".to_owned(),
                email: "grace@example.test".to_owned(),
                image: Some("https://example.test/grace.png".to_owned()),
                current: false,
            },
        ],
    }
}

fn devices_populated_body() -> String {
    devices_body(
        true,
        7,
        5,
        &[
            device_account_json(
                DEVICE_HANDLE_A,
                "Ada Lovelace",
                "ada@example.test",
                "null",
                true,
            ),
            device_account_json(
                DEVICE_HANDLE_B,
                "Grace Hopper",
                "grace@example.test",
                "\"https://example.test/grace.png\"",
                false,
            ),
        ],
    )
}

#[test]
fn devices_read_exact_route_and_parse_populated_rows() {
    let rec = Rec::new(200, &devices_populated_body());
    let got = run(port(rec.clone()).list_device_accounts());
    assert_eq!(got, Ok(sample_device_accounts()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/device-accounts"
    );
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn devices_parse_empty_initialized_and_uninitialized_snapshots() {
    let ready = Rec::new(200, &devices_body(true, 3, 5, &[]));
    assert_eq!(
        run(port(ready).list_device_accounts()),
        Ok(DeviceAccounts {
            initialized: true,
            revision: 3,
            maximum: 5,
            accounts: Vec::new(),
        })
    );
    let fresh = Rec::new(200, &devices_body(false, 0, 5, &[]));
    assert_eq!(
        run(port(fresh).list_device_accounts()),
        Ok(DeviceAccounts {
            initialized: false,
            revision: 0,
            maximum: 5,
            accounts: Vec::new(),
        })
    );
}

#[test]
fn devices_preserve_denied_not_found_and_transport() {
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"REAUTHENTICATION_REQUIRED","message":"Sign in again."}}"#,
        );
        assert_eq!(
            run(port(denied).list_device_accounts()),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).list_device_accounts()),
        Err(AccountError::NotFound)
    );
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).list_device_accounts()),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn devices_reject_malformed_bodies_without_fabricating_accounts() {
    let ada = device_account_json(
        DEVICE_HANDLE_A,
        "Ada Lovelace",
        "ada@example.test",
        "null",
        true,
    );
    let six: Vec<String> = (1..=6)
        .map(|number| {
            device_account_json(
                &format!("{number}1111111-1111-4111-8111-11111111111{number}"),
                "Ada Lovelace",
                "ada@example.test",
                "null",
                false,
            )
        })
        .collect();
    let cases = vec![
        devices_body(true, 7, 4, &[ada.clone()]),
        devices_body(true, 7, 6, &[ada.clone()]),
        devices_body(true, 7, 5, &six),
        devices_body(
            true,
            7,
            5,
            &[
                ada.clone(),
                device_account_json(
                    DEVICE_HANDLE_A,
                    "Ada Lovelace",
                    "ada@example.test",
                    "null",
                    false,
                ),
            ],
        ),
        devices_body(
            true,
            7,
            5,
            &[
                ada.clone(),
                device_account_json(
                    DEVICE_HANDLE_B,
                    "Grace Hopper",
                    "grace@example.test",
                    "null",
                    true,
                ),
            ],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                "11111111-1111-1111-8111-111111111111",
                "Ada Lovelace",
                "ada@example.test",
                "null",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                "11111111-1111-4111-7111-111111111111",
                "Ada Lovelace",
                "ada@example.test",
                "null",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                "11111111-1111-4111-8111-11111111111A",
                "Ada Lovelace",
                "ada@example.test",
                "null",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                DEVICE_HANDLE_A,
                "",
                "ada@example.test",
                "null",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                DEVICE_HANDLE_A,
                "Ada Lovelace",
                "",
                "null",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                DEVICE_HANDLE_A,
                "Ada Lovelace",
                "ada@example.test",
                "\"\"",
                true,
            )],
        ),
        devices_body(
            true,
            7,
            5,
            &[device_account_json(
                DEVICE_HANDLE_A,
                "Ada Lovelace",
                "ada@example.test",
                "5",
                true,
            )],
        ),
        devices_body(true, -1, 5, &[]),
        r#"{"data":{"initialized":true,"revision":1.5,"maximum":5,"accounts":[]}}"#.to_owned(),
        r#"{"data":{"initialized":true,"revision":"7","maximum":5,"accounts":[]}}"#.to_owned(),
        r#"{"data":{"initialized":"yes","revision":7,"maximum":5,"accounts":[]}}"#.to_owned(),
        r#"{"data":{"initialized":true,"revision":7,"maximum":"5","accounts":[]}}"#.to_owned(),
        r#"{"data":{"initialized":true,"revision":7,"maximum":5}}"#.to_owned(),
        r#"{"data":{"initialized":true,"revision":7,"maximum":5,"extra":1,"accounts":[]}}"#
            .to_owned(),
        r#"{"data":{"initialized":true,"revision":7,"maximum":5,"accounts":{}}}"#.to_owned(),
        format!(
            r#"{{"data":{{"initialized":true,"revision":7,"maximum":5,"accounts":[{{"handle":"{DEVICE_HANDLE_A}","name":5,"email":"ada@example.test","image":null,"current":true}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"initialized":true,"revision":7,"maximum":5,"accounts":[{{"handle":"{DEVICE_HANDLE_A}","name":"Ada Lovelace","email":"ada@example.test","image":null,"current":"true"}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"initialized":true,"revision":7,"maximum":5,"accounts":[{{"handle":"{DEVICE_HANDLE_A}","name":"Ada Lovelace","email":"ada@example.test","image":null}}]}}}}"#
        ),
        format!(
            r#"{{"data":{{"initialized":true,"revision":7,"maximum":5,"accounts":[{{"handle":"{DEVICE_HANDLE_A}","name":"Ada Lovelace","email":"ada@example.test","image":null,"current":true,"extra":1}}]}}}}"#
        ),
        r#"{"data":{}}"#.to_owned(),
    ];
    for body in cases {
        let rec = Rec::new(200, &body);
        assert!(
            matches!(
                run(port(rec).list_device_accounts()),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn initialize_posts_observed_revision_and_parses_snapshot() {
    let rec = Rec::new(200, &devices_populated_body());
    let got = run(port(rec.clone()).initialize_device_accounts(&DeviceInitializeInput {
        revision: Some(7),
        key: mfa_key(),
    }));
    assert_eq!(got, Ok(sample_device_accounts()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {\"revision\":7}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/device-accounts/initialize"
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
}

#[test]
fn initialize_without_revision_posts_empty_body() {
    let rec = Rec::new(200, &devices_populated_body());
    let got = run(port(rec.clone()).initialize_device_accounts(&DeviceInitializeInput {
        revision: None,
        key: mfa_key(),
    }));
    assert_eq!(got, Ok(sample_device_accounts()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
}

#[test]
fn initialize_and_select_reject_unusable_inputs_without_transport() {
    for revision in [-1, 9_007_199_254_740_992] {
        let rec = Rec::new(200, &devices_populated_body());
        let got = run(
            port(rec.clone()).initialize_device_accounts(&DeviceInitializeInput {
                revision: Some(revision),
                key: mfa_key(),
            }),
        );
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "initialize {revision}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "initialize {revision}");
        let rec = Rec::new(200, &devices_populated_body());
        let got = run(port(rec.clone()).set_active_device(&DeviceSelection {
            handle: DEVICE_HANDLE_B.to_owned(),
            revision,
            key: mfa_key(),
        }));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "select {revision}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "select {revision}");
    }
    for handle in [
        "",
        "not-a-handle",
        "11111111-1111-1111-8111-111111111111",
        "11111111-1111-4111-7111-111111111111",
        "11111111-1111-4111-8111-11111111111A",
        "11111111-1111-4111-8111-11111111111",
    ] {
        let rec = Rec::new(200, &devices_populated_body());
        let got = run(port(rec.clone()).set_active_device(&DeviceSelection {
            handle: handle.to_owned(),
            revision: 7,
            key: mfa_key(),
        }));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "handle {handle:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "handle {handle:?}");
    }
    let rec = Rec::new(200, &devices_populated_body());
    let got = run(
        port(rec.clone()).initialize_device_accounts(&DeviceInitializeInput {
            revision: Some(7),
            key: "x".to_owned(),
        }),
    );
    assert!(matches!(got, Err(AccountError::Invalid(_))));
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, &devices_populated_body());
    let got = run(port(rec.clone()).set_active_device(&DeviceSelection {
        handle: DEVICE_HANDLE_B.to_owned(),
        revision: 7,
        key: "x".to_owned(),
    }));
    assert!(matches!(got, Err(AccountError::Invalid(_))));
    assert!(rec.calls().is_empty());
}

#[test]
fn select_posts_handle_and_revision_and_parses_reply() {
    let body = devices_body(
        true,
        8,
        5,
        &[
            device_account_json(
                DEVICE_HANDLE_A,
                "Ada Lovelace",
                "ada@example.test",
                "null",
                false,
            ),
            device_account_json(
                DEVICE_HANDLE_B,
                "Grace Hopper",
                "grace@example.test",
                "\"https://example.test/grace.png\"",
                true,
            ),
        ],
    );
    let rec = Rec::new(200, &body);
    let input = DeviceSelection {
        handle: DEVICE_HANDLE_B.to_owned(),
        revision: 7,
        key: mfa_key(),
    };
    let got = run(port(rec.clone()).set_active_device(&input));
    let mut expected = sample_device_accounts();
    expected.revision = 8;
    expected.accounts[0].current = false;
    expected.accounts[1].current = true;
    assert_eq!(got, Ok(expected));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        format!("POST {{\"handle\":\"{DEVICE_HANDLE_B}\",\"revision\":7}}")
    );
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/device-accounts/active"
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn select_preserves_conflict_denied_and_malformed() {
    let input = DeviceSelection {
        handle: DEVICE_HANDLE_B.to_owned(),
        revision: 7,
        key: mfa_key(),
    };
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"DEVICE_REVISION_STALE","message":"Review your current saved accounts."}}"#,
    );
    assert_eq!(
        run(port(conflict).set_active_device(&input)),
        Err(AccountError::Conflict(
            "Review your current saved accounts.".to_owned()
        ))
    );
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"Sign in again."}}"#,
    );
    assert_eq!(
        run(port(denied).set_active_device(&input)),
        Err(AccountError::Unauthorized)
    );
    let malformed = Rec::new(200, r#"{"data":{}}"#);
    assert!(matches!(
        run(port(malformed).set_active_device(&input)),
        Err(AccountError::Unavailable(_))
    ));
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).set_active_device(&input)),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn initialize_same_key_reused_verbatim_on_retry() {
    let rec = Rec::new(200, &devices_populated_body());
    let http = port(rec.clone());
    let input = DeviceInitializeInput {
        revision: Some(7),
        key: mfa_key(),
    };
    let first = run(http.initialize_device_accounts(&input)).expect("first initialize");
    let second = run(http.initialize_device_accounts(&input)).expect("replay initialize");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
}

#[test]
fn select_same_key_reused_verbatim_on_retry() {
    let rec = Rec::new(200, &devices_populated_body());
    let http = port(rec.clone());
    let input = DeviceSelection {
        handle: DEVICE_HANDLE_B.to_owned(),
        revision: 7,
        key: mfa_key(),
    };
    let first = run(http.set_active_device(&input)).expect("first select");
    let second = run(http.set_active_device(&input)).expect("replay select");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some(mfa_key().as_str())
    );
}

#[test]
fn device_screen_helpers_follow_server_rules() {
    let devices = sample_device_accounts();
    let rows = device_rows(&devices);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, DEVICE_HANDLE_A);
    assert_eq!(rows[0].title, "Ada Lovelace");
    assert_eq!(rows[0].sub, "ada@example.test");
    assert_eq!(rows[0].amount, "Current account");
    assert_eq!(device_row(&devices.accounts[1]).amount, "Saved account");
    assert!(!can_select_device(&devices.accounts[0]));
    assert!(can_select_device(&devices.accounts[1]));
    assert_eq!(
        device_selection(&devices.accounts[1], devices.revision, "device-test-key-1"),
        DeviceSelection {
            handle: DEVICE_HANDLE_B.to_owned(),
            revision: 7,
            key: "device-test-key-1".to_owned(),
        }
    );
    assert_eq!(
        device_selected_line(&devices),
        "This device now uses the selected saved account."
    );
    assert!(
        device_rows(&DeviceAccounts {
            initialized: true,
            revision: 0,
            maximum: 5,
            accounts: Vec::new(),
        })
        .is_empty()
    );
    assert_eq!(
        error_line(&AccountError::Unauthorized),
        "Sign-in required — your session has expired. Sign in again, then try again."
    );
}

#[test]
fn device_return_route_distinct_from_device_accounts_record() {
    assert_eq!(
        parse_account_route("/account/device-accounts", ""),
        AccountRoute::NotFound
    );
    assert_eq!(
        parse_account_route(
            "/account/device-return",
            "app=finance&next=%2Fholdings%2Facme%2Ffront%3Ftoken%3Dsecret%26tab%3Dinbox&holding=acme",
        ),
        AccountRoute::DeviceReturn {
            app: Some("finance".to_owned()),
            next: Some("/holdings/acme/front?tab=inbox".to_owned()),
            holding: Some("acme".to_owned()),
            valid: true,
        }
    );
    assert_eq!(
        parse_account_route("/account/device-return", "app=apps"),
        AccountRoute::DeviceReturn {
            app: Some("apps".to_owned()),
            next: Some("/".to_owned()),
            holding: None,
            valid: true,
        }
    );
    for query in [
        "app=admin&next=%2F%2Fevil.test%2Fmy-access&holding=acme",
        "app=admin&next=https%3A%2F%2Fevil.test%2Fmy-access&holding=acme",
        "app=admin&next=%2Flogin%3Fnext%3D%252Fmy-access&holding=acme",
        "app=admin&next=%2Fsso%2Fauthorize%3Ftransaction%3Dx&holding=acme",
        "app=admin&next=%2Fapi%2Fauth%2Fsession&holding=acme",
    ] {
        assert_eq!(
            parse_account_route("/account/device-return", query),
            AccountRoute::DeviceReturn {
                app: Some("admin".to_owned()),
                next: Some("/".to_owned()),
                holding: Some("acme".to_owned()),
                valid: true,
            },
            "{query}"
        );
    }
    for query in [
        "",
        "next=%2Fmy-access",
        "app=finance&app=apps&next=%2Fmy-access&holding=acme",
        "app=finance&next=%2Fmy-access&next=%2Fsecurity&holding=acme",
        "app=finance&next=%2Fmy-access&holding=acme&holding=erpx",
        "app=account&next=%2Fmy-access&holding=acme",
        "app=evilapp&next=%2Fmy-access&holding=acme",
        "app=&next=%2Fmy-access&holding=acme",
        "app=finance&next=%2Fmy-access&holding=bad%20slug",
        "app=finance&next=%2Fmy-access&holding=",
        "app=finance&next=%2Fmy-access&holding=acme&extra=x",
    ] {
        assert_eq!(
            parse_account_route("/account/device-return", query),
            AccountRoute::DeviceReturn {
                app: None,
                next: None,
                holding: None,
                valid: false,
            },
            "{query}"
        );
    }
}

const TIME_MANUAL_BODY: &str =
    r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":4}}"#;

fn sample_time_preference() -> TimePreference {
    TimePreference {
        mode: "manual".to_owned(),
        time_zone: Some("Asia/Bangkok".to_owned()),
        hour_cycle: "h12".to_owned(),
        version: 4,
    }
}

fn time_save() -> TimePreferenceSave {
    TimePreferenceSave {
        user_id: "user-1".to_owned(),
        mode: "manual".to_owned(),
        time_zone: Some("Asia/Bangkok".to_owned()),
        hour_cycle: "h12".to_owned(),
        expected_version: 4,
        key: "time-preference-test-1".to_owned(),
    }
}

#[test]
fn time_reads_exact_route_user_header_and_parses_populated() {
    let rec = Rec::new(200, TIME_MANUAL_BODY);
    let got = run(holding_port(rec.clone()).get_time_preference("user-1"));
    assert_eq!(got, Ok(sample_time_preference()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/holdings/acme/account/time-preference"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
}

#[test]
fn time_read_parses_system_default_and_preserves_denied_semantics() {
    let system = Rec::new(
        200,
        r#"{"preference":{"mode":"system","timeZone":null,"hourCycle":"h23","version":0}}"#,
    );
    assert_eq!(
        run(holding_port(system).get_time_preference("user-1")),
        Ok(TimePreference {
            mode: "system".to_owned(),
            time_zone: None,
            hour_cycle: "h23".to_owned(),
            version: 0,
        })
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in to read your time settings."}}"#,
        );
        assert_eq!(
            run(holding_port(denied).get_time_preference("user-1")),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(holding_port(missing).get_time_preference("user-1")),
        Err(AccountError::NotFound)
    );
    let down = Rec::new(
        503,
        r#"{"error":{"code":"TIME_PREFERENCE_UNAVAILABLE","message":"The native time preference service is unavailable."}}"#,
    );
    assert_eq!(
        run(holding_port(down).get_time_preference("user-1")),
        Err(AccountError::Unavailable(
            "The native time preference service is unavailable.".to_owned()
        ))
    );
    let broken = Rec::down("connection refused");
    assert_eq!(
        run(holding_port(broken).get_time_preference("user-1")),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn time_read_requires_holding_and_user_without_transport() {
    let rec = Rec::new(200, TIME_MANUAL_BODY);
    let http = port(rec.clone());
    assert_eq!(
        run(http.get_time_preference("user-1")),
        Err(AccountError::Invalid(
            "Open a workspace to read your time settings.".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 0);
    let long_user = "u".repeat(201);
    for user in ["", "user 1", "user\n1", long_user.as_str()] {
        let rec = Rec::new(200, TIME_MANUAL_BODY);
        assert_eq!(
            run(holding_port(rec.clone()).get_time_preference(user)),
            Err(AccountError::Invalid(
                "Sign in to read your time settings.".to_owned()
            )),
            "{user:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{user:?}");
    }
}

#[test]
fn time_read_rejects_malformed_bodies_without_fabricating_settings() {
    for body in [
        "not json",
        r#"{"data":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":4}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12"}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":4,"extra":1}}"#,
        r#"{"preference":{"mode":"system","timeZone":"Asia/Bangkok","hourCycle":"h23","version":1}}"#,
        r#"{"preference":{"mode":"manual","timeZone":null,"hourCycle":"h12","version":1}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"junk zone","hourCycle":"h12","version":1}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h24","version":1}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":-1}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":"4"}}"#,
        r#"{"preference":{"mode":"auto","timeZone":null,"hourCycle":"h23","version":0}}"#,
    ] {
        let rec = Rec::new(200, body);
        let got = run(holding_port(rec).get_time_preference("user-1"));
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn time_save_posts_exact_body_key_origin_and_parses_receipt() {
    let rec = Rec::new(
        200,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":5}}"#,
    );
    let got = run(holding_port(rec.clone()).save_time_preference(&time_save()));
    assert_eq!(
        got,
        Ok(TimePreference {
            mode: "manual".to_owned(),
            time_zone: Some("Asia/Bangkok".to_owned()),
            hour_cycle: "h12".to_owned(),
            version: 5,
        })
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "), "method: {}", calls[0].0);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/holdings/acme/account/time-preference"
    );
    for fragment in [
        "\"userId\":\"user-1\"",
        "\"mode\":\"manual\"",
        "\"timeZone\":\"Asia/Bangkok\"",
        "\"hourCycle\":\"h12\"",
        "\"version\":4",
    ] {
        assert!(calls[0].0.contains(fragment), "{}: {fragment}", calls[0].0);
    }
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("time-preference-test-1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn time_save_replay_sends_same_key_and_body_twice() {
    let rec = Rec::new(
        200,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":5}}"#,
    );
    let input = time_save();
    let http = holding_port(rec.clone());
    let first = run(http.save_time_preference(&input)).expect("first save");
    let second = run(http.save_time_preference(&input)).expect("replay save");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("time-preference-test-1")
    );
}

#[test]
fn time_save_preserves_conflict_denied_and_malformed_reply() {
    let changed = Rec::new(
        409,
        r#"{"error":{"code":"TIME_PREFERENCE_CHANGED","message":"Reload your time settings and try again."}}"#,
    );
    assert_eq!(
        run(holding_port(changed).save_time_preference(&time_save())),
        Err(AccountError::Conflict(
            "Reload your time settings and try again.".to_owned()
        ))
    );
    let idem = Rec::new(
        409,
        r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This command was already used for a different preference."}}"#,
    );
    assert_eq!(
        run(holding_port(idem).save_time_preference(&time_save())),
        Err(AccountError::Conflict(
            "This command was already used for a different preference.".to_owned()
        ))
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in to save your time settings."}}"#,
        );
        assert_eq!(
            run(holding_port(denied).save_time_preference(&time_save())),
            Err(AccountError::Unauthorized)
        );
    }
    for body in [
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":9}}"#,
        r#"{"preference":{"mode":"system","timeZone":null,"hourCycle":"h12","version":5}}"#,
        r#"{"preference":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h23","version":5}}"#,
        r#"{"data":{"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":5}}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(holding_port(rec).save_time_preference(&time_save())),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn time_save_rejects_invalid_inputs_without_transport() {
    let mut cases: Vec<TimePreferenceSave> = Vec::new();
    let mut case = time_save();
    case.time_zone = None;
    cases.push(case);
    let mut case = time_save();
    case.mode = "system".to_owned();
    cases.push(case);
    let mut case = time_save();
    case.hour_cycle = "h24".to_owned();
    cases.push(case);
    let mut case = time_save();
    case.mode = "auto".to_owned();
    cases.push(case);
    let mut case = time_save();
    case.expected_version = -1;
    cases.push(case);
    let mut case = time_save();
    case.key = "x".to_owned();
    cases.push(case);
    let mut case = time_save();
    case.user_id = "user 1".to_owned();
    cases.push(case);
    let mut case = time_save();
    case.time_zone = Some("junk zone".to_owned());
    cases.push(case);
    for input in &cases {
        let rec = Rec::new(200, TIME_MANUAL_BODY);
        assert_eq!(
            run(holding_port(rec.clone()).save_time_preference(input)),
            Err(AccountError::Invalid(
                "Review your time settings.".to_owned()
            )),
            "{input:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{input:?}");
    }
    let rec = Rec::new(200, TIME_MANUAL_BODY);
    assert_eq!(
        run(port(rec.clone()).save_time_preference(&time_save())),
        Err(AccountError::Invalid(
            "Open a workspace to read your time settings.".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 0);
}

#[test]
fn time_screen_helpers_mirror_domain_rules() {
    assert_eq!(time_issue("system", None, "h23"), None);
    assert_eq!(time_issue("manual", Some("Asia/Bangkok"), "h12"), None);
    assert_eq!(time_issue("manual", Some("UTC"), "h23"), None);
    assert_eq!(
        time_issue("manual", None, "h12"),
        Some("Choose a valid IANA timezone for Manual mode.".to_owned())
    );
    assert_eq!(
        time_issue("system", Some("Asia/Bangkok"), "h23"),
        Some("Choose a valid IANA timezone for Manual mode.".to_owned())
    );
    assert_eq!(
        time_issue("manual", Some("junk zone"), "h12"),
        Some("Choose a valid IANA timezone for Manual mode.".to_owned())
    );
    assert_eq!(
        time_issue("auto", None, "h23"),
        Some("Review your time settings.".to_owned())
    );
    assert_eq!(
        time_issue("system", None, "h24"),
        Some("Review your time settings.".to_owned())
    );
    assert_eq!(
        time_saved_line(&TimePreference {
            mode: "manual".to_owned(),
            time_zone: Some("Asia/Bangkok".to_owned()),
            hour_cycle: "h12".to_owned(),
            version: 5,
        }),
        "Time settings saved. Version 5."
    );
}

fn session_row_json(id: &str, user_id: &str, ip: &str, ua: &str) -> String {
    format!(
        r#"{{"id":"{id}","userId":"{user_id}","expiresAt":"2027-01-15T20:30:00.000Z","createdAt":"2027-01-15T08:30:00.000Z","updatedAt":"2027-01-15T08:30:00.000Z","ipAddress":{ip},"userAgent":{ua}}}"#
    )
}

fn sessions_body() -> String {
    format!(
        "[{},{}]",
        session_row_json("session-1", "user-1", r#""203.0.113.7""#, r#""ERPX/1.0""#),
        session_row_json("session-2", "user-1", "null", "null")
    )
}

fn sample_listed_sessions() -> Vec<ListedSession> {
    vec![
        ListedSession {
            id: "session-1".to_owned(),
            user_id: "user-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
            ip_address: Some("203.0.113.7".to_owned()),
            user_agent: Some("ERPX/1.0".to_owned()),
        },
        ListedSession {
            id: "session-2".to_owned(),
            user_id: "user-1".to_owned(),
            expires_at: "2027-01-15T20:30:00.000Z".to_owned(),
            created_at: "2027-01-15T08:30:00.000Z".to_owned(),
            updated_at: "2027-01-15T08:30:00.000Z".to_owned(),
            ip_address: None,
            user_agent: None,
        },
    ]
}

fn session_revoke() -> SessionRevoke {
    SessionRevoke {
        key: "sessions-test-1".to_owned(),
    }
}

#[test]
fn sessions_read_exact_route_and_parses_populated() {
    let rec = Rec::new(200, &sessions_body());
    let got = run(port(rec.clone()).list_sessions());
    assert_eq!(got, Ok(sample_listed_sessions()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/auth/list-sessions"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
}

#[test]
fn sessions_read_empty_and_preserves_denied_and_transport() {
    let empty = Rec::new(200, "[]");
    assert_eq!(run(port(empty).list_sessions()), Ok(Vec::new()));
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
        );
        assert_eq!(
            run(port(denied).list_sessions()),
            Err(AccountError::Unauthorized)
        );
    }
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    assert_eq!(
        run(port(missing).list_sessions()),
        Err(AccountError::NotFound)
    );
    let down = Rec::new(
        503,
        r#"{"error":{"code":"SESSION_LIST_UNAVAILABLE","message":"Sign-ins are unavailable."}}"#,
    );
    assert_eq!(
        run(port(down).list_sessions()),
        Err(AccountError::Unavailable(
            "Sign-ins are unavailable.".to_owned()
        ))
    );
    let broken = Rec::down("connection refused");
    assert_eq!(
        run(port(broken).list_sessions()),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn sessions_read_rejects_malformed_without_fabricating_sign_ins() {
    let row = session_row_json("session-1", "user-1", "null", "null");
    let long_ua = "u".repeat(1025);
    let bodies = vec![
        "not json".to_owned(),
        format!(r#"{{"data":[{row}]}}"#),
        format!(
            r#"[{}]"#,
            row.replace(
                r#""userAgent":null"#,
                r#""userAgent":null,"token":"secret""#
            )
        ),
        format!(r#"[{}]"#, row.replace(r#","userAgent":null"#, "")),
        format!("[{row},{row}]"),
        format!(
            "[{},{}]",
            session_row_json("session-1", "user-1", "null", "null"),
            session_row_json("session-2", "user-2", "null", "null")
        ),
        format!(
            r#"[{}]"#,
            row.replace("2027-01-15T20:30:00.000Z", "2027-01-15")
        ),
        format!(
            r#"[{}]"#,
            row.replace(r#""ipAddress":null"#, r#""ipAddress":42"#)
        ),
        format!(r#"[{}]"#, row.replace(r#""id":"session-1""#, r#""id":"""#)),
        format!(
            r#"[{}]"#,
            row.replace(
                r#""userAgent":null"#,
                &format!(r#""userAgent":"{long_ua}""#)
            )
        ),
        format!(
            r#"[{}]"#,
            row.replace(
                r#""expiresAt":"2027-01-15T20:30:00.000Z""#,
                r#""expiresAt":null"#
            )
        ),
    ];
    for body in &bodies {
        let rec = Rec::new(200, body);
        let got = run(port(rec).list_sessions());
        assert!(
            matches!(got, Err(AccountError::Unavailable(_))),
            "{body}: {got:?}"
        );
    }
}

#[test]
fn revoke_other_posts_key_origin_and_parses_receipt() {
    let rec = Rec::new(200, r#"{"status":true}"#);
    let got = run(port(rec.clone()).revoke_other_sessions(&session_revoke()));
    assert_eq!(got, Ok(SessionReceipt { status: true }));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/auth/revoke-other-sessions"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sessions-test-1")
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
}

#[test]
fn revoke_all_posts_exact_route_and_parses_receipt() {
    let rec = Rec::new(200, r#"{"status":true}"#);
    let got = run(port(rec.clone()).revoke_all_sessions(&session_revoke()));
    assert_eq!(got, Ok(SessionReceipt { status: true }));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST {}");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/auth/revoke-sessions"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sessions-test-1")
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://account.example.test")
    );
}

#[test]
fn sessions_revoke_replay_sends_same_key_and_body_twice() {
    let rec = Rec::new(200, r#"{"status":true}"#);
    let input = session_revoke();
    let http = port(rec.clone());
    let first = run(http.revoke_other_sessions(&input)).expect("first revoke");
    let second = run(http.revoke_other_sessions(&input)).expect("replay revoke");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("sessions-test-1")
    );
}

#[test]
fn sessions_revoke_preserves_conflict_denied_and_malformed() {
    let changed = Rec::new(
        409,
        r#"{"error":{"code":"SESSION_CHANGED","message":"The session changed. Reload before retrying."}}"#,
    );
    assert_eq!(
        run(port(changed).revoke_other_sessions(&session_revoke())),
        Err(AccountError::Conflict(
            "The session changed. Reload before retrying.".to_owned()
        ))
    );
    for status in [401, 403] {
        let denied = Rec::new(
            status,
            r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
        );
        assert_eq!(
            run(port(denied).revoke_all_sessions(&session_revoke())),
            Err(AccountError::Unauthorized)
        );
    }
    for body in [
        r#"{"status":false}"#,
        r#"{"status":true,"extra":1}"#,
        "{}",
        r#"{"data":{"status":true}}"#,
        r#"{"status":"true"}"#,
    ] {
        let rec = Rec::new(200, body);
        assert!(
            matches!(
                run(port(rec).revoke_other_sessions(&session_revoke())),
                Err(AccountError::Unavailable(_))
            ),
            "{body}"
        );
    }
}

#[test]
fn sessions_revoke_rejects_invalid_keys_without_transport() {
    let long = "k".repeat(181);
    for key in [
        "",
        "short",
        "has space1",
        "slash/key1",
        "plus+key1",
        long.as_str(),
    ] {
        let rec = Rec::new(200, r#"{"status":true}"#);
        let input = SessionRevoke {
            key: key.to_owned(),
        };
        assert_eq!(
            run(port(rec.clone()).revoke_other_sessions(&input)),
            Err(AccountError::Invalid(
                "Review your sign-in request.".to_owned()
            )),
            "{key:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{key:?}");
    }
}

#[test]
fn session_screen_helpers_follow_server_rules() {
    let sessions = sample_listed_sessions();
    let row = session_row(&sessions[0]);
    assert_eq!(row.id, "session-1");
    assert_eq!(row.title, "ERPX/1.0");
    assert_eq!(row.sub, "203.0.113.7");
    assert_eq!(row.amount, "2027-01-15T20:30:00.000Z");
    let row = session_row(&sessions[1]);
    assert_eq!(row.title, "Unknown device");
    assert_eq!(row.sub, "Unknown network");
    assert_eq!(session_rows(&sessions).len(), 2);
    assert!(!can_revoke_others(&[]));
    assert!(!can_revoke_others(&sessions[..1]));
    assert!(can_revoke_others(&sessions));
    assert!(!can_revoke_all(&[]));
    assert!(can_revoke_all(&sessions[..1]));
    assert_eq!(
        others_signed_out_line(&SessionReceipt { status: true }),
        "Other sign-ins signed out. This sign-in stays signed in."
    );
    assert_eq!(
        all_signed_out_line(&SessionReceipt { status: true }),
        "All sign-ins signed out. Sign in again to continue."
    );
}

#[test]
fn invitation_list_window_switch_derives_scope_and_fails_closed() {
    let window_headers = vec![
        ("cookie".to_owned(), "session=abc".to_owned()),
        ("x-custom".to_owned(), "keep".to_owned()),
        ("x-erpx-context-holding".to_owned(), "holding-stale".to_owned()),
        ("x-erpx-context-company".to_owned(), "co-stale".to_owned()),
        ("x-erpx-context-branch".to_owned(), "branch-stale".to_owned()),
        ("x-erpx-context-assignment".to_owned(), "as-stale".to_owned()),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
        ),
        ("x-erpx-workspace-branch".to_owned(), "ws-branch-stale".to_owned()),
        (
            "x-erpx-workspace-department".to_owned(),
            "ws-department-stale".to_owned(),
        ),
        ("x-erpx-context-user".to_owned(), "user-stale".to_owned()),
    ];
    let scope = InvitationListScope {
        holding_id: "holding-2".to_owned(),
        company_id: "company-2".to_owned(),
        branch_id: Some("branch-2".to_owned()),
    };
    let body = r#"{"invitations":[{"id":"inv-9","person_id":"person-9","email":"nadia@example.test","status":"pending","expires_at":1800000000000,"delivery_state":"sent","attempts":1,"error":null,"sent_at":1790000000000}]}"#;
    let rec = Rec::new(200, body);
    let http = HttpAccountPort::with_holding(
        "https://account.example.test",
        window_headers,
        rec.clone(),
        "northstar",
    );
    let got = run(http.list_invitations(&scope)).expect("invitations");
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, "inv-9");
    assert_eq!(got[0].email, "nadia@example.test");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/holdings/northstar/account/invitations"
    );
    assert_eq!(header(&calls[0].2, "cookie"), Some("session=abc"));
    assert_eq!(header(&calls[0].2, "x-custom"), Some("keep"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    for (name, value) in [
        ("x-erpx-context-holding", "holding-2"),
        ("x-erpx-context-company", "company-2"),
        ("x-erpx-context-branch", "branch-2"),
    ] {
        let seen: Vec<&str> = calls[0]
            .2
            .iter()
            .filter(|(seen_name, _)| seen_name.eq_ignore_ascii_case(name))
            .map(|(_, seen_value)| seen_value.as_str())
            .collect();
        assert_eq!(seen, vec![value], "{name}");
    }
    for name in [
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
        "x-erpx-context-user",
    ] {
        assert_eq!(header(&calls[0].2, name), None, "{name}");
    }
    let invalid = AccountError::Invalid(
        "Open a workspace to view activation invitations.".to_owned(),
    );
    let rec = Rec::new(200, body);
    let unscoped = HttpAccountPort::with_holding(
        "https://account.example.test",
        stale_headers(),
        rec.clone(),
        "Northstar",
    );
    assert_eq!(
        run(unscoped.list_invitations(&scope)),
        Err(invalid.clone())
    );
    assert_eq!(rec.calls().len(), 0);
    let rec = Rec::new(200, body);
    assert_eq!(
        run(port(rec.clone()).list_invitations(&scope)),
        Err(invalid.clone())
    );
    assert_eq!(rec.calls().len(), 0);
    for company_id in ["", "company 2", "company/2"] {
        let rec = Rec::new(200, body);
        let http = HttpAccountPort::with_holding(
            "https://account.example.test",
            stale_headers(),
            rec.clone(),
            "northstar",
        );
        let bad_scope = InvitationListScope {
            holding_id: "holding-2".to_owned(),
            company_id: company_id.to_owned(),
            branch_id: Some("branch-2".to_owned()),
        };
        assert_eq!(
            run(http.list_invitations(&bad_scope)),
            Err(invalid.clone()),
            "{company_id:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{company_id:?}");
    }
}

#[test]
fn onboarding_submit_preserves_caller_origin_and_rejects_other_holding_href() {
    let mut headers = stale_headers();
    headers.push((
        "Origin".to_owned(),
        "https://custom.example.test".to_owned(),
    ));
    let input = OnboardingInput {
        company_name: " Acme Company ".to_owned(),
        branch_name: " Main ".to_owned(),
        slug: "acme".to_owned(),
    };
    let rec = Rec::new(
        200,
        r#"{"data":{"state":"active","href":"/holdings/acme/home"}}"#,
    );
    let http = HttpAccountPort::new(
        "https://account.example.test",
        headers.clone(),
        rec.clone(),
    );
    assert_eq!(
        run(http.submit_onboarding(&input)),
        Ok(Some("/holdings/acme/home".to_owned()))
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].0,
        r#"POST {"branchName":"Main","companyName":"Acme Company","slug":"acme"}"#
    );
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/onboarding"
    );
    let origins: Vec<&str> = calls[0]
        .2
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("origin"))
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(origins, vec!["https://custom.example.test"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
    let rec = Rec::new(
        200,
        r#"{"data":{"state":"active","href":"/holdings/other/home"}}"#,
    );
    let http = HttpAccountPort::new("https://account.example.test", headers, rec.clone());
    assert_eq!(
        run(http.submit_onboarding(&input)),
        Err(AccountError::Unavailable(
            "malformed onboarding in Account response".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 1);
}

const WORK_READY_BODY: &str = r#"{"data":{"user":{"id":"user-1","name":"Ada Lovelace","email":"ada@example.test"},"from":"/holdings/acme/front","status":"ready","sameWorkspace":true,"canUseWorkspace":true,"requiresWorkspaceSelection":false,"choices":[{"kind":"holding","holdingSlug":"acme","label":"Acme Group","companies":[{"id":"co-1","label":"Acme Ltd","destination":"/holdings/acme","switchEndpoint":"/api/v1/holdings/acme/companies/active","branches":[{"kind":"branch","id":"br-1","label":"Bangkok","destination":"/holdings/acme/branches/bangkok","departments":[{"kind":"department","id":"dept-1","label":"Sales","destination":"/holdings/acme/branches/bangkok/departments/sales"}],"brand":{"label":"Bangkok","initials":"B"}}],"departments":[]}],"brand":{"label":"Acme Group","initials":"AG","primaryUrl":"/api/public/holdings/acme/media-publications/pub-1/content"}}],"current":{"kind":"branch","holdingSlug":"acme","companyId":"co-1","branchId":"br-1"},"canManageErpx":false,"assignments":[{"id":"asg-1","version":3,"label":"Finance","validUntil":1800000000000,"role":"finance","companyId":"co-1","branchId":"br-1","modules":["finance"],"scopeKind":"branch","scopeNodeId":"br-1"}],"assignmentId":"asg-1","revision":7,"context":{"userId":"user-1","companyId":"co-1","assignmentId":"asg-1","revision":7}}}"#;

#[test]
fn work_context_rejects_stale_company_and_from_replies() {
    let query = WorkContextQuery {
        from: "/holdings/acme/front".to_owned(),
        company_id: Some("co-1".to_owned()),
    };
    let rec = Rec::new(200, WORK_READY_BODY);
    let got = run(port(rec.clone()).get_work_context(&query)).expect("matching reply");
    assert_eq!(got.from, "/holdings/acme/front");
    assert_eq!(got.status, "ready");
    assert_eq!(
        got.context.as_ref().map(|reference| reference.company_id.as_str()),
        Some("co-1")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account/work-context?from=%2Fholdings%2Facme%2Ffront&companyId=co-1"
    );
    for body in [
        WORK_READY_BODY.replace(
            r#""context":{"userId":"user-1","companyId":"co-1""#,
            r#""context":{"userId":"user-1","companyId":"co-2""#,
        ),
        WORK_READY_BODY.replace(
            r#""current":{"kind":"branch","holdingSlug":"acme","companyId":"co-1""#,
            r#""current":{"kind":"branch","holdingSlug":"acme","companyId":"co-2""#,
        ),
        WORK_READY_BODY.replace(
            r#""from":"/holdings/acme/front""#,
            r#""from":"/holdings/acme/other""#,
        ),
    ] {
        assert_eq!(
            run(port(Rec::new(200, &body)).get_work_context(&query)),
            Err(AccountError::Unavailable(
                "malformed work context in Account response".to_owned()
            )),
            "{body}"
        );
    }
}
