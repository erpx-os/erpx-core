//! Production backend for [`beta_uploads`](super::beta_uploads)'s
//! `BetaUploadsBackend` port: `POST beta/comment-uploads{,/{draft_id}}`
//! and `POST beta/post-edit-uploads{,/{draft_id}}`.
//!
//! Parity source is the apps route's `nativeSocialBeta` upload arms
//! (`nativeCommentUploadCreate` / `nativeCommentUploadCancel` /
//! `nativeEditUploadCreate` / `nativeEditUploadCancel`), which transport
//! to the collaboration `/feed` upload routes. Every operation is
//! collaboration-owned, so this adapter executes no SQL: it derives
//! the gateway actor owner-locally and delegates each operation to a
//! granular composition port, failing closed with its own
//! `*_PORT_UNAVAILABLE` code while a port is unbound (the
//! `beta_http_backend` pattern). The router maps every failure to the
//! wire envelope `503 NATIVE_SOCIAL_UNAVAILABLE`, matching the TS apps
//! route for any native upload failure.
//!
//! Binding candidates for the lead (all verified present in
//! collaboration): `decode_social_command` with operations
//! `social.comment.upload.create` / `social.comment.upload.cancel` /
//! `social.post.edit-upload.create` / `social.post.edit-upload.cancel`
//! (`social_http_wire.rs`), then `SocialHttpBackend::command` with the
//! verbatim inbound headers, the decoded change, and the key; the
//! reply is `serde_json::to_value(receipt)`. Each port receives the
//! full `BetaUploadsRequest` plus the derived actor so the adapter
//! forwards headers (inbound proof, assignment, branch/department
//! slugs, cookie) exactly as the TS `headersFor` transport does.
use super::beta_http_backend::{BetaHttpActor, beta_http_actor};
use super::beta_uploads::{
    BetaUploadsBackend, BetaUploadsCommand, BetaUploadsFuture, BetaUploadsRequest,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

pub type BetaUploadsPortFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_SOCIAL_UNAVAILABLE",
        "The native Social upload service is unavailable.",
    )
}

fn port_unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

/// Derive the uploads actor. The router has already validated the
/// context pair; a failure here (direct backend callers) maps to the
/// upload envelope instead of the beta-http request-invalid code.
pub fn beta_uploads_actor(
    headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
) -> Result<BetaHttpActor, BusinessError> {
    beta_http_actor(headers).map_err(|_| unavailable())
}

/// TS `nativeCommentUploadCreate(request, slug, postId, key)`.
pub trait BetaCommentUploadCreatePort: Send + Sync {
    fn comment_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        actor: &'a BetaHttpActor,
        post_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value>;
}

/// TS `nativeCommentUploadCancel(request, slug, draftId, key)`.
pub trait BetaCommentUploadCancelPort: Send + Sync {
    fn comment_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value>;
}

/// TS `nativeEditUploadCreate(request, slug, postId, expectedVersion, key)`.
pub trait BetaEditUploadCreatePort: Send + Sync {
    fn edit_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        actor: &'a BetaHttpActor,
        post_id: &'a str,
        expected_version: i64,
    ) -> BetaUploadsPortFuture<'a, Value>;
}

/// TS `nativeEditUploadCancel(request, slug, draftId, key)`.
pub trait BetaEditUploadCancelPort: Send + Sync {
    fn edit_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value>;
}

/// Production [`BetaUploadsBackend`]: every operation delegates to
/// its composition port and fails closed while unbound.
pub struct PgBetaUploadsBackend {
    comment_create: Option<Arc<dyn BetaCommentUploadCreatePort>>,
    comment_cancel: Option<Arc<dyn BetaCommentUploadCancelPort>>,
    edit_create: Option<Arc<dyn BetaEditUploadCreatePort>>,
    edit_cancel: Option<Arc<dyn BetaEditUploadCancelPort>>,
}

impl Default for PgBetaUploadsBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PgBetaUploadsBackend {
    /// No port bound: every upload fails closed.
    pub fn new() -> Self {
        Self {
            comment_create: None,
            comment_cancel: None,
            edit_create: None,
            edit_cancel: None,
        }
    }

    /// Bind the collaboration comment-upload create operation.
    pub fn with_comment_create_port(mut self, port: Arc<dyn BetaCommentUploadCreatePort>) -> Self {
        self.comment_create = Some(port);
        self
    }

    /// Bind the collaboration comment-upload cancel operation.
    pub fn with_comment_cancel_port(mut self, port: Arc<dyn BetaCommentUploadCancelPort>) -> Self {
        self.comment_cancel = Some(port);
        self
    }

    /// Bind the collaboration post-edit upload create operation.
    pub fn with_edit_create_port(mut self, port: Arc<dyn BetaEditUploadCreatePort>) -> Self {
        self.edit_create = Some(port);
        self
    }

    /// Bind the collaboration post-edit upload cancel operation.
    pub fn with_edit_cancel_port(mut self, port: Arc<dyn BetaEditUploadCancelPort>) -> Self {
        self.edit_cancel = Some(port);
        self
    }
}

impl BetaUploadsBackend for PgBetaUploadsBackend {
    fn execute<'a>(&'a self, request: BetaUploadsRequest<'a>) -> BetaUploadsFuture<'a, Value> {
        Box::pin(async move {
            let actor = beta_uploads_actor(request.headers)?;
            match &request.command {
                BetaUploadsCommand::CommentCreate { post_id } => {
                    let port = self.comment_create.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_COMMENT_UPLOAD_CREATE_PORT_UNAVAILABLE",
                            "The native beta comment upload service is unavailable.",
                        )
                    })?;
                    port.comment_upload_create(&request, &actor, post_id).await
                }
                BetaUploadsCommand::CommentCancel { draft_id } => {
                    let port = self.comment_cancel.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_COMMENT_UPLOAD_CANCEL_PORT_UNAVAILABLE",
                            "The native beta comment upload service is unavailable.",
                        )
                    })?;
                    port.comment_upload_cancel(&request, &actor, draft_id).await
                }
                BetaUploadsCommand::EditCreate {
                    post_id,
                    expected_version,
                } => {
                    let port = self.edit_create.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_EDIT_UPLOAD_CREATE_PORT_UNAVAILABLE",
                            "The native beta post-edit upload service is unavailable.",
                        )
                    })?;
                    port.edit_upload_create(&request, &actor, post_id, *expected_version)
                        .await
                }
                BetaUploadsCommand::EditCancel { draft_id } => {
                    let port = self.edit_cancel.as_ref().ok_or_else(|| {
                        port_unavailable(
                            "BETA_EDIT_UPLOAD_CANCEL_PORT_UNAVAILABLE",
                            "The native beta post-edit upload service is unavailable.",
                        )
                    })?;
                    port.edit_upload_cancel(&request, &actor, draft_id).await
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_uploads::{BetaUploadsTarget, beta_uploads_router};
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, HeaderName, HeaderValue, serve,
    };
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    type Seen = Arc<Mutex<Vec<String>>>;

    fn seen() -> Seen {
        Arc::new(Mutex::new(Vec::new()))
    }

    struct FakeCreate(Seen);
    impl BetaCommentUploadCreatePort for FakeCreate {
        fn comment_upload_create<'a>(
            &'a self,
            request: &'a BetaUploadsRequest<'a>,
            actor: &'a BetaHttpActor,
            post_id: &'a str,
        ) -> BetaUploadsPortFuture<'a, Value> {
            self.0.lock().unwrap().push(format!(
                "cc:{}:{}:{}:{}:{}",
                request.host, actor.company_id, actor.user_id, post_id, request.key
            ));
            Box::pin(async move { Ok(serde_json::json!({"id": "cu-1"})) })
        }
    }

    struct FakeCommentCancel(Seen);
    impl BetaCommentUploadCancelPort for FakeCommentCancel {
        fn comment_upload_cancel<'a>(
            &'a self,
            _request: &'a BetaUploadsRequest<'a>,
            actor: &'a BetaHttpActor,
            draft_id: &'a str,
        ) -> BetaUploadsPortFuture<'a, Value> {
            self.0
                .lock()
                .unwrap()
                .push(format!("cx:{}:{}", actor.user_id, draft_id));
            Box::pin(async move { Ok(serde_json::json!({"id": "cu-1"})) })
        }
    }

    struct FakeEditCreate(Seen);
    impl BetaEditUploadCreatePort for FakeEditCreate {
        fn edit_upload_create<'a>(
            &'a self,
            _request: &'a BetaUploadsRequest<'a>,
            actor: &'a BetaHttpActor,
            post_id: &'a str,
            expected_version: i64,
        ) -> BetaUploadsPortFuture<'a, Value> {
            self.0.lock().unwrap().push(format!(
                "ec:{}:{}:{}",
                actor.user_id, post_id, expected_version
            ));
            Box::pin(async move { Ok(serde_json::json!({"id": "eu-1"})) })
        }
    }

    struct FakeEditCancel(Seen);
    impl BetaEditUploadCancelPort for FakeEditCancel {
        fn edit_upload_cancel<'a>(
            &'a self,
            _request: &'a BetaUploadsRequest<'a>,
            actor: &'a BetaHttpActor,
            draft_id: &'a str,
        ) -> BetaUploadsPortFuture<'a, Value> {
            self.0
                .lock()
                .unwrap()
                .push(format!("ex:{}:{}", actor.user_id, draft_id));
            Box::pin(async move { Ok(serde_json::json!({"id": "eu-1"})) })
        }
    }

    fn backend(seen: &Seen) -> PgBetaUploadsBackend {
        PgBetaUploadsBackend::new()
            .with_comment_create_port(Arc::new(FakeCreate(seen.clone())))
            .with_comment_cancel_port(Arc::new(FakeCommentCancel(seen.clone())))
            .with_edit_create_port(Arc::new(FakeEditCreate(seen.clone())))
            .with_edit_cancel_port(Arc::new(FakeEditCancel(seen.clone())))
    }

    fn headers() -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "acme:co"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "a1"),
            ("x-erpx-workspace-branch", "hq"),
        ] {
            map.insert(
                name.parse::<HeaderName>().unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn request<'a>(headers: &'a HeaderMap, command: BetaUploadsCommand) -> BetaUploadsRequest<'a> {
        BetaUploadsRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            key: "upload-key-1",
            command,
        }
    }

    #[tokio::test]
    async fn delegates_each_operation_with_actor_and_request() {
        let seen = seen();
        let backend = backend(&seen);
        let headers = headers();
        let reply = backend
            .execute(request(
                &headers,
                BetaUploadsCommand::CommentCreate {
                    post_id: "post-9".into(),
                },
            ))
            .await
            .unwrap();
        assert_eq!(reply, serde_json::json!({"id": "cu-1"}));
        let reply = backend
            .execute(request(
                &headers,
                BetaUploadsCommand::EditCreate {
                    post_id: "post-9".into(),
                    expected_version: 2,
                },
            ))
            .await
            .unwrap();
        assert_eq!(reply, serde_json::json!({"id": "eu-1"}));
        backend
            .execute(request(
                &headers,
                BetaUploadsCommand::CommentCancel {
                    draft_id: "cu-1".into(),
                },
            ))
            .await
            .unwrap();
        backend
            .execute(request(
                &headers,
                BetaUploadsCommand::EditCancel {
                    draft_id: "eu-1".into(),
                },
            ))
            .await
            .unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "cc:acme.example.test:acme:co:user-1:post-9:upload-key-1".to_owned(),
                "ec:user-1:post-9:2".to_owned(),
                "cx:user-1:cu-1".to_owned(),
                "ex:user-1:eu-1".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn fails_closed_per_operation_without_ports() {
        let backend = PgBetaUploadsBackend::new();
        let headers = headers();
        for (command, code) in [
            (
                BetaUploadsCommand::CommentCreate {
                    post_id: "p1".into(),
                },
                "BETA_COMMENT_UPLOAD_CREATE_PORT_UNAVAILABLE",
            ),
            (
                BetaUploadsCommand::CommentCancel {
                    draft_id: "d1".into(),
                },
                "BETA_COMMENT_UPLOAD_CANCEL_PORT_UNAVAILABLE",
            ),
            (
                BetaUploadsCommand::EditCreate {
                    post_id: "p1".into(),
                    expected_version: 1,
                },
                "BETA_EDIT_UPLOAD_CREATE_PORT_UNAVAILABLE",
            ),
            (
                BetaUploadsCommand::EditCancel {
                    draft_id: "d1".into(),
                },
                "BETA_EDIT_UPLOAD_CANCEL_PORT_UNAVAILABLE",
            ),
        ] {
            let error = backend
                .execute(request(&headers, command))
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        // Missing context headers fail before any port (upload envelope).
        let empty = HeaderMap::new();
        let error = backend
            .execute(request(
                &empty,
                BetaUploadsCommand::CommentCreate {
                    post_id: "p1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_SOCIAL_UNAVAILABLE");
    }

    async fn start(backend: PgBetaUploadsBackend) -> String {
        let target_backend: Arc<dyn BetaUploadsBackend> = Arc::new(backend);
        let router = beta_uploads_router(vec![BetaUploadsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            backend: Some(target_backend),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: &str, raw: &str) -> (u16, Value) {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(path: &str, body: &str, key: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: acme:co\r\nx-erpx-context-user: user-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: {key}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_delegates_all_four_upload_routes() {
        let seen = seen();
        let addr = start(backend(&seen)).await;
        for (path, body, id) in [
            (
                "/api/v1/holdings/acme/beta/comment-uploads",
                "{\"postId\":\"post-9\"}",
                "cu-1",
            ),
            (
                "/api/v1/holdings/acme/beta/post-edit-uploads",
                "{\"postId\":\"post-9\",\"expectedVersion\":2}",
                "eu-1",
            ),
            (
                "/api/v1/holdings/acme/beta/comment-uploads/cu-1",
                "{}",
                "cu-1",
            ),
            (
                "/api/v1/holdings/acme/beta/post-edit-uploads/eu-1",
                "{}",
                "eu-1",
            ),
        ] {
            let (status, body) = http(&addr, &post(path, body, "upload-key-1")).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(body["data"]["id"], id, "{path}");
        }
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "cc:acme.example.test:acme:co:user-1:post-9:upload-key-1".to_owned(),
                "ec:user-1:post-9:2".to_owned(),
                "cx:user-1:cu-1".to_owned(),
                "ex:user-1:eu-1".to_owned(),
            ]
        );
        // An unbound backend behind the router answers the TS 503.
        let addr = start(PgBetaUploadsBackend::new()).await;
        let (status, body) = http(
            &addr,
            &post(
                "/api/v1/holdings/acme/beta/comment-uploads",
                "{\"postId\":\"post-9\"}",
                "upload-key-1",
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "NATIVE_SOCIAL_UNAVAILABLE");
    }
}
