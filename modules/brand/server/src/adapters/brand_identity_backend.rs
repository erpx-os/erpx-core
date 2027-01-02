use crate::adapters::brand_identity_http::{
    BrandIdentityHttpBackend, BrandIdentityHttpCommandRequest, BrandIdentityHttpFuture,
    BrandIdentityHttpReadRequest,
};
use crate::adapters::identity::PgBrandIdentity;
use crate::adapters::identity_read::PgBrandIdentityRead;
use crate::adapters::identity_read_use_cases::read_brand_identity_workspace;
use crate::adapters::identity_use_cases::{
    BrandActor, cancel_brand_draft, change_brand_category_lock, publish_brand_identity,
    rollback_brand_identity, save_brand_identity_draft,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use serde_json::Value;
use std::sync::Arc;

pub const SESSION_CODE: &str = "BRAND_IDENTITY_SESSION_REQUIRED";

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        SESSION_CODE,
        "Use a current Brand account session.",
    )
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "BRAND_SCOPE_REQUIRED",
        "Choose the current authorized Brand workspace.",
    )
}

fn command_required() -> BusinessError {
    BusinessError::invalid("BRAND_COMMAND_REQUIRED", "Choose a Brand identity command.")
}

fn draft_required() -> BusinessError {
    BusinessError::invalid("BRAND_COMMAND_REQUIRED", "Choose the current Brand draft.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRAND_IDENTITY_UNAVAILABLE",
        "The Brand identity could not be read or changed.",
    )
}

pub struct BrandIdentitySessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub write: bool,
}

pub trait BrandIdentitySession: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: BrandIdentitySessionRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, BrandActor>;
}

pub struct DenyBrandIdentitySession;

impl BrandIdentitySession for DenyBrandIdentitySession {
    fn resolve<'a>(
        &'a self,
        _request: BrandIdentitySessionRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, BrandActor> {
        Box::pin(async move { Err(session_required()) })
    }
}

#[derive(Clone, Debug)]
pub enum BrandIdentityWorkInput {
    Read,
    Save {
        key: String,
        body: Value,
    },
    Publish {
        key: String,
        draft_id: String,
        body: Value,
    },
    Cancel {
        key: String,
        draft_id: String,
        body: Value,
    },
    Rollback {
        key: String,
        body: Value,
    },
    CategoryLock {
        key: String,
        body: Value,
    },
}

pub trait BrandIdentityTx: Send + Sync {
    fn execute<'a>(
        &'a self,
        actor: &'a BrandActor,
        input: BrandIdentityWorkInput,
        now: i64,
    ) -> BrandIdentityHttpFuture<'a, Value>;
}

pub struct PgBrandIdentityTx {
    pool: DatabasePool,
}

impl PgBrandIdentityTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl BrandIdentityTx for PgBrandIdentityTx {
    fn execute<'a>(
        &'a self,
        actor: &'a BrandActor,
        input: BrandIdentityWorkInput,
        now: i64,
    ) -> BrandIdentityHttpFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                Box::pin(async move {
                    let result: Result<Value, PgTransactionError<BusinessError>> = match input {
                        BrandIdentityWorkInput::Read => {
                            let mut ports = PgBrandIdentityRead::new(&mut *connection, &actor, now);
                            let workspace = read_brand_identity_workspace(&mut ports).await?;
                            serde_json::to_value(workspace)
                                .map_err(|_| unavailable())
                                .map_err(PgTransactionError::from)
                        }
                        BrandIdentityWorkInput::Save { key, body } => {
                            let mut ports = PgBrandIdentity::new(&mut *connection, &actor, now);
                            save_brand_identity_draft(&mut ports, &body, &key).await
                        }
                        BrandIdentityWorkInput::Publish { key, draft_id, body } => {
                            let mut ports = PgBrandIdentity::new(&mut *connection, &actor, now);
                            publish_brand_identity(&mut ports, &draft_id, &body, &key).await
                        }
                        BrandIdentityWorkInput::Cancel { key, draft_id, body } => {
                            let mut ports = PgBrandIdentity::new(&mut *connection, &actor, now);
                            cancel_brand_draft(&mut ports, &draft_id, &body, &key).await
                        }
                        BrandIdentityWorkInput::Rollback { key, body } => {
                            let mut ports = PgBrandIdentity::new(&mut *connection, &actor, now);
                            rollback_brand_identity(&mut ports, &body, &key).await
                        }
                        BrandIdentityWorkInput::CategoryLock { key, body } => {
                            let mut ports = PgBrandIdentity::new(&mut *connection, &actor, now);
                            change_brand_category_lock(&mut ports, &body, &key).await
                        }
                    };
                    result
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub struct PgBrandIdentityHttpBackend {
    tx: Arc<dyn BrandIdentityTx>,
    session: Arc<dyn BrandIdentitySession>,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgBrandIdentityHttpBackend {
    pub fn new(
        pool: DatabasePool,
        company: CompanyId,
        session: Arc<dyn BrandIdentitySession>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_tx(Arc::new(PgBrandIdentityTx::new(pool)), session, company, clock)
    }

    pub fn new_fail_closed(
        pool: DatabasePool,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::new(pool, company, Arc::new(DenyBrandIdentitySession), clock)
    }

    pub fn with_tx(
        tx: Arc<dyn BrandIdentityTx>,
        session: Arc<dyn BrandIdentitySession>,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            tx,
            session,
            company,
            clock,
        }
    }
}

fn validate_actor(actor: &BrandActor, company: &CompanyId) -> Result<(), BusinessError> {
    if actor.user_id().is_empty() || actor.user_id().chars().count() > 200 {
        return Err(session_required());
    }
    if actor.company_id() != company.as_str() {
        return Err(scope_required());
    }
    Ok(())
}

fn draft_id(body: &Value) -> Result<String, BusinessError> {
    body.get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(draft_required)
}

fn parse_command(key: &str, body: &Value) -> Result<BrandIdentityWorkInput, BusinessError> {
    let action = body
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(command_required)?;
    match action {
        "save" => Ok(BrandIdentityWorkInput::Save {
            key: key.to_owned(),
            body: body.clone(),
        }),
        "publish" => Ok(BrandIdentityWorkInput::Publish {
            key: key.to_owned(),
            draft_id: draft_id(body)?,
            body: body.clone(),
        }),
        "cancel" => Ok(BrandIdentityWorkInput::Cancel {
            key: key.to_owned(),
            draft_id: draft_id(body)?,
            body: body.clone(),
        }),
        "rollback" => Ok(BrandIdentityWorkInput::Rollback {
            key: key.to_owned(),
            body: body.clone(),
        }),
        "category-lock" => Ok(BrandIdentityWorkInput::CategoryLock {
            key: key.to_owned(),
            body: body.clone(),
        }),
        _ => Err(command_required()),
    }
}

impl BrandIdentityHttpBackend for PgBrandIdentityHttpBackend {
    fn read<'a>(
        &'a self,
        request: BrandIdentityHttpReadRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self
                .session
                .resolve(BrandIdentitySessionRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    write: false,
                })
                .await?;
            validate_actor(&actor, &self.company)?;
            self.tx
                .execute(&actor, BrandIdentityWorkInput::Read, self.clock.now().get())
                .await
        })
    }

    fn command<'a>(
        &'a self,
        request: BrandIdentityHttpCommandRequest<'a>,
    ) -> BrandIdentityHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self
                .session
                .resolve(BrandIdentitySessionRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    write: true,
                })
                .await?;
            validate_actor(&actor, &self.company)?;
            let input = parse_command(request.key, &request.body)?;
            self.tx
                .execute(&actor, input, self.clock.now().get())
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, TimestampMillis, UserId};
    use erpx_workflow_server::public::commands::{
        CommandActor, CommandField, CommandJson, WorkAuthority,
    };
    use serde_json::json;
    use std::sync::Mutex;

    struct Fixed(TimestampMillis);

    impl Clock for Fixed {
        fn now(&self) -> TimestampMillis {
            self.0
        }
    }

    struct StubSession {
        actor: BrandActor,
        writes: Arc<Mutex<Vec<bool>>>,
    }

    impl BrandIdentitySession for StubSession {
        fn resolve<'a>(
            &'a self,
            request: BrandIdentitySessionRequest<'a>,
        ) -> BrandIdentityHttpFuture<'a, BrandActor> {
            self.writes.lock().unwrap().push(request.write);
            let actor = self.actor.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    type Call = (String, String, Option<String>, String, i64);

    struct FakeTx {
        calls: Arc<Mutex<Vec<Call>>>,
        error: Option<BusinessError>,
    }

    impl BrandIdentityTx for FakeTx {
        fn execute<'a>(
            &'a self,
            actor: &'a BrandActor,
            input: BrandIdentityWorkInput,
            now: i64,
        ) -> BrandIdentityHttpFuture<'a, Value> {
            let (kind, key, draft) = match &input {
                BrandIdentityWorkInput::Read => ("read", "", None),
                BrandIdentityWorkInput::Save { key, .. } => ("save", key.as_str(), None),
                BrandIdentityWorkInput::Publish { key, draft_id, .. } => {
                    ("publish", key.as_str(), Some(draft_id.clone()))
                }
                BrandIdentityWorkInput::Cancel { key, draft_id, .. } => {
                    ("cancel", key.as_str(), Some(draft_id.clone()))
                }
                BrandIdentityWorkInput::Rollback { key, .. } => {
                    ("rollback", key.as_str(), None)
                }
                BrandIdentityWorkInput::CategoryLock { key, .. } => {
                    ("category-lock", key.as_str(), None)
                }
            };
            self.calls.lock().unwrap().push((
                kind.into(),
                key.into(),
                draft,
                actor.company_id().into(),
                now,
            ));
            let error = self.error.clone();
            Box::pin(async move {
                match error {
                    Some(error) => Err(error),
                    None => Ok(json!({"kind": kind})),
                }
            })
        }
    }

    fn actor(company: &str) -> BrandActor {
        BrandActor::new(
            "h001",
            CommandActor {
                user_id: UserId::new("owner").unwrap(),
                assignment_id: AssignmentId::new("assign-1").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new(company).unwrap(),
                branch_id: CommandField::Omitted,
                department_id: CommandField::Omitted,
                authority: CommandField::Value(WorkAuthority {
                    session_id: "session".into(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: CommandField::Value(
                    CommandJson::parse(
                        r#"{"roleRevision":1,"identityVersion":1,"permissions":[],"grantablePermissions":[],"principalId":"principal","personId":null,"personUserIds":[],"freshUntil":null}"#,
                    )
                    .unwrap(),
                ),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            vec!["brand".into()],
            vec!["organization.manage".into(), "records.read".into()],
        )
    }

    fn rig(
        session_actor: BrandActor,
        error: Option<BusinessError>,
    ) -> (PgBrandIdentityHttpBackend, Arc<Mutex<Vec<Call>>>, Arc<Mutex<Vec<bool>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let writes = Arc::new(Mutex::new(Vec::new()));
        let backend = PgBrandIdentityHttpBackend::with_tx(
            Arc::new(FakeTx {
                calls: calls.clone(),
                error,
            }),
            Arc::new(StubSession {
                actor: session_actor,
                writes: writes.clone(),
            }),
            CompanyId::new("company-1").unwrap(),
            Arc::new(Fixed(TimestampMillis::new(99))),
        );
        (backend, calls, writes)
    }

    fn read_request<'a>(headers: &'a HeaderMap) -> BrandIdentityHttpReadRequest<'a> {
        BrandIdentityHttpReadRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
        }
    }

    fn command_request<'a>(
        headers: &'a HeaderMap,
        body: Value,
    ) -> BrandIdentityHttpCommandRequest<'a> {
        BrandIdentityHttpCommandRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            key: "cmd-key-1",
            body,
        }
    }

    #[tokio::test]
    async fn deny_session_fails_closed_before_any_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let backend = PgBrandIdentityHttpBackend::with_tx(
            Arc::new(FakeTx {
                calls: calls.clone(),
                error: None,
            }),
            Arc::new(DenyBrandIdentitySession),
            CompanyId::new("company-1").unwrap(),
            Arc::new(Fixed(TimestampMillis::new(99))),
        );
        let headers = HeaderMap::new();
        let error = backend
            .command(command_request(&headers, json!({"action": "save"})))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, SESSION_CODE);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn foreign_company_never_reaches_the_transaction() {
        let (backend, calls, writes) = rig(actor("company-2"), None);
        let headers = HeaderMap::new();
        let error = backend
            .command(command_request(&headers, json!({"action": "save"})))
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!(*writes.lock().unwrap(), vec![true]);
    }

    #[tokio::test]
    async fn read_dispatches_read_input_with_actor_now() {
        let (backend, calls, writes) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        let value = backend.read(read_request(&headers)).await.unwrap();
        assert_eq!(value["kind"], "read");
        assert_eq!(*writes.lock().unwrap(), vec![false]);
        let seen = calls.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0], ("read".into(), "".into(), None, "company-1".into(), 99));
    }

    #[tokio::test]
    async fn save_dispatches_with_key() {
        let (backend, calls, _) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        let value = backend
            .command(command_request(&headers, json!({"action": "save", "companyId": "company-2"})))
            .await
            .unwrap();
        assert_eq!(value["kind"], "save");
        let seen = calls.lock().unwrap();
        assert_eq!(seen[0].0, "save");
        assert_eq!(seen[0].1, "cmd-key-1");
        assert_eq!(seen[0].3, "company-1");
    }

    #[tokio::test]
    async fn publish_and_cancel_dispatch_with_draft_id() {
        let (backend, calls, _) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        backend
            .command(command_request(&headers, json!({"action": "publish", "id": "draft-7"})))
            .await
            .unwrap();
        backend
            .command(command_request(&headers, json!({"action": "cancel", "id": "draft-7"})))
            .await
            .unwrap();
        let seen = calls.lock().unwrap();
        assert_eq!(seen[0].0, "publish");
        assert_eq!(seen[0].2.as_deref(), Some("draft-7"));
        assert_eq!(seen[1].0, "cancel");
        assert_eq!(seen[1].2.as_deref(), Some("draft-7"));
    }

    #[tokio::test]
    async fn rollback_and_category_lock_dispatch() {
        let (backend, calls, _) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        backend
            .command(command_request(&headers, json!({"action": "rollback"})))
            .await
            .unwrap();
        backend
            .command(command_request(&headers, json!({"action": "category-lock"})))
            .await
            .unwrap();
        let seen = calls.lock().unwrap();
        assert_eq!(seen[0].0, "rollback");
        assert_eq!(seen[1].0, "category-lock");
    }

    #[tokio::test]
    async fn unknown_action_never_reaches_the_transaction() {
        let (backend, calls, _) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        let error = backend
            .command(command_request(&headers, json!({"action": "delete-all"})))
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_COMMAND_REQUIRED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn publish_without_draft_id_never_reaches_the_transaction() {
        let (backend, calls, _) = rig(actor("company-1"), None);
        let headers = HeaderMap::new();
        let error = backend
            .command(command_request(&headers, json!({"action": "publish"})))
            .await
            .unwrap_err();
        assert_eq!(error.code, "BRAND_COMMAND_REQUIRED");
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn transaction_error_propagates() {
        let failure = BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "The record changed. Refresh and review again.",
        );
        let (backend, _, _) = rig(actor("company-1"), Some(failure));
        let headers = HeaderMap::new();
        let error = backend
            .command(command_request(&headers, json!({"action": "save"})))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
    }
}
