use super::iam_console_http::{
    IamConsoleHttpBackend, IamConsoleHttpCommand, IamConsoleHttpFuture, IamConsoleHttpRequest,
    IamConsoleHttpResponse, IamPlatformConsoleHttpRequest,
};
use super::iam_console_postgres::PgIamMyAccess;
use super::permission_catalog::permission_catalog;
use crate::application::iam_console::own_iam_access;
use crate::domain::iam_console::company_scope_required;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type MyAccessFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MyAccessActor {
    pub user_id: String,
    pub holding_id: Option<String>,
}

pub trait MyAccessSession: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: IamConsoleHttpRequest<'a>,
    ) -> MyAccessFuture<'a, MyAccessActor> {
        Box::pin(async move { Err(session_required()) })
    }
    fn resolve_platform<'a>(
        &'a self,
        _request: IamPlatformConsoleHttpRequest<'a>,
    ) -> MyAccessFuture<'a, MyAccessActor> {
        Box::pin(async move { Err(session_required()) })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyMyAccessSession;

impl MyAccessSession for DenyMyAccessSession {}

pub trait MyAccessRead: Send + Sync {
    fn own<'a>(&'a self, user_id: &'a str, now: i64) -> MyAccessFuture<'a, Vec<Value>>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyMyAccessRead;

impl MyAccessRead for DenyMyAccessRead {
    fn own<'a>(&'a self, _user_id: &'a str, _now: i64) -> MyAccessFuture<'a, Vec<Value>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct PgMyAccessRead {
    holding_id: String,
    holding_name: String,
    holding: DatabasePool,
    control: DatabasePool,
}

impl PgMyAccessRead {
    pub fn new(
        holding_id: String,
        holding_name: String,
        holding: DatabasePool,
        control: DatabasePool,
    ) -> Self {
        Self {
            holding_id,
            holding_name,
            holding,
            control,
        }
    }
}

impl MyAccessRead for PgMyAccessRead {
    fn own<'a>(&'a self, user_id: &'a str, now: i64) -> MyAccessFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let definitions = permission_catalog()?.definitions().to_vec();
            let mut holding_conn = self
                .holding
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            if std::ptr::eq(self.holding.raw(), self.control.raw()) {
                let mut ports = PgIamMyAccess::new(
                    self.holding_id.clone(),
                    self.holding_name.clone(),
                    &mut holding_conn,
                );
                own_iam_access(&definitions, &mut ports, user_id, now).await
            } else {
                let mut control_conn = self
                    .control
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| unavailable())?;
                let mut ports = PgIamMyAccess::with_control(
                    self.holding_id.clone(),
                    self.holding_name.clone(),
                    &mut holding_conn,
                    &mut control_conn,
                );
                own_iam_access(&definitions, &mut ports, user_id, now).await
            }
        })
    }
}

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "IAM_MY_ACCESS_SESSION_REQUIRED",
        "Use a current account session.",
    )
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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

pub struct IamMyAccessBackend {
    holding_id: String,
    read: Arc<dyn MyAccessRead>,
    session: Arc<dyn MyAccessSession>,
}

impl IamMyAccessBackend {
    pub fn new(
        holding_id: String,
        holding_name: String,
        holding: DatabasePool,
        control: DatabasePool,
        session: Arc<dyn MyAccessSession>,
    ) -> Self {
        let read = Arc::new(PgMyAccessRead::new(
            holding_id.clone(),
            holding_name,
            holding,
            control,
        ));
        Self::with_read(holding_id, read, session)
    }

    pub fn with_read(
        holding_id: String,
        read: Arc<dyn MyAccessRead>,
        session: Arc<dyn MyAccessSession>,
    ) -> Self {
        Self {
            holding_id,
            read,
            session,
        }
    }

    pub fn fail_closed() -> Self {
        Self::with_read(
            String::new(),
            Arc::new(DenyMyAccessRead),
            Arc::new(DenyMyAccessSession),
        )
    }

    async fn own(
        &self,
        actor: MyAccessActor,
        platform: bool,
    ) -> Result<IamConsoleHttpResponse, BusinessError> {
        if !valid_id(&actor.user_id) {
            return Err(session_required());
        }
        match (&actor.holding_id, platform) {
            (Some(holding_id), _) if !valid_id(holding_id) || holding_id != &self.holding_id => {
                return Err(company_scope_required());
            }
            (None, false) => return Err(company_scope_required()),
            _ => {}
        }
        let rows = self.read.own(&actor.user_id, now_ms()).await?;
        Ok(IamConsoleHttpResponse {
            data: serde_json::json!({"assignments": rows}),
            context: serde_json::json!({"userId": actor.user_id}),
            csv: None,
        })
    }
}

impl IamConsoleHttpBackend for IamMyAccessBackend {
    fn execute<'a>(
        &'a self,
        request: IamConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            if !matches!(request.command, IamConsoleHttpCommand::MyAccess) {
                return Err(command_unavailable());
            }
            let actor = self.session.resolve(request).await?;
            self.own(actor, false).await
        })
    }

    fn execute_platform<'a>(
        &'a self,
        request: IamPlatformConsoleHttpRequest<'a>,
    ) -> IamConsoleHttpFuture<'a, IamConsoleHttpResponse> {
        Box::pin(async move {
            if !matches!(request.command, IamConsoleHttpCommand::MyAccess) {
                return Err(command_unavailable());
            }
            let actor = self.session.resolve_platform(request).await?;
            self.own(actor, true).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, serve};
    use std::sync::Mutex;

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

    struct FakeRead {
        seen: Arc<Mutex<Vec<(String, i64)>>>,
    }

    impl MyAccessRead for FakeRead {
        fn own<'a>(&'a self, user_id: &'a str, now: i64) -> MyAccessFuture<'a, Vec<Value>> {
            self.seen.lock().unwrap().push((user_id.to_owned(), now));
            Box::pin(async move {
                Ok(vec![
                    serde_json::json!({"id": "a-1", "company": "Acme · Acme HQ", "role": "Finance", "scope": "Company", "expiresAt": 9_999_999_999_i64, "active": true, "identity": "local", "decisions": []}),
                ])
            })
        }
    }

    fn backend(
        actor: Result<MyAccessActor, BusinessError>,
        seen: Arc<Mutex<Vec<(String, i64)>>>,
    ) -> IamMyAccessBackend {
        IamMyAccessBackend::with_read(
            "h-1".into(),
            Arc::new(FakeRead { seen }),
            Arc::new(FakeSession { actor }),
        )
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
            host: "acme.example.test",
            headers: Box::leak(Box::new(HeaderMap::new())),
            command,
        }
    }

    fn actor(holding: Option<&str>) -> MyAccessActor {
        MyAccessActor {
            user_id: "u-1".into(),
            holding_id: holding.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn my_access_returns_actor_assignments() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(Ok(actor(Some("h-1"))), seen.clone());
        let response = backend
            .execute(request(IamConsoleHttpCommand::MyAccess))
            .await
            .unwrap();
        assert_eq!(response.context, serde_json::json!({"userId": "u-1"}));
        let assignments = response.data["assignments"].as_array().unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(
            assignments[0]["company"],
            serde_json::json!("Acme · Acme HQ")
        );
        assert_eq!(assignments[0]["role"], serde_json::json!("Finance"));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "u-1");
        assert!(seen[0].1 > 0);
    }

    #[tokio::test]
    async fn my_access_fails_closed_for_wrong_holding_and_bad_user() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let wrong = backend(Ok(actor(Some("h-2"))), seen.clone());
        let error = wrong
            .execute(request(IamConsoleHttpCommand::MyAccess))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");

        let missing = backend(Ok(actor(None)), seen.clone());
        assert_eq!(
            missing
                .execute(request(IamConsoleHttpCommand::MyAccess))
                .await
                .unwrap_err()
                .code,
            "COMPANY_SCOPE_REQUIRED"
        );

        let mut bad = actor(Some("h-1"));
        bad.user_id = "bad user!".into();
        let invalid = backend(Ok(bad), seen.clone());
        let error = invalid
            .execute(request(IamConsoleHttpCommand::MyAccess))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "IAM_MY_ACCESS_SESSION_REQUIRED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn my_access_fails_closed_without_session_or_read() {
        let denied = IamMyAccessBackend::fail_closed();
        let error = denied
            .execute(request(IamConsoleHttpCommand::MyAccess))
            .await
            .unwrap_err();
        assert_eq!(error.code, "IAM_MY_ACCESS_SESSION_REQUIRED");

        let seen = Arc::new(Mutex::new(Vec::new()));
        let no_session = backend(Err(session_required()), seen.clone());
        assert_eq!(
            no_session
                .execute(request(IamConsoleHttpCommand::MyAccess))
                .await
                .unwrap_err()
                .code,
            "IAM_MY_ACCESS_SESSION_REQUIRED"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn other_commands_fail_closed_without_read() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(Ok(actor(Some("h-1"))), seen.clone());
        for command in [
            IamConsoleHttpCommand::Overview,
            IamConsoleHttpCommand::Audit {
                search: String::new(),
                cursor: None,
            },
            IamConsoleHttpCommand::Grant {
                input: serde_json::json!({}),
                idempotency_key: "console-key-1".into(),
            },
        ] {
            let error = backend.execute(request(command)).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "IAM_CONSOLE_COMMAND_UNAVAILABLE");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn platform_my_access_uses_platform_actor() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let base = backend(Ok(actor(None)), seen.clone());
        let response = base
            .execute_platform(platform_request(IamConsoleHttpCommand::MyAccess))
            .await
            .unwrap();
        assert_eq!(response.data["assignments"].as_array().unwrap().len(), 1);

        let wrong = backend(Ok(actor(Some("h-2"))), seen.clone());
        assert_eq!(
            wrong
                .execute_platform(platform_request(IamConsoleHttpCommand::MyAccess))
                .await
                .unwrap_err()
                .code,
            "COMPANY_SCOPE_REQUIRED"
        );
    }

    #[tokio::test]
    async fn router_serves_my_access_and_fails_closed_elsewhere() {
        use super::super::iam_console_http::{
            IamConsoleHttpTarget, IamPlatformConsoleHttpTarget, iam_console_http_router,
            iam_platform_console_http_router,
        };
        let seen = Arc::new(Mutex::new(Vec::new()));
        let holding_backend: Arc<dyn IamConsoleHttpBackend> =
            Arc::new(backend(Ok(actor(Some("h-1"))), seen.clone()));
        let router = iam_console_http_router(vec![IamConsoleHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: holding_backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let (status, body) = raw(
            addr,
            "GET /api/v1/holdings/acme/iam/my-access HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 200);
        assert!(body.contains("\"assignments\""), "{body}");
        assert!(body.contains("Acme HQ"), "{body}");

        let (status, body) = raw(
            addr,
            "GET /api/v1/holdings/acme/iam/overview HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 503);
        assert!(body.contains("IAM_CONSOLE_COMMAND_UNAVAILABLE"), "{body}");

        let (status, _) = raw(
            addr,
            "GET /api/v1/holdings/other/iam/my-access HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 404);
        server.abort();

        let platform_router =
            iam_platform_console_http_router(vec![IamPlatformConsoleHttpTarget {
                host: "acme.example.test".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(backend(Ok(actor(None)), seen)),
            }])
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, platform_router).await;
        });
        let (status, body) = raw(
            addr,
            "GET /api/v1/platform/iam/my-access HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert_eq!(status, 200);
        assert!(body.contains("\"assignments\""), "{body}");
        server.abort();
    }

    async fn raw(addr: std::net::SocketAddr, request: &str) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or_default().to_owned();
        (status, body)
    }
}
