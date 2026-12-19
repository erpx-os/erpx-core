use super::iam_console_http::{
    IamConsoleHttpBackend, IamConsoleHttpCommand, IamConsoleHttpFuture, IamConsoleHttpRequest,
    IamConsoleHttpResponse, IamPlatformConsoleHttpRequest,
};
use super::iam_console_postgres::PgIamConsole;
use super::iam_my_access_backend::{
    MyAccessActor, MyAccessRead, MyAccessSession, PgMyAccessRead, session_required,
};
use super::iam_overview_pg::actor_from_facts;
use super::iam_overview_sources::{ConsoleReadsWithSessions, PgConsoleSessionSource};
use super::permission_catalog::permission_catalog;
use crate::application::iam_console::{
    IamConsoleReadPorts, authorize_matrix_export, iam_audit_history, iam_overview,
    inspect_iam_access, matrix_export,
};
use crate::domain::iam_console::{IamConsoleActor, company_scope_required, text_of};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_CONSOLE_PERSISTENCE_UNAVAILABLE",
        "Identity storage is unavailable.",
    )
}

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_CONSOLE_COMMAND_UNAVAILABLE",
        "This IAM console command is unavailable.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn is_write(command: &IamConsoleHttpCommand) -> bool {
    matches!(
        command,
        IamConsoleHttpCommand::Grant { .. }
            | IamConsoleHttpCommand::Mapping { .. }
            | IamConsoleHttpCommand::Migration { .. }
            | IamConsoleHttpCommand::Emergency { .. }
            | IamConsoleHttpCommand::ReviewEvidence { .. }
            | IamConsoleHttpCommand::MigrationEvidence { .. }
    )
}

fn check_actor(
    holding_id: &str,
    actor: &MyAccessActor,
    platform: bool,
) -> Result<(), BusinessError> {
    if !valid_id(&actor.user_id) {
        return Err(session_required());
    }
    match (&actor.holding_id, platform) {
        (Some(holding), _) if !valid_id(holding) || holding != holding_id => {
            Err(company_scope_required())
        }
        (None, false) => Err(company_scope_required()),
        _ => Ok(()),
    }
}

async fn derive_actor<P: IamConsoleReadPorts + ?Sized>(
    ports: &mut P,
    company_id: &str,
    user_id: &str,
    platform: bool,
) -> Result<IamConsoleActor, BusinessError> {
    let mut provisional = actor_from_facts(company_id, user_id, &[], &[]);
    if platform {
        provisional.platform = true;
        provisional.scope_kind = "platform".to_owned();
    }
    let own = ports.assignments(&provisional, true).await?;
    let mut role_ids: Vec<String> = Vec::new();
    for row in &own {
        let role_id = text_of(row, "role");
        if !role_ids.contains(&role_id) {
            role_ids.push(role_id);
        }
    }
    let mut roles = Vec::new();
    for role_id in &role_ids {
        if let Some(role) = ports.role(company_id, role_id).await? {
            roles.push(role);
        }
    }
    let mut actor = actor_from_facts(company_id, user_id, &own, &roles);
    if platform {
        actor.platform = true;
        actor.scope_kind = "platform".to_owned();
        actor.holding_id = None;
    }
    Ok(actor)
}

pub struct PgIamConsoleBackend {
    holding_id: String,
    company_id: String,
    holding: DatabasePool,
    control: DatabasePool,
    session: Arc<dyn MyAccessSession>,
    my_access: PgMyAccessRead,
}

impl PgIamConsoleBackend {
    pub fn new(
        holding_id: String,
        holding_name: String,
        company_id: String,
        holding: DatabasePool,
        control: DatabasePool,
        session: Arc<dyn MyAccessSession>,
    ) -> Self {
        let my_access = PgMyAccessRead::new(
            holding_id.clone(),
            holding_name,
            holding.clone(),
            control.clone(),
        );
        Self {
            holding_id,
            company_id,
            holding,
            control,
            session,
            my_access,
        }
    }

    async fn run(
        &self,
        actor: MyAccessActor,
        command: IamConsoleHttpCommand,
        platform: bool,
    ) -> Result<IamConsoleHttpResponse, BusinessError> {
        check_actor(&self.holding_id, &actor, platform)?;
        if is_write(&command) {
            return Err(command_unavailable());
        }
        let user_id = actor.user_id.clone();
        let context = json!({"userId": user_id});
        if matches!(command, IamConsoleHttpCommand::MyAccess) {
            let rows = self.my_access.own(&user_id, now_ms()).await?;
            return Ok(IamConsoleHttpResponse {
                data: json!({"assignments": rows}),
                context,
                csv: None,
            });
        }
        let definitions = permission_catalog()?.definitions().to_vec();
        let now = now_ms();
        let mut holding_conn = self
            .holding
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        let mut control_conn = self
            .control
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        let console = PgIamConsole::with_control(&mut holding_conn, &mut control_conn);
        let mut ports = ConsoleReadsWithSessions::new(
            console,
            PgConsoleSessionSource::pg(self.control.clone()),
        );
        let derived = derive_actor(&mut ports, &self.company_id, &user_id, platform).await?;
        let data = match command {
            IamConsoleHttpCommand::Overview => {
                iam_overview(&definitions, &mut ports, &derived, false, now).await?
            }
            IamConsoleHttpCommand::Audit { search, cursor } => {
                iam_audit_history(
                    &definitions,
                    &mut ports,
                    &derived,
                    &search,
                    cursor.as_deref(),
                )
                .await?
            }
            IamConsoleHttpCommand::Inspector { input } => {
                inspect_iam_access(&mut ports, &derived, &input).await?
            }
            IamConsoleHttpCommand::MatrixExport { assignment_ids } => {
                authorize_matrix_export(&definitions, &derived)?;
                let overview =
                    iam_overview(&definitions, &mut ports, &derived, false, now).await?;
                let (csv, summary) = matrix_export(&overview, &assignment_ids)?;
                let rows = summary
                    .get("rows")
                    .and_then(Value::as_u64)
                    .unwrap_or_default() as usize;
                let new_id = uuid::Uuid::new_v4().to_string();
                ports
                    .into_parts()
                    .0
                    .record_matrix_export(&derived, &assignment_ids, rows, now, &new_id)
                    .await?;
                return Ok(IamConsoleHttpResponse {
                    data: Value::Null,
                    context,
                    csv: Some(csv),
                });
            }
            _ => return Err(command_unavailable()),
        };
        Ok(IamConsoleHttpResponse {
            data,
            context,
            csv: None,
        })
    }
}

impl IamConsoleHttpBackend for PgIamConsoleBackend {
    fn execute<'a>(
        &'a self,
        request: IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            let command = request.command.clone();
            let actor = self.session.resolve(request).await?;
            self.run(actor, command, false).await
        })
    }

    fn execute_platform<'a>(
        &'a self,
        request: IamPlatformConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            let command = request.command.clone();
            let actor = self.session.resolve_platform(request).await?;
            self.run(actor, command, true).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::iam_my_access_backend::MyAccessFuture;
    use super::*;
    use crate::application::iam_console::IamConsoleFuture;
    use crate::domain::iam_console::AuditCursor;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use std::time::Duration;

    struct FakeSession {
        actor: Result<MyAccessActor, BusinessError>,
    }

    impl MyAccessSession for FakeSession {
        fn resolve<'a>(
            &'a self,
            _request: IamConsoleHttpRequest<'a>,
        ) -> MyAccessFuture<'a, MyAccessActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }

        fn resolve_platform<'a>(
            &'a self,
            _request: IamPlatformConsoleHttpRequest<'a>,
        ) -> MyAccessFuture<'a, MyAccessActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }
    }

    fn lazy_pool() -> DatabasePool {
        let config =
            DatabaseConfig::from_url("postgres://fixture:fixture@127.0.0.1:1/fixture").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_millis(50),
            },
        )
        .unwrap()
    }

    fn backend(actor: Result<MyAccessActor, BusinessError>) -> PgIamConsoleBackend {
        PgIamConsoleBackend::new(
            "h-1".into(),
            "Acme".into(),
            "co-1".into(),
            lazy_pool(),
            lazy_pool(),
            Arc::new(FakeSession { actor }),
        )
    }

    fn actor(holding: Option<&str>) -> MyAccessActor {
        MyAccessActor {
            user_id: "u-1".into(),
            holding_id: holding.map(str::to_owned),
        }
    }

    fn request(command: IamConsoleHttpCommand) -> IamConsoleHttpRequest<'static> {
        IamConsoleHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: Box::leak(Box::new(HeaderMap::new())),
            command,
        }
    }

    fn platform_request(command: IamConsoleHttpCommand) -> IamPlatformConsoleHttpRequest<'static> {
        IamPlatformConsoleHttpRequest {
            host: "platform.example.test",
            headers: Box::leak(Box::new(HeaderMap::new())),
            command,
        }
    }

    #[tokio::test]
    async fn wrong_holding_fails_closed_before_persistence() {
        let wrong = backend(Ok(actor(Some("h-2"))));
        let error = wrong
            .execute(request(IamConsoleHttpCommand::Overview))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");

        let missing = backend(Ok(actor(None)));
        let error = missing
            .execute(request(IamConsoleHttpCommand::Audit {
                search: String::new(),
                cursor: None,
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");

        let platform_wrong = backend(Ok(actor(Some("h-2"))));
        let error = platform_wrong
            .execute_platform(platform_request(IamConsoleHttpCommand::Overview))
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
    }

    #[tokio::test]
    async fn invalid_user_and_missing_session_fail_closed() {
        let mut bad = actor(Some("h-1"));
        bad.user_id = "bad user!".into();
        let invalid = backend(Ok(bad));
        let error = invalid
            .execute(request(IamConsoleHttpCommand::Overview))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "IAM_MY_ACCESS_SESSION_REQUIRED");

        let denied = PgIamConsoleBackend::new(
            "h-1".into(),
            "Acme".into(),
            "co-1".into(),
            lazy_pool(),
            lazy_pool(),
            Arc::new(super::super::iam_my_access_backend::DenyMyAccessSession),
        );
        let error = denied
            .execute(request(IamConsoleHttpCommand::Overview))
            .await
            .unwrap_err();
        assert_eq!(error.code, "IAM_MY_ACCESS_SESSION_REQUIRED");
    }

    #[tokio::test]
    async fn write_commands_fail_closed_without_persistence() {
        let backend = backend(Ok(actor(Some("h-1"))));
        for command in [
            IamConsoleHttpCommand::Grant {
                input: json!({}),
                idempotency_key: "console-key-1".into(),
            },
            IamConsoleHttpCommand::Mapping {
                input: json!({}),
                idempotency_key: "console-key-2".into(),
            },
            IamConsoleHttpCommand::Migration {
                input: json!({}),
                idempotency_key: "console-key-3".into(),
            },
            IamConsoleHttpCommand::Emergency {
                input: json!({}),
                idempotency_key: "console-key-4".into(),
            },
            IamConsoleHttpCommand::ReviewEvidence {
                review_id: "review-1".into(),
                input: json!({}),
                idempotency_key: "console-key-5".into(),
            },
            IamConsoleHttpCommand::MigrationEvidence {
                migration_id: "migration-1".into(),
                input: json!({}),
                idempotency_key: "console-key-6".into(),
            },
        ] {
            let error = backend.execute(request(command)).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "IAM_CONSOLE_COMMAND_UNAVAILABLE");
        }
    }

    struct FixtureReads {
        seen_assignments: Vec<(String, String, bool)>,
        seen_role_company: Vec<String>,
    }

    impl IamConsoleReadPorts for FixtureReads {
        fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }

        fn role_ids<'a>(&'a mut self, _company_id: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn role<'a>(
            &'a mut self,
            company_id: &'a str,
            id: &'a str,
        ) -> IamConsoleFuture<'a, Option<Value>> {
            self.seen_role_company.push(company_id.to_owned());
            let found = id == "r-1";
            Box::pin(async move {
                Ok(found.then(|| {
                    json!({
                        "id": "r-1",
                        "permissions": ["iam.read", "iam.export"],
                        "grantable_json": ["iam.read"],
                    })
                }))
            })
        }

        fn audit_page<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
            _needle: &'a str,
            _after: Option<&'a AuditCursor>,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn assignments<'a>(
            &'a mut self,
            actor: &'a IamConsoleActor,
            self_scope: bool,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            self.seen_assignments.push((
                actor.company_id.clone(),
                actor.user_id.clone(),
                self_scope,
            ));
            Box::pin(async move {
                Ok(vec![json!({
                    "id": "a-1",
                    "role": "r-1",
                    "person_id": "p-1",
                    "user_id": "u-1",
                })])
            })
        }

        fn people<'a>(&'a mut self, _actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn nodes<'a>(&'a mut self, _actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn migrations<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn users<'a>(&'a mut self, _ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn mfa_status<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Option<bool>> {
            Box::pin(async move { Ok(None) })
        }

        fn campaigns<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn campaign_items<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
            _campaigns: &'a [Value],
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn sessions<'a>(&'a mut self, _actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }

        fn connections<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
            _can_manage_directory: bool,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn groups<'a>(&'a mut self, _actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn previews<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn mappings<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn identities<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn reviews<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn recent_audit<'a>(
            &'a mut self,
            _actor: &'a IamConsoleActor,
        ) -> IamConsoleFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn assignment_active<'a>(
            &'a mut self,
            _row_id: &'a str,
            _now: i64,
        ) -> IamConsoleFuture<'a, Option<bool>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[tokio::test]
    async fn derive_actor_binds_company_self_scope_and_role_permissions() {
        let mut reads = FixtureReads {
            seen_assignments: Vec::new(),
            seen_role_company: Vec::new(),
        };
        let derived = derive_actor(&mut reads, "co-1", "u-1", false)
            .await
            .unwrap();
        assert_eq!(
            reads.seen_assignments,
            vec![("co-1".to_owned(), "u-1".to_owned(), true)]
        );
        assert_eq!(reads.seen_role_company, vec!["co-1".to_owned()]);
        assert_eq!(derived.company_id, "co-1");
        assert_eq!(derived.user_id, "u-1");
        assert_eq!(derived.assignment_id, "a-1");
        assert_eq!(derived.role, "r-1");
        assert_eq!(derived.person_id.as_deref(), Some("p-1"));
        assert_eq!(
            derived.permissions,
            vec!["iam.read".to_owned(), "iam.export".to_owned()]
        );
        assert_eq!(derived.grantable_permissions, vec!["iam.read".to_owned()]);
        assert!(!derived.platform);
        assert_eq!(derived.scope_kind, "holding");
    }

    #[tokio::test]
    async fn derive_actor_platform_marks_platform_scope() {
        let mut reads = FixtureReads {
            seen_assignments: Vec::new(),
            seen_role_company: Vec::new(),
        };
        let derived = derive_actor(&mut reads, "platform", "u-9", true)
            .await
            .unwrap();
        assert_eq!(
            reads.seen_assignments,
            vec![("platform".to_owned(), "u-9".to_owned(), true)]
        );
        assert!(derived.platform);
        assert_eq!(derived.scope_kind, "platform");
        assert_eq!(derived.holding_id, None);
        assert_eq!(derived.company_id, "platform");
    }
}
