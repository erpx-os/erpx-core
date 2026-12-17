use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_account_product_ui::port::{
    AccountError, AccountPort, Assignment, CreatedFirstAdmin, Decision, FirstAdminInput,
    HttpAccountPort, Invitation, Profile, ProviderContext, RevokeInput, RevokeScope, Revoked,
    RoleSelected, RoleSelection, RoleVersion, SwitcherContext, SwitcherRole, SwitcherUser,
    SwitcherWorkspace,
};
use erpx_account_product_ui::screens::{
    assignment_row, assignment_rows, can_revoke, decision_line, error_line, family_row,
    first_admin_created_line, first_admin_issue, mint_key, password_issue, reason_issue,
    retryable, revoked_line, role_row, role_selected_line, security_rows, view,
    visible_decisions, workspace_row,
};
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
        Err("patch is not used by reads".to_owned())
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

#[test]
fn assignment_reads_fail_closed_without_a_transport_call() {
    let rec = Rec::new(200, PROFILE_BODY);
    let http = port(rec.clone());
    assert_eq!(
        run(http.list_assignments()),
        Err(AccountError::Unavailable(
            "Account access read is unavailable in this port.".to_owned()
        ))
    );
    assert_eq!(
        run(http.get_assignment("assignment-1")),
        Err(AccountError::Unavailable(
            "Account access detail read is unavailable in this port.".to_owned()
        ))
    );
    assert_eq!(rec.calls().len(), 0);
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
    let got = run(port(rec.clone()).accept_invitation("tok&en", "correct horse battery"));
    assert_eq!(got, Ok(()));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "https://account.example.test/api/v1/account-invitations"
    );
    assert!(
        calls[0].0
            .starts_with("POST {\"password\":\"correct horse battery\",\"token\":\"tok&en\"}"),
        "{}",
        calls[0].0
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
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
        run(port(denied).accept_invitation("tok", "password123456")),
        Err(AccountError::Unauthorized)
    );
    let conflict = Rec::new(
        409,
        r#"{"error":{"code":"INVITATION_USED","message":"This invitation was already used."}}"#,
    );
    assert_eq!(
        run(port(conflict).accept_invitation("tok", "password123456")),
        Err(AccountError::Conflict(
            "This invitation was already used.".to_owned()
        ))
    );
    for body in [
        r#"{"data":{"activated":false}}"#,
        r#"{"data":{}}"#,
        "not json",
    ] {
        let rec = Rec::new(200, body);
        assert!(matches!(
            run(port(rec).accept_invitation("tok", "password123456")),
            Err(AccountError::Unavailable(_))
        ));
    }
    let down = Rec::down("connection refused");
    assert_eq!(
        run(port(down).accept_invitation("tok", "password123456")),
        Err(AccountError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn accept_rejects_unusable_passwords_without_a_transport_call() {
    let long = "p".repeat(129);
    for password in ["", long.as_str()] {
        let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
        let got = run(port(rec.clone()).accept_invitation("tok", password));
        assert!(
            matches!(got, Err(AccountError::Invalid(_))),
            "{password:?}: {got:?}"
        );
        assert_eq!(rec.calls().len(), 0, "{password:?}");
    }
    let rec = Rec::new(200, r#"{"data":{"activated":true}}"#);
    assert!(matches!(
        run(port(rec.clone()).accept_invitation("", "password123456")),
        Err(AccountError::Invalid(_))
    ));
    assert_eq!(rec.calls().len(), 0);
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
    assert!(calls[0].0.contains("\"scope\":\"family\""), "{}", calls[0].0);
    assert!(
        calls[0].0.contains(&format!("\"family\":\"{}\"", "c".repeat(64))),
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
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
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
