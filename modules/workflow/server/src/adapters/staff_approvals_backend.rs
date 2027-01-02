//! Owner-local [`StaffApprovalHttpBackend`] binding (approvals lane A).
//!
//! Composition supplies the actor resolver and the native task-reroute
//! port; this adapter owns the rest of the dispatch contract from the
//! r21 backend spec (§3–§4 pieces A–C, H): the company-authority gate
//! (false ⇒ router `NOT_FOUND "Not found."`, before any SQL), the
//! beta expense-only queue bind through
//! [`staff_approval_queue_rows`](super::staff_approvals_postgres::staff_approval_queue_rows)
//! and [`staff_queue_payload`], and exact-`{id}/reroute` delegation to
//! the operations `task.approval.reroute` command behind
//! [`StaffTaskReroutePort`] inside one transaction, so
//! `APPROVAL_INSTANCE_NOT_FOUND` reaches the router untouched for its
//! retained fallback and persistence failures surface as
//! `NATIVE_OPERATIONS_UNAVAILABLE` for its 503 mapping. The retained
//! `Reroute` arm delegates to the composition-bound
//! [`StaffReroutePort`] (the owner ledger executor in
//! `super::staff_reroute`); the unbound default returns the pinned
//! `STAFF_APPROVAL_REROUTE_UNAVAILABLE`. Session/context refusal (for
//! example a non-Holding audience ⇒ 404 `NOT_FOUND`) stays with the
//! composition-supplied resolver, mirroring the oversight backend
use crate::adapters::staff_approvals_http::{
    StaffApprovalHttpBackend, StaffApprovalHttpCommand, StaffApprovalHttpFuture,
    StaffApprovalHttpRequest, StaffApprovalHttpResponse,
};
use crate::adapters::staff_approvals_postgres::staff_approval_queue_rows;
use crate::domain::staff_approvals::{StaffRerouteInput, staff_queue_payload};
use crate::domain::task_reroute::TaskRerouteInput;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use serde_json::Value;
use sqlx::{Acquire, PgConnection, PgPool};
use std::sync::Arc;

/// Actor facts resolved by composition from the inbound request: the
/// selected Company workspace, the beta expense gate input and the
/// current Company-authority verdict.
#[derive(Clone, Debug)]
pub struct StaffApprovalActor {
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub beta: bool,
    pub company_authority: bool,
    pub role: Option<String>,
    pub assignment_id: Option<String>,
}

/// Composition-supplied actor resolution. `mutation` is `false` for
/// the queue read and `true` for both reroute commands.
pub type StaffApprovalActorOf =
    Arc<dyn Fn(&HeaderMap, bool) -> Result<StaffApprovalActor, BusinessError> + Send + Sync>;

/// Native `task.approval.reroute` delegation bound by composition to
/// `execute_task_reroute` on the caller's transaction (operations
/// authority, eligibility and identifiers stay composition-side).
/// Business errors pass through verbatim; persistence failures map
/// to `NATIVE_OPERATIONS_UNAVAILABLE` in the backend.
pub trait StaffTaskReroutePort: Send + Sync {
    fn reroute<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a StaffApprovalActor,
        id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

/// Unbound default: the in-process operations transport is not
/// configured, surfacing as `NATIVE_OPERATIONS_UNAVAILABLE` before
/// the HTTP layer maps it to 503.
impl StaffTaskReroutePort for () {
    fn reroute<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a StaffApprovalActor,
        _id: &'a str,
        _body: &'a Value,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async { Err(ops_unavailable().into()) })
    }
}

/// Retained-reroute delegation bound by composition to
/// `execute_staff_reroute` on the caller's transaction (ledger
/// authority, clock, identifiers, facts and guard ports stay
/// composition-side). Business errors pass through verbatim;
/// persistence failures map to `STAFF_APPROVAL_REROUTE_UNAVAILABLE`.
pub trait StaffReroutePort: Send + Sync {
    fn reroute<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a StaffApprovalActor,
        id: &'a str,
        input: &'a StaffRerouteInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

/// Unbound default: the retained ledger unit is not configured,
/// surfacing as `STAFF_APPROVAL_REROUTE_UNAVAILABLE` (503).
impl StaffReroutePort for () {
    fn reroute<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a StaffApprovalActor,
        _id: &'a str,
        _input: &'a StaffRerouteInput,
        _key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async { Err(retained_unavailable().into()) })
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn queue_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_APPROVAL_UNAVAILABLE",
        "The native Staff approvals owner is unavailable.",
    )
}
fn ops_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_OPERATIONS_UNAVAILABLE",
        "The native Operations service is unavailable.",
    )
}
fn retained_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_APPROVAL_REROUTE_UNAVAILABLE",
        "The native Staff approval reroute is unavailable.",
    )
}
fn queue_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => queue_unavailable(),
    }
}
fn ops_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => ops_unavailable(),
    }
}
fn require_company_authority(actor: &StaffApprovalActor) -> Result<(), BusinessError> {
    if actor.company_authority {
        Ok(())
    } else {
        Err(not_found())
    }
}

const CONTEXT_USER_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_ROLE_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_ASSIGNMENT_HEADER: HeaderName = HeaderName::from_static("x-erpx-context-assignment");

fn require_current_tenant(
    headers: &HeaderMap,
    holding_slug: &str,
    actor: &StaffApprovalActor,
) -> Result<(), BusinessError> {
    for (name, expected) in [
        (CONTEXT_USER_HEADER, Some(actor.user_id.as_str())),
        (CONTEXT_COMPANY_HEADER, Some(actor.company_id.as_str())),
        (CONTEXT_HOLDING_HEADER, Some(holding_slug)),
        (CONTEXT_ROLE_HEADER, actor.role.as_deref()),
        (CONTEXT_ASSIGNMENT_HEADER, actor.assignment_id.as_deref()),
    ] {
        let mut values = headers.get_all(name).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(not_found());
        }
        if let Some(value) = first {
            if Some(value.to_str().map_err(|_| not_found())?) != expected {
                return Err(not_found());
            }
        }
    }
    Ok(())
}

pub struct PgStaffApprovalBackend<P, R = ()> {
    pool: PgPool,
    port: P,
    reroute: R,
    actor_of: StaffApprovalActorOf,
}

impl<P: StaffTaskReroutePort> PgStaffApprovalBackend<P, ()> {
    pub fn new(pool: PgPool, port: P, actor_of: StaffApprovalActorOf) -> Self {
        Self {
            pool,
            port,
            reroute: (),
            actor_of,
        }
    }
}

impl<P: StaffTaskReroutePort, R: StaffReroutePort> PgStaffApprovalBackend<P, R> {
    pub fn with_reroute_port(
        pool: PgPool,
        port: P,
        reroute: R,
        actor_of: StaffApprovalActorOf,
    ) -> Self {
        Self {
            pool,
            port,
            reroute,
            actor_of,
        }
    }
}

impl<P: StaffTaskReroutePort, R: StaffReroutePort> StaffApprovalHttpBackend
    for PgStaffApprovalBackend<P, R>
{
    fn execute<'a>(
        &'a self,
        request: StaffApprovalHttpRequest<'a>,
    ) -> StaffApprovalHttpFuture<'a, StaffApprovalHttpResponse> {
        Box::pin(async move {
            let data = match &request.command {
                StaffApprovalHttpCommand::Queue => {
                    let actor = (self.actor_of)(request.headers, false)?;
                    require_company_authority(&actor)?;
                    require_current_tenant(request.headers, request.holding_slug, &actor)?;
                    let mut connection =
                        self.pool.acquire().await.map_err(|_| queue_unavailable())?;
                    let rows = staff_approval_queue_rows(
                        &mut connection,
                        actor.company_id.as_str(),
                        actor.beta,
                    )
                    .await
                    .map_err(queue_business)?;
                    staff_queue_payload(rows)
                }
                StaffApprovalHttpCommand::Reroute { id, input, key } => {
                    let actor = (self.actor_of)(request.headers, true)?;
                    require_company_authority(&actor)?;
                    require_current_tenant(request.headers, request.holding_slug, &actor)?;
                    let mut connection = self
                        .pool
                        .acquire()
                        .await
                        .map_err(|_| retained_unavailable())?;
                    let mut tx = connection
                        .begin()
                        .await
                        .map_err(|_| retained_unavailable())?;
                    let data = self
                        .reroute
                        .reroute(&mut tx, &actor, id, input, key)
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => retained_unavailable(),
                        })?;
                    tx.commit().await.map_err(|_| retained_unavailable())?;
                    data
                }
                StaffApprovalHttpCommand::TaskReroute { id, body, key } => {
                    let actor = (self.actor_of)(request.headers, true)?;
                    require_current_tenant(request.headers, request.holding_slug, &actor)?;
                    // Same wire shape and bounds as the operations
                    // reroute ingress and the owner command itself;
                    // invalid bodies fail before any transaction.
                    TaskRerouteInput::parse(&body.to_string())?;
                    let mut connection =
                        self.pool.acquire().await.map_err(|_| ops_unavailable())?;
                    let mut tx = connection.begin().await.map_err(|_| ops_unavailable())?;
                    let data = self
                        .port
                        .reroute(&mut tx, &actor, id, body, key)
                        .await
                        .map_err(ops_business)?;
                    tx.commit().await.map_err(|_| ops_unavailable())?;
                    data
                }
            };
            Ok(StaffApprovalHttpResponse { data })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::staff_approvals::StaffRerouteInput;
    use std::sync::Mutex;

    struct Port {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl StaffTaskReroutePort for Port {
        fn reroute<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a StaffApprovalActor,
            id: &'a str,
            _body: &'a Value,
            key: &'a str,
        ) -> PgWorkFuture<'a, Value, BusinessError> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("task-reroute:{id}:{key}"));
            Box::pin(async move {
                Ok(serde_json::json!({"id": "rec-1", "instanceId": id, "version": 5}))
            })
        }
    }

    fn actor(authority: bool) -> StaffApprovalActor {
        StaffApprovalActor {
            user_id: UserId::new("user-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            beta: false,
            company_authority: authority,
            role: None,
            assignment_id: None,
        }
    }

    fn signed_actor() -> StaffApprovalActor {
        StaffApprovalActor {
            role: Some("people_manager".into()),
            assignment_id: Some("assignment-1".into()),
            ..actor(true)
        }
    }

    fn backend(
        seen: Arc<Mutex<Vec<String>>>,
        flags: Arc<Mutex<Vec<bool>>>,
        resolved: Option<StaffApprovalActor>,
    ) -> PgStaffApprovalBackend<Port> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let actor_of: StaffApprovalActorOf = Arc::new(move |_headers, mutation| {
            flags.lock().unwrap().push(mutation);
            match &resolved {
                Some(actor) => Ok(actor.clone()),
                None => Err(not_found()),
            }
        });
        PgStaffApprovalBackend::new(pool, Port { seen }, actor_of)
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        command: StaffApprovalHttpCommand,
    ) -> StaffApprovalHttpRequest<'a> {
        StaffApprovalHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command,
        }
    }

    fn reroute_input() -> StaffRerouteInput {
        StaffRerouteInput {
            expected_version: 4,
            instance_version: 3,
            approver_user_id: "user-2".into(),
            reason: "Approver unavailable".into(),
        }
    }

    fn task_body() -> Value {
        serde_json::json!({
            "approverUserId": "user-2",
            "reason": "Approver unavailable",
            "expectedVersion": 4,
            "instanceVersion": 3
        })
    }

    #[tokio::test]
    async fn context_refusal_propagates_before_pool_and_port() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let flags = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen.clone(), flags.clone(), None);
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(&headers, StaffApprovalHttpCommand::Queue))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(*flags.lock().unwrap(), vec![false]);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn queue_without_company_authority_is_404_before_sql() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(
            seen.clone(),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(false)),
        );
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(&headers, StaffApprovalHttpCommand::Queue))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    fn context_headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        headers
    }

    #[tokio::test]
    async fn queue_stale_context_headers_are_404_before_sql() {
        for headers in [
            context_headers(&[("x-erpx-context-company", "company-2")]),
            context_headers(&[("x-erpx-context-holding", "other")]),
            context_headers(&[("x-erpx-context-user", "user-2")]),
            context_headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-company", "company-1"),
            ]),
        ] {
            let backend = backend(
                Arc::new(Mutex::new(Vec::new())),
                Arc::new(Mutex::new(Vec::new())),
                Some(actor(true)),
            );
            let error = backend
                .execute(request(&headers, StaffApprovalHttpCommand::Queue))
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
        }
    }

    #[tokio::test]
    async fn queue_matching_context_headers_reach_sql() {
        let headers = context_headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-holding", "acme"),
        ]);
        let backend = backend(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(true)),
        );
        let error = backend
            .execute(request(&headers, StaffApprovalHttpCommand::Queue))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "STAFF_APPROVAL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn queue_stale_role_assignment_headers_are_404_before_sql() {
        for (resolved, headers) in [
            (
                signed_actor(),
                context_headers(&[("x-erpx-context-role", "hr_admin")]),
            ),
            (
                signed_actor(),
                context_headers(&[("x-erpx-context-assignment", "assignment-2")]),
            ),
            (
                signed_actor(),
                context_headers(&[
                    ("x-erpx-context-role", "people_manager"),
                    ("x-erpx-context-role", "people_manager"),
                ]),
            ),
            (
                actor(true),
                context_headers(&[("x-erpx-context-role", "people_manager")]),
            ),
            (
                actor(true),
                context_headers(&[("x-erpx-context-assignment", "assignment-1")]),
            ),
        ] {
            let backend = backend(
                Arc::new(Mutex::new(Vec::new())),
                Arc::new(Mutex::new(Vec::new())),
                Some(resolved),
            );
            let error = backend
                .execute(request(&headers, StaffApprovalHttpCommand::Queue))
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
        }
    }

    #[tokio::test]
    async fn queue_matching_role_assignment_headers_reach_sql() {
        let headers = context_headers(&[
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-holding", "acme"),
            ("x-erpx-context-role", "people_manager"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let backend = backend(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
            Some(signed_actor()),
        );
        let error = backend
            .execute(request(&headers, StaffApprovalHttpCommand::Queue))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "STAFF_APPROVAL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn queue_dead_pool_is_unavailable() {
        let backend = backend(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(true)),
        );
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(&headers, StaffApprovalHttpCommand::Queue))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "STAFF_APPROVAL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn task_reroute_invalid_body_fails_before_port() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let flags = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen.clone(), flags.clone(), Some(actor(true)));
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::TaskReroute {
                    id: "inst-1".into(),
                    body: serde_json::json!({"reason": "x"}),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "TASK_REROUTE_INPUT_INVALID");
        assert_eq!(*flags.lock().unwrap(), vec![true]);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn task_reroute_dead_pool_is_ops_unavailable() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(
            seen.clone(),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(true)),
        );
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::TaskReroute {
                    id: "inst-1".into(),
                    body: task_body(),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "NATIVE_OPERATIONS_UNAVAILABLE");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn retained_reroute_gated_then_pinned_unavailable() {
        let headers = HeaderMap::new();
        let denied = backend(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(false)),
        );
        let error = denied
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::Reroute {
                    id: "inst-1".into(),
                    input: reroute_input(),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        let allowed = backend(
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(Mutex::new(Vec::new())),
            Some(actor(true)),
        );
        let error = allowed
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::Reroute {
                    id: "inst-1".into(),
                    input: reroute_input(),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "STAFF_APPROVAL_REROUTE_UNAVAILABLE");
    }

    struct ReroutePort {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl StaffReroutePort for ReroutePort {
        fn reroute<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a StaffApprovalActor,
            id: &'a str,
            input: &'a StaffRerouteInput,
            key: &'a str,
        ) -> PgWorkFuture<'a, Value, BusinessError> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("reroute:{id}:{}:{key}", input.expected_version));
            Box::pin(async move {
                Ok(serde_json::json!({"id": "rec-1", "instanceId": id, "version": 5}))
            })
        }
    }

    #[tokio::test]
    async fn bound_reroute_port_is_gated_before_pool_and_never_called_on_dead_pool() {
        let headers = HeaderMap::new();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let denied = PgStaffApprovalBackend::with_reroute_port(
            pool.clone(),
            Port {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
            ReroutePort { seen: seen.clone() },
            Arc::new(|_headers, _mutation| Ok(actor(false))),
        );
        let error = denied
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::Reroute {
                    id: "inst-1".into(),
                    input: reroute_input(),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        let allowed = PgStaffApprovalBackend::with_reroute_port(
            pool,
            Port {
                seen: Arc::new(Mutex::new(Vec::new())),
            },
            ReroutePort { seen: seen.clone() },
            Arc::new(|_headers, _mutation| Ok(actor(true))),
        );
        let error = allowed
            .execute(request(
                &headers,
                StaffApprovalHttpCommand::Reroute {
                    id: "inst-1".into(),
                    input: reroute_input(),
                    key: "key-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "STAFF_APPROVAL_REROUTE_UNAVAILABLE");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reroute_stale_context_headers_are_404_before_pool_and_port() {
        for headers in [
            context_headers(&[("x-erpx-context-company", "company-2")]),
            context_headers(&[("x-erpx-context-holding", "other")]),
            context_headers(&[("x-erpx-context-role", "people_manager")]),
            context_headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-company", "company-1"),
            ]),
        ] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
            let backend = PgStaffApprovalBackend::with_reroute_port(
                pool,
                Port {
                    seen: Arc::new(Mutex::new(Vec::new())),
                },
                ReroutePort { seen: seen.clone() },
                Arc::new(|_headers, _mutation| Ok(actor(true))),
            );
            let error = backend
                .execute(request(
                    &headers,
                    StaffApprovalHttpCommand::Reroute {
                        id: "inst-1".into(),
                        input: reroute_input(),
                        key: "key-1".into(),
                    },
                ))
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
            assert!(seen.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn task_reroute_stale_context_headers_are_404_before_parse_and_port() {
        let mut non_utf8 = HeaderMap::new();
        non_utf8.append(
            CONTEXT_COMPANY_HEADER,
            HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        for (headers, body) in [
            (
                context_headers(&[("x-erpx-context-company", "company-2")]),
                task_body(),
            ),
            (
                context_headers(&[("x-erpx-context-assignment", "assignment-1")]),
                task_body(),
            ),
            (
                context_headers(&[("x-erpx-context-company", "company-2")]),
                serde_json::json!({"reason": "x"}),
            ),
            (non_utf8, task_body()),
        ] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let backend = backend(
                seen.clone(),
                Arc::new(Mutex::new(Vec::new())),
                Some(actor(true)),
            );
            let error = backend
                .execute(request(
                    &headers,
                    StaffApprovalHttpCommand::TaskReroute {
                        id: "inst-1".into(),
                        body,
                        key: "key-1".into(),
                    },
                ))
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
            assert!(seen.lock().unwrap().is_empty());
        }
    }
}
