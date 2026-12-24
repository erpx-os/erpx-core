//! Native HTTP write ingress for the workplace Inbox.
//!
//! Mirrors the retained Next POST contract
//! (`POST /inbox/notices` -> `sendNotice`,
//! `POST /inbox/notifications/{id}/state` -> `changeInboxState`): an
//! optional `Origin` must equal the registered Holding origin, a
//! non-empty unique `Idempotency-Key` is required, bodies are bounded
//! JSON objects validated by the domain contracts, and results return
//! in the `{data}` envelope with `private, no-store`. The composition
//! backend opens the serializable unit and runs the owner application
//! use cases; this router only transports validated commands, exactly
//! like the read ingress in `inbox_http`.
use crate::adapters::http_ingress::{bounded, json_body, unique_header, valid_origin};
use crate::domain::inbox_write::{
    InboxStateInput, InboxStateReceipt, NoticeInput, NoticeReceipt, parse_notice_input,
    parse_state_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type InboxWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum InboxWriteKind {
    SendNotice(NoticeInput),
    ChangeState {
        id: String,
        state: InboxStateInput,
    },
}

pub struct InboxWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: String,
    pub kind: InboxWriteKind,
}

pub enum InboxWriteReply {
    Notice(NoticeReceipt),
    State(InboxStateReceipt),
}

/// Composition backend: resolves the signed actor, opens the Holding
/// serializable unit and runs `application::inbox_write` with the owner
/// repository plus the visibility/field ports. Missing transport fails
/// closed at the gateway, never a TypeScript fallback.
pub trait InboxWriteBackend: Send + Sync {
    fn write<'a>(
        &'a self,
        request: InboxWriteRequest<'a>,
    ) -> InboxWriteFuture<'a, InboxWriteReply>;
}

#[derive(Clone)]
pub struct InboxWriteTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn InboxWriteBackend>,
}

pub struct InboxWriteState {
    targets: BTreeMap<(String, String), InboxWriteTarget>,
}

impl InboxWriteState {
    pub fn new(targets: Vec<InboxWriteTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "INBOX_WRITE_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained route key rule: present and non-empty. Bounded/unambiguous
/// transport checks live in `http_ingress` for other command families;
/// the Inbox route only requires one non-empty value.
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })
}

fn check_origin(target: &InboxWriteTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        None => Ok(()),
        // The retained guard tests truthiness (`if (origin && ...)`), so an
        // empty Origin value passes exactly like an absent one.
        Some("") => Ok(()),
        Some(value) if value == target.origin => Ok(()),
        Some(_) => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

fn status(error: &BusinessError) -> StatusCode {
    // The retained envelope maps NOTICE_RATE_LIMIT to 429; the shared
    // FailureKind vocabulary has no rate-limit kind, so the code carries it.
    if error.code == "NOTICE_RATE_LIMIT" {
        return StatusCode::TOO_MANY_REQUESTS;
    }
    crate::adapters::http_ingress::status(error.kind)
}

fn error_response(error: BusinessError) -> Response {
    (
        status(&error),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub fn inbox_write_router(targets: Vec<InboxWriteTarget>) -> Result<Router, BusinessError> {
    let state = InboxWriteState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/notices",
            post(send_notice),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/notifications/{notification_id}/state",
            post(change_state),
        )
        .with_state(Arc::new(state)))
}

fn target<'a>(
    state: &'a InboxWriteState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a InboxWriteTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn execute(
    state: Arc<InboxWriteState>,
    slug: String,
    build: impl FnOnce(serde_json::Value) -> Result<InboxWriteKind, BusinessError>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        // Retained order: Origin, then Idempotency-Key, then holding
        // resolution (the route guards run before `requireWorkContext`).
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        match unique_header(&headers, header::ORIGIN)? {
            None | Some("") => {}
            Some(value) if valid_origin(host, value) => {}
            Some(_) => {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
        }
        let key = command_key(&headers)?;
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let body = json_body(request).await?;
        let kind = build(body)?;
        target
            .backend
            .write(InboxWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key,
                kind,
            })
            .await
    }
    .await;
    match result {
        Ok(InboxWriteReply::Notice(receipt)) => bounded(receipt),
        Ok(InboxWriteReply::State(receipt)) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

pub async fn send_notice(
    State(state): State<Arc<InboxWriteState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    execute(
        state,
        slug,
        |body| Ok(InboxWriteKind::SendNotice(parse_notice_input(&body)?)),
        request,
    )
    .await
}

pub async fn change_state(
    State(state): State<Arc<InboxWriteState>>,
    Path((slug, notification_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    execute(
        state,
        slug,
        |body| {
            Ok(InboxWriteKind::ChangeState {
                id: notification_id,
                state: parse_state_input(&body)?,
            })
        },
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        body::{Body, to_bytes},
        header::HeaderValue,
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        writes: Mutex<Vec<String>>,
        failure: Option<BusinessError>,
    }

    impl InboxWriteBackend for FakeBackend {
        fn write<'a>(
            &'a self,
            request: InboxWriteRequest<'a>,
        ) -> InboxWriteFuture<'a, InboxWriteReply> {
            let label = match &request.kind {
                InboxWriteKind::SendNotice(input) => {
                    format!("notice:{}:{}", input.title, request.key)
                }
                InboxWriteKind::ChangeState { id, .. } => format!("state:{id}"),
            };
            self.writes.lock().unwrap().push(label);
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(match request.kind {
                    InboxWriteKind::SendNotice(_) => InboxWriteReply::Notice(NoticeReceipt {
                        id: format!("notice-{}", request.key),
                        recipient_count: 1,
                    }),
                    InboxWriteKind::ChangeState { id, .. } => {
                        InboxWriteReply::State(InboxStateReceipt {
                            id,
                            read_at: Some(5),
                            archived_at: None,
                        })
                    }
                })
            })
        }
    }

    fn make_target(backend: Arc<FakeBackend>) -> InboxWriteTarget {
        InboxWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(target: InboxWriteTarget) -> Arc<InboxWriteState> {
        Arc::new(InboxWriteState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn post_request(body: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone());
        target.origin = "http://acme.example.test".into();
        assert!(inbox_write_router(vec![target]).is_err());
        assert!(inbox_write_router(vec![make_target(backend.clone()), make_target(backend.clone())]).is_err());
        assert!(inbox_write_router(vec![make_target(Arc::new(FakeBackend::default()))]).is_ok());
        let mut empty_host = make_target(backend.clone());
        empty_host.host = String::new();
        empty_host.origin = "https://".into();
        assert!(inbox_write_router(vec![empty_host]).is_err());
        let mut empty_slug = make_target(backend.clone());
        empty_slug.holding_slug = String::new();
        assert!(inbox_write_router(vec![empty_slug]).is_err());
        let mut malformed_host = make_target(backend.clone());
        malformed_host.host = "acme.example.test/evil".into();
        malformed_host.origin = "https://acme.example.test/evil".into();
        assert!(inbox_write_router(vec![malformed_host]).is_err());
    }

    #[tokio::test]
    async fn send_notice_requires_key_and_returns_the_receipt_envelope() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = r#"{"title":"Hi","body":"B","recipients":["u-2"]}"#;
        let response = send_notice(
            State(state.clone()),
            Path("acme".into()),
            post_request(payload, None),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");

        let response = send_notice(
            State(state),
            Path("acme".into()),
            post_request(payload, Some("key-0001")),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "notice-key-0001");
        assert_eq!(value["data"]["recipientCount"], 1);
        assert_eq!(backend.writes.lock().unwrap().as_slice(), ["notice:Hi:key-0001"]);
    }

    #[tokio::test]
    async fn send_notice_rejects_bad_origin_and_bad_input() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let mut request = post_request(r#"{"title":"t","body":"b","recipients":["u"]}"#, Some("k"));
        request
            .headers_mut()
            .insert(header::ORIGIN, HeaderValue::from_static("https://evil.test"));
        let (status, value) = body(send_notice(State(state.clone()), Path("acme".into()), request).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        let (status, value) = body(
            send_notice(
                State(state),
                Path("acme".into()),
                post_request(r#"{"title":"t","body":"b"}"#, Some("key-0002")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn change_state_validates_body_and_keeps_backend_errors() {
        let backend = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::NotFound,
                "INBOX_ITEM_NOT_FOUND",
                "This update is unavailable.",
            )),
            ..FakeBackend::default()
        });
        let state = state(make_target(backend.clone()));
        let (status, value) = body(
            change_state(
                State(state.clone()),
                Path(("acme".into(), "d-1".into())),
                post_request(r#"{}"#, Some("key-0003")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_INBOX_STATE");

        let (status, value) = body(
            change_state(
                State(state),
                Path(("acme".into(), "d-1".into())),
                post_request(r#"{"read":true}"#, Some("key-0003")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "INBOX_ITEM_NOT_FOUND");
        assert_eq!(backend.writes.lock().unwrap().as_slice(), ["state:d-1"]);
        assert_eq!(StatusCode::TOO_MANY_REQUESTS.as_u16(), 429);
        let _ = json!({});
    }

    #[tokio::test]
    async fn notice_success_exact_body_without_origin_and_with_short_key() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = r#"{"title":"Hi","body":"B","recipients":["u-2"]}"#;
        // Retained route: absent Origin passes; the key only needs to be
        // non-empty (no length bound), so `k1` is a valid key.
        let mut request = post_request(payload, Some("k1"));
        request.headers_mut().remove(header::ORIGIN);
        let response = send_notice(State(state.clone()), Path("acme".into()), request).await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, json!({"data":{"id":"notice-k1","recipientCount":1}}));
        // An empty Origin value is falsy in the retained guard and passes.
        let mut request = post_request(payload, Some("k1"));
        request
            .headers_mut()
            .insert(header::ORIGIN, HeaderValue::from_static(""));
        let (status, value) = body(
            send_notice(State(state), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, json!({"data":{"id":"notice-k1","recipientCount":1}}));
        assert_eq!(
            backend.writes.lock().unwrap().as_slice(),
            ["notice:Hi:k1", "notice:Hi:k1"]
        );
    }

    #[tokio::test]
    async fn change_state_success_exact_body() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend));
        let (status, value) = body(
            change_state(
                State(state),
                Path(("acme".into(), "d-1".into())),
                post_request(r#"{"read":true,"archived":false}"#, Some("key-0004")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            json!({"data":{"id":"d-1","readAt":5,"archivedAt":null}})
        );
    }

    #[tokio::test]
    async fn origin_and_key_guards_run_before_holding_resolution() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = r#"{"title":"t","body":"b","recipients":["u"]}"#;
        // Retained order: a bad Origin wins over an unknown holding.
        let mut request = post_request(payload, Some("key-0005"));
        request.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.test"),
        );
        let (status, value) = body(
            send_notice(State(state.clone()), Path("ghost".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            value,
            json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}})
        );
        // A missing key also wins over an unknown holding.
        let (status, value) = body(
            send_notice(
                State(state.clone()),
                Path("ghost".into()),
                post_request(payload, None),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}})
        );
        // Only then does holding resolution fail.
        let (status, value) = body(
            send_notice(
                State(state),
                Path("ghost".into()),
                post_request(payload, Some("key-0005")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            json!({"error":{"code":"NOT_FOUND","message":"Not found."}})
        );
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn empty_key_is_required_error_exact_body() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend));
        let (status, value) = body(
            send_notice(
                State(state),
                Path("acme".into()),
                post_request(r#"{"title":"t","body":"b","recipients":["u"]}"#, Some("")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}})
        );
    }

    #[tokio::test]
    async fn backend_rate_limit_and_forbidden_map_exactly() {
        // The application emits NOTICE_RATE_LIMIT as InvalidInput; the
        // retained envelope status for it is 429.
        let limited = Arc::new(FakeBackend {
            failure: Some(BusinessError::invalid(
                "NOTICE_RATE_LIMIT",
                "Try again after your notice limit resets.",
            )),
            ..FakeBackend::default()
        });
        let (status, value) = body(
            send_notice(
                State(state(make_target(limited))),
                Path("acme".into()),
                post_request(
                    r#"{"title":"t","body":"b","recipients":["u"]}"#,
                    Some("key-0006"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            value,
            json!({"error":{"code":"NOTICE_RATE_LIMIT","message":"Try again after your notice limit resets."}})
        );

        let forbidden = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Forbidden,
                "BROADCAST_FORBIDDEN",
                "Your role cannot broadcast notices.",
            )),
            ..FakeBackend::default()
        });
        let (status, value) = body(
            change_state(
                State(state(make_target(forbidden))),
                Path(("acme".into(), "d-1".into())),
                post_request(r#"{"read":true}"#, Some("key-0007")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            value,
            json!({"error":{"code":"BROADCAST_FORBIDDEN","message":"Your role cannot broadcast notices."}})
        );
    }

    #[tokio::test]
    async fn malformed_and_nonobject_bodies_exact_errors() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        // Unparseable JSON fails at the bounded ingress before validation.
        let (status, value) = body(
            send_notice(
                State(state.clone()),
                Path("acme".into()),
                post_request("{not json", Some("key-0008")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"INVALID_JSON","message":"Provide a valid collaboration command."}})
        );
        // A JSON array is not a command object.
        let (status, value) = body(
            change_state(
                State(state),
                Path(("acme".into(), "d-1".into())),
                post_request("[]", Some("key-0008")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"COLLABORATION_INPUT_INVALID","message":"Provide a valid collaboration value."}})
        );
        assert!(backend.writes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn duplicate_key_missing_host_and_state_cache_exact() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = r#"{"title":"t","body":"b","recipients":["u"]}"#;
        // Two Idempotency-Key values are ambiguous and fail closed.
        let mut request = post_request(payload, Some("key-0009"));
        request.headers_mut().append(
            header::HeaderName::from_static("idempotency-key"),
            HeaderValue::from_static("key-0010"),
        );
        let (status, value) = body(
            send_notice(State(state.clone()), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value,
            json!({"error":{"code":"COLLABORATION_REQUEST_INVALID","message":"Use one unambiguous request header value."}})
        );
        // Without a Host the holding cannot resolve: retained 404 envelope.
        let mut request = post_request(payload, Some("key-0009"));
        request.headers_mut().remove(header::HOST);
        let (status, value) = body(
            send_notice(State(state.clone()), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            value,
            json!({"error":{"code":"NOT_FOUND","message":"Not found."}})
        );
        assert!(backend.writes.lock().unwrap().is_empty());
        // State success carries the same private cache header as notices.
        let response = change_state(
            State(state),
            Path(("acme".into(), "d-1".into())),
            post_request(r#"{"archived":true}"#, Some("key-0011")),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            json!({"data":{"id":"d-1","readAt":5,"archivedAt":null}})
        );
    }

    #[tokio::test]
    async fn duplicate_host_and_malformed_slug_fail_before_write() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let payload = r#"{"title":"t","body":"b","recipients":["u"]}"#;
        let mut request = post_request(payload, Some("key-0012"));
        request
            .headers_mut()
            .append(header::HOST, HeaderValue::from_static("other.example.test"));
        let (status, value) = body(
            send_notice(State(state.clone()), Path("acme".into()), request).await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COLLABORATION_REQUEST_INVALID");
        for slug in ["", "acme/inbox", " acme"] {
            let (status, value) = body(
                send_notice(
                    State(state.clone()),
                    Path(slug.into()),
                    post_request(payload, Some("key-0012")),
                )
                .await,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{slug:?}");
            assert_eq!(value["error"]["code"], "NOT_FOUND");
        }
        let (status, value) = body(
            change_state(
                State(state),
                Path(("acme/inbox".into(), "d-1".into())),
                post_request(r#"{"read":true}"#, Some("key-0012")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert!(backend.writes.lock().unwrap().is_empty());
    }
}
