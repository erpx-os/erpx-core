//! Pinned proofs for the composition-ready IAM overview sources:
//! lane-45 session-list injection overrides the fail-closed console
//! `sessions` port (all other ports delegate), and lane-11 shaping
//! forwards Company/kind/`can_manage`/role inputs through the
//! `load_*` boundary without reaching the source on invalid input.
use erpx_identity_access_server::public::iam_console::{
    AuditCursor, IamConsoleActor, IamConsoleCommandPorts, IamConsoleFuture, IamConsoleReadPorts,
};
use erpx_identity_access_server::public::iam_overview_sources::{
    ConsoleReadsWithSessions, ConsoleSessionSource, Lane11ConsoleShaping, Lane45SessionSource,
};
use erpx_identity_access_server::public::native_lane_11::PersonIdentityQuery;
use erpx_identity_access_server::public::native_lane_11::application::PersonIdentityFuture;
use erpx_identity_access_server::public::native_lane_11::domain::{
    ActorScope, RoleRevision, SuccessorRow,
};
use erpx_identity_access_server::public::native_lane_45::{
    SessionListFuture, SessionListRead, SessionRow, invalid as session_invalid,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

fn actor() -> IamConsoleActor {
    IamConsoleActor {
        user_id: "actor-1".into(),
        assignment_id: "a-actor".into(),
        company_id: "co-1".into(),
        session_id: "s-1".into(),
        holding_id: Some("h-1".into()),
        scope_kind: "holding".into(),
        scope_node_id: None,
        branch_id: None,
        department_id: None,
        platform: false,
        role: "holding_owner".into(),
        permissions: vec!["iam.read".into()],
        grantable_permissions: vec![],
        person_id: Some("p-actor".into()),
        fresh_until: Some(i64::MAX / 2),
    }
}

/// Inner console probe: `sessions` fails closed exactly like the
/// Postgres adapter, so a passing wrapper result proves the
/// injected lane-45 source served the read.
struct InnerProbe {
    calls: Arc<Mutex<Vec<String>>>,
}

impl InnerProbe {
    fn note(&self, name: &str) {
        self.calls.lock().unwrap().push(name.to_owned());
    }
}

impl IamConsoleReadPorts for InnerProbe {
    fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        self.note("ready_control");
        Box::pin(async move { Ok(()) })
    }
    fn role_ids<'a>(&'a mut self, _c: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
        self.note("role_ids");
        Box::pin(async move { Ok(vec!["finance_role".into()]) })
    }
    fn role<'a>(&'a mut self, _c: &'a str, _id: &'a str) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move { Ok(None) })
    }
    fn audit_page<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _n: &'a str,
        _after: Option<&'a AuditCursor>,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn assignments<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _s: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn people<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn nodes<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn migrations<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn users<'a>(&'a mut self, _ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn mfa_status<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move { Ok(None) })
    }
    fn campaigns<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn campaign_items<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a [Value],
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn sessions<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        self.note("inner_sessions");
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_SESSION_LIST_REQUIRED",
                "required",
            ))
        })
    }
    fn connections<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _m: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn groups<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn previews<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn mappings<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn identities<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn reviews<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn recent_audit<'a>(&'a mut self, _a: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn assignment_active<'a>(
        &'a mut self,
        _id: &'a str,
        _now: i64,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move { Ok(Some(true)) })
    }
}

impl IamConsoleCommandPorts for InnerProbe {
    fn user_exists<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        self.note("user_exists");
        Box::pin(async move { Ok(true) })
    }
    fn validate_grant<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _g: &'a Value,
        _p: &'a str,
        _n: i64,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn insert_review<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _k: &'a str,
        _p: &'a Value,
        _r: &'a str,
        _n: i64,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn known_group<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
        _g: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn preview_group_ids<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn fresh_connection<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _c: &'a str,
        _o: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn linked_person<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _p: &'a str,
        _l: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn unlinked_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _i: &'a str,
        _c: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn same_person<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn protected_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn platform_identity<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn insert_migration_batch<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _id: &'a str,
        _c: &'a str,
        _u: &'a Value,
        _n: i64,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn recovery_owner<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
        _o: &'a str,
        _n: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
    fn recovery_identity<'a>(
        &'a mut self,
        _a: &'a IamConsoleActor,
        _u: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move { Ok(None) })
    }
    fn local_recovery_ready<'a>(&'a mut self, _u: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move { Ok(false) })
    }
}

struct SessionProbe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl SessionListRead for SessionProbe {
    fn list_sessions<'a>(&'a self, user_id: &'a str) -> SessionListFuture<'a, Vec<SessionRow>> {
        self.seen.lock().unwrap().push(user_id.to_owned());
        Box::pin(async move {
            Ok(vec![SessionRow {
                id: "session-1".into(),
                created_at: "2026-01-01T00:00:00.000Z".into(),
                expires_at: "2026-01-08T00:00:00.000Z".into(),
                user_agent: Some("ERPX/1.0".into()),
            }])
        })
    }
    fn session_owner<'a>(
        &'a self,
        _session_id: &'a str,
        _user_id: &'a str,
    ) -> SessionListFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
}

#[tokio::test]
async fn wrapper_serves_sessions_from_lane45_and_delegates_the_rest() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut ports = ConsoleReadsWithSessions::new(
        InnerProbe {
            calls: calls.clone(),
        },
        Lane45SessionSource::new(SessionProbe { seen: seen.clone() }),
    );
    let actor = actor();
    let sessions = ports.sessions(&actor).await.expect("sessions");
    assert_eq!(
        sessions,
        json!([{
            "id": "session-1",
            "createdAt": "2026-01-01T00:00:00.000Z",
            "expiresAt": "2026-01-08T00:00:00.000Z",
            "userAgent": "ERPX/1.0",
        }])
    );
    assert_eq!(seen.lock().unwrap().as_slice(), &["actor-1".to_owned()]);
    assert!(!calls.lock().unwrap().iter().any(|c| c == "inner_sessions"));
    assert_eq!(
        ports.role_ids("co-1").await.expect("role ids"),
        ["finance_role"]
    );
    assert!(ports.user_exists("actor-1").await.expect("user exists"));
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        &["role_ids".to_owned(), "user_exists".to_owned()]
    );
}

#[tokio::test]
async fn session_source_rejects_an_invalid_actor_before_the_reader() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut source = Lane45SessionSource::new(SessionProbe { seen: seen.clone() });
    let err = source
        .sessions("not a user")
        .await
        .expect_err("invalid actor");
    assert_eq!(err, session_invalid());
    assert!(seen.lock().unwrap().is_empty());
}

#[derive(Default)]
struct Lane11Probe {
    directory: Arc<Mutex<Vec<(String, String, bool)>>>,
}

fn role_revision(id: &str) -> RoleRevision {
    RoleRevision {
        id: id.into(),
        name: "Finance".into(),
        company_id: "co-1".into(),
        revision: 3,
        built_in: false,
        permissions: vec!["finance.read".into()],
        grantable_permissions: vec![],
        scopes: vec![],
        status: "active".into(),
    }
}

impl PersonIdentityQuery for Lane11Probe {
    fn aliases<'a>(
        &'a self,
        _c: &'a str,
        _ids: &'a [String],
    ) -> PersonIdentityFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn successors<'a>(
        &'a self,
        _c: &'a str,
        _ids: Option<&'a [String]>,
    ) -> PersonIdentityFuture<'a, Vec<SuccessorRow>> {
        Box::pin(async move { Ok(vec![]) })
    }
    fn directory_rows<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        can_manage: bool,
    ) -> PersonIdentityFuture<'a, Vec<Value>> {
        self.directory
            .lock()
            .unwrap()
            .push((company.to_owned(), kind.to_owned(), can_manage));
        Box::pin(async move { Ok(vec![json!({"id": "conn-1", "name": "Main"})]) })
    }
    fn role_one<'a>(
        &'a self,
        _c: &'a str,
        id: &'a str,
    ) -> PersonIdentityFuture<'a, Option<RoleRevision>> {
        let id = id.to_owned();
        Box::pin(async move { Ok(Some(role_revision(&id))) })
    }
    fn role_list<'a>(
        &'a self,
        _c: &'a str,
        ids: &'a [String],
    ) -> PersonIdentityFuture<'a, Vec<RoleRevision>> {
        let rows: Vec<RoleRevision> = ids.iter().map(|id| role_revision(id)).collect();
        Box::pin(async move { Ok(rows) })
    }
    fn role_ids<'a>(&'a self, _c: &'a str) -> PersonIdentityFuture<'a, Vec<String>> {
        Box::pin(async move { Ok(vec!["finance_role".into()]) })
    }
    fn actor_scope<'a>(
        &'a self,
        _c: &'a str,
        actor: &'a str,
    ) -> PersonIdentityFuture<'a, ActorScope> {
        let can_manage = actor == "manager-1";
        Box::pin(async move {
            Ok(ActorScope {
                active: true,
                can_manage,
            })
        })
    }
}

#[tokio::test]
async fn lane11_shaping_forwards_company_kind_and_can_manage() {
    let probe = Lane11Probe::default();
    let seen = probe.directory.clone();
    let shaping = Lane11ConsoleShaping::new(probe);
    let restricted = shaping
        .connections("co-1", "user-1")
        .await
        .expect("restricted");
    assert_eq!(
        restricted.rows,
        vec![json!({"id": "conn-1", "name": "Main"})]
    );
    shaping.groups("co-1", "manager-1").await.expect("manage");
    shaping.identities("co-1", "user-1").await.expect("identities");
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        &[
            ("co-1".to_owned(), "connections".to_owned(), false),
            ("co-1".to_owned(), "groups".to_owned(), true),
            ("co-1".to_owned(), "identities".to_owned(), false),
        ]
    );
    let role = shaping.role("co-1", "user-1", "finance_role").await.expect("role");
    assert_eq!(role.role.expect("published").permissions, ["finance.read"]);
    assert_eq!(
        shaping.role_ids("co-1", "user-1").await.expect("role ids").ids,
        ["finance_role"]
    );
}

#[tokio::test]
async fn lane11_shaping_rejects_unknown_kind_and_bad_company_before_the_source() {
    let probe = Lane11Probe::default();
    let seen = probe.directory.clone();
    let shaping = Lane11ConsoleShaping::new(probe);
    let invalid = || {
        BusinessError::invalid(
            "IDENTITY_ACCESS_NATIVE_LANE_11_REQUEST_INVALID",
            "Use one bounded person identity read.",
        )
    };
    let err = shaping
        .directory("co-1", "user-1", "everything")
        .await
        .expect_err("bad kind");
    assert_eq!(err, invalid());
    let err = shaping
        .connections("bad company", "user-1")
        .await
        .expect_err("bad company");
    assert_eq!(err, invalid());
    assert!(seen.lock().unwrap().is_empty());
}
