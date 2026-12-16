//! Native HTTP ingress for the Collaboration push-session writes.
//!
//! Transport facts only: exact registered Holding host/slug, browser origin,
//! bounded JSON and stable error envelopes, mirroring the workplace
//! `POST/DELETE /push` and `DELETE /push/session` routes. Session resolution,
//! current work context, landing-path computation, sealing configuration and
//! the serializable owner unit belong to the composition backend, which must
//! implement [`PushSessionHttpBackend`] (and call the application functions in
//! `crate::application::push_session`). The `preferences` action dispatches
//! to the backend like the TS route (`savePushPreferences`); backends that
//! do not own it keep the fail-closed trait default.
use crate::adapters::http_ingress::{
    BODY_LIMIT, bounded, error_response, unique_header, valid_origin,
};
use crate::application::push_session::{
    RegisterPushReceipt, RemovePushReceipt, SavePushPreferencesReceipt,
};
use crate::domain::web_push_codec::{JsString, RawJson};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State,
    body::to_bytes,
    header,
    routing::{delete, post},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type PushSessionHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PushSessionRegisterRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Raw `subscription` value with UTF-16 units intact; domain validation
    /// owns its error codes.
    pub subscription: &'a RawJson,
    /// Raw `frontCompanySlug` value from the subscribe body, when it is a
    /// string. Only the Front-host landing port consumes it (TS route
    /// `frontCompanySlug`); validation and errors are its contract.
    pub front_company_slug: Option<&'a str>,
}

pub struct PushSessionRemoveDeviceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// String `endpoint` from the DELETE body (raw units), if supplied.
    pub endpoint: Option<&'a JsString>,
}

pub struct PushSessionCurrentRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub origin: Option<&'a str>,
    pub expected_origin: &'a str,
}

pub struct PushSessionPreferencesRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Raw `preferences` value; the backend converts it lossily for the
    /// scalar-only preference parser (see `RawJson::to_value_lossy`).
    pub preferences: &'a RawJson,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PUSH_SESSION_UNAVAILABLE",
        "A native push session operation is not available.",
    )
}

/// Composition-owned session/company/unit adapter. Defaults fail closed so
/// an unwired backend can never mutate push state.
pub trait PushSessionHttpBackend: Send + Sync {
    fn register<'a>(
        &'a self,
        _request: PushSessionRegisterRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RegisterPushReceipt> {
        Box::pin(async { Err(unavailable()) })
    }
    fn remove_device<'a>(
        &'a self,
        _request: PushSessionRemoveDeviceRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
        Box::pin(async { Err(unavailable()) })
    }
    fn remove_current_session<'a>(
        &'a self,
        _request: PushSessionCurrentRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
        Box::pin(async { Err(unavailable()) })
    }
    /// TS `action:"preferences"` (`savePushPreferences`). Defaults fail
    /// closed so a backend that does not own the preferences save can
    /// never mutate preference state.
    fn preferences<'a>(
        &'a self,
        _request: PushSessionPreferencesRequest<'a>,
    ) -> PushSessionHttpFuture<'a, SavePushPreferencesReceipt> {
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone)]
pub struct PushSessionHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PushSessionHttpBackend>,
}

pub struct PushSessionHttpState {
    targets: BTreeMap<(String, String), PushSessionHttpTarget>,
}

impl PushSessionHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<PushSessionHttpTarget>) -> Result<Self, BusinessError> {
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
                    "PUSH_SESSION_HTTP_CONFIGURATION_INVALID",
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

pub fn push_session_router(targets: Vec<PushSessionHttpTarget>) -> Result<Router, BusinessError> {
    let state = PushSessionHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/push",
            post(register).delete(remove_device),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/push/session",
            delete(remove_current_session),
        )
        .with_state(Arc::new(state)))
}

fn target<'a>(
    state: &'a PushSessionHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PushSessionHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(target: &PushSessionHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        Some(value) if value == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use this workspace's own origin.",
        )),
    }
}

pub async fn register(
    State(state): State<Arc<PushSessionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        // Bounded parse with the shared ingress codes, but no object
        // requirement: the TS route dispatched on `input?.action`, so any
        // non-object JSON falls through to INVALID_PUSH_ACTION below. The
        // raw codec keeps UTF-16 units, so a lone-surrogate endpoint reaches
        // validation, hashing and sealing exactly as the JS string did.
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
            })?;
        let raw = RawJson::parse(&bytes).map_err(|_| {
            BusinessError::invalid("INVALID_JSON", "Provide a valid collaboration command.")
        })?;
        let action = raw.get("action").and_then(RawJson::as_js_str);
        match action {
            Some(action) if action.eq_str("subscribe") => {
                let subscription = raw.get("subscription").cloned().unwrap_or(RawJson::Null);
                // The slug gate is ASCII-only, so its lossy view decides it
                // identically (a lone unit becomes U+FFFD and fails).
                let front_company_slug = raw.get("frontCompanySlug").and_then(RawJson::str_lossy);
                let receipt = target
                    .backend
                    .register(PushSessionRegisterRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        subscription: &subscription,
                        front_company_slug: front_company_slug.as_deref(),
                    })
                    .await?;
                Ok(bounded(receipt))
            }
            Some(action) if action.eq_str("preferences") => {
                let preferences = raw.get("preferences").cloned().unwrap_or(RawJson::Null);
                let receipt = target
                    .backend
                    .preferences(PushSessionPreferencesRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        preferences: &preferences,
                    })
                    .await?;
                Ok(bounded(receipt))
            }
            _ => Err(BusinessError::invalid(
                "INVALID_PUSH_ACTION",
                "Choose a push settings action.",
            )),
        }
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

pub async fn remove_device(
    State(state): State<Arc<PushSessionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        // The TS route tolerates an empty/unparseable DELETE body as `{}`.
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .unwrap_or_default();
        let raw = if body.is_empty() {
            RawJson::Obj(Vec::new())
        } else {
            RawJson::parse(&body).unwrap_or(RawJson::Null)
        };
        let endpoint = raw.get("endpoint").and_then(RawJson::as_js_str).cloned();
        target
            .backend
            .remove_device(PushSessionRemoveDeviceRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                endpoint: endpoint.as_ref(),
            })
            .await
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

pub async fn remove_current_session(
    State(state): State<Arc<PushSessionHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?.clone();
        // No HTTP-layer origin assertion here: the application cleanup owns
        // origin-then-auth precedence (see application::push_session).
        let origin = unique_header(&headers, header::ORIGIN)?;
        target
            .backend
            .remove_current_session(PushSessionCurrentRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                origin,
                expected_origin: &target.origin,
            })
            .await
    }
    .await;
    match result {
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::push_session::push_disabled;
    use erpx_platform_runtime_server::public::http_support::{
        HeaderValue, StatusCode,
        body::{Body, to_bytes},
    };
    use serde_json::{Value, json};
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        calls: Mutex<Vec<String>>,
        failure: Option<BusinessError>,
    }

    impl PushSessionHttpBackend for FakeBackend {
        fn register<'a>(
            &'a self,
            request: PushSessionRegisterRequest<'a>,
        ) -> PushSessionHttpFuture<'a, RegisterPushReceipt> {
            self.calls.lock().unwrap().push(format!(
                "register:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                request
                    .subscription
                    .get("endpoint")
                    .and_then(RawJson::as_js_str)
                    .map(JsString::lossy)
                    .unwrap_or_else(|| "null".into()),
                request.front_company_slug.unwrap_or("<none>")
            ));
            let failure = self.failure.clone();
            Box::pin(async move { failure.map_or(Ok(RegisterPushReceipt { enabled: true }), Err) })
        }
        fn remove_device<'a>(
            &'a self,
            request: PushSessionRemoveDeviceRequest<'a>,
        ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
            self.calls.lock().unwrap().push(format!(
                "remove-device:{}",
                request
                    .endpoint
                    .map(JsString::lossy)
                    .unwrap_or_else(|| "<session>".into())
            ));
            let failure = self.failure.clone();
            Box::pin(async move { failure.map_or(Ok(RemovePushReceipt { removed: true }), Err) })
        }
        fn remove_current_session<'a>(
            &'a self,
            request: PushSessionCurrentRequest<'a>,
        ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
            self.calls.lock().unwrap().push(format!(
                "current:{}:{}",
                request.origin.unwrap_or("<none>"),
                request.expected_origin
            ));
            let failure = self.failure.clone();
            Box::pin(async move { failure.map_or(Ok(RemovePushReceipt { removed: true }), Err) })
        }
        fn preferences<'a>(
            &'a self,
            request: PushSessionPreferencesRequest<'a>,
        ) -> PushSessionHttpFuture<'a, SavePushPreferencesReceipt> {
            self.calls.lock().unwrap().push(format!(
                "preferences:{}:{}",
                request.holding_slug,
                request
                    .preferences
                    .get("work")
                    .and_then(|value| match value {
                        RawJson::Bool(work) => Some(*work),
                        _ => None,
                    })
                    .map(|work| work.to_string())
                    .unwrap_or_else(|| "null".into())
            ));
            let failure = self.failure.clone();
            Box::pin(
                async move { failure.map_or(Ok(SavePushPreferencesReceipt { saved: true }), Err) },
            )
        }
    }

    fn state(backend: Arc<FakeBackend>) -> Arc<PushSessionHttpState> {
        Arc::new(PushSessionHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".into(), "acme".into()),
                PushSessionHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend,
                },
            )]),
        })
    }

    fn request(method: &str, body: &str, origin: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend: Arc<dyn PushSessionHttpBackend> = Arc::new(FakeBackend::default());
        let target = |origin: &str| PushSessionHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: origin.into(),
            backend: backend.clone(),
        };
        assert!(push_session_router(vec![target("http://acme.example.test")]).is_err());
        assert!(
            push_session_router(vec![
                target("https://acme.example.test"),
                target("https://acme.example.test"),
            ])
            .is_err()
        );
        assert!(push_session_router(vec![target("https://acme.example.test")]).is_ok());
    }

    #[tokio::test]
    async fn register_requires_exact_origin_and_subscribe_action() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let good = r#"{"action":"subscribe","subscription":{"endpoint":"https://fcm.googleapis.com/fcm/send/x"}}"#;
        let (status, value) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request("POST", good, Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["enabled"], true);

        let (status, value) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request("POST", good, Some("https://evil.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        // TS route semantics: the preferences action dispatches to the
        // backend save with the raw `preferences` value.
        let (status, value) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"preferences","preferences":{"work":true}}"#,
                    Some("https://acme.example.test"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["saved"], true);

        let (status, value) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"unsubscribe"}"#,
                    Some("https://acme.example.test"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_PUSH_ACTION");

        let (status, _) = body(
            register(
                State(st.clone()),
                Path("missing".into()),
                request("POST", good, Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            *backend.calls.lock().unwrap(),
            [
                "register:acme.example.test:acme:https://fcm.googleapis.com/fcm/send/x:<none>",
                "preferences:acme:true"
            ],
            "only the valid subscribe and preferences calls reach the backend"
        );
    }

    #[tokio::test]
    async fn register_surfaces_backend_business_errors() {
        let backend = Arc::new(FakeBackend {
            failure: Some(push_disabled()),
            ..Default::default()
        });
        let (status, value) = body(
            register(
                State(state(backend)),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"subscribe","subscription":{}}"#,
                    Some("https://acme.example.test"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "PUSH_DISABLED");
    }

    #[tokio::test]
    async fn remove_device_tolerates_empty_body_and_reads_string_endpoint() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let (status, value) = body(
            remove_device(
                State(st.clone()),
                Path("acme".into()),
                request("DELETE", "", Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["removed"], true);

        let (status, _) = body(
            remove_device(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "DELETE",
                    r#"{"endpoint":"https://fcm.googleapis.com/fcm/send/x"}"#,
                    Some("https://acme.example.test"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // Non-string endpoint and broken JSON both degrade to session removal.
        let (status, _) = body(
            remove_device(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "DELETE",
                    r#"{"endpoint":42}"#,
                    Some("https://acme.example.test"),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = body(
            remove_device(
                State(st.clone()),
                Path("acme".into()),
                request("DELETE", "not json", Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            *backend.calls.lock().unwrap(),
            [
                "remove-device:<session>",
                "remove-device:https://fcm.googleapis.com/fcm/send/x",
                "remove-device:<session>",
                "remove-device:<session>",
            ]
        );

        let (status, value) = body(
            remove_device(
                State(st),
                Path("acme".into()),
                request("DELETE", "{}", Some("https://evil.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    #[tokio::test]
    async fn subscribe_and_remove_preserve_lone_surrogate_endpoint_units() {
        #[derive(Default)]
        struct UnitsBackend {
            endpoints: Mutex<Vec<Vec<u16>>>,
        }
        impl PushSessionHttpBackend for UnitsBackend {
            fn register<'a>(
                &'a self,
                request: PushSessionRegisterRequest<'a>,
            ) -> PushSessionHttpFuture<'a, RegisterPushReceipt> {
                let endpoint = request
                    .subscription
                    .get("endpoint")
                    .and_then(RawJson::as_js_str)
                    .map(|value| value.units().to_vec())
                    .unwrap_or_default();
                self.endpoints.lock().unwrap().push(endpoint);
                Box::pin(async { Ok(RegisterPushReceipt { enabled: true }) })
            }
            fn remove_device<'a>(
                &'a self,
                request: PushSessionRemoveDeviceRequest<'a>,
            ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
                self.endpoints.lock().unwrap().push(
                    request
                        .endpoint
                        .map(|value| value.units().to_vec())
                        .unwrap_or_default(),
                );
                Box::pin(async { Ok(RemovePushReceipt { removed: true }) })
            }
        }
        let backend = Arc::new(UnitsBackend::default());
        let wired: Arc<dyn PushSessionHttpBackend> = backend.clone();
        let st = Arc::new(PushSessionHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".into(), "acme".into()),
                PushSessionHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: wired,
                },
            )]),
        });
        let subscribe = r#"{"action":"subscribe","subscription":{"endpoint":"https://fcm.googleapis.com/fcm/send/\ud800"}}"#;
        let (status, _) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request("POST", subscribe, Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let remove = r#"{"endpoint":"https://fcm.googleapis.com/fcm/send/\ud801"}"#;
        let (status, _) = body(
            remove_device(
                State(st),
                Path("acme".into()),
                request("DELETE", remove, Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let seen = backend.endpoints.lock().unwrap();
        assert_eq!(seen[0].last(), Some(&0xD800));
        assert_eq!(seen[1].last(), Some(&0xD801));
        assert_ne!(seen[0], seen[1]);
    }

    #[tokio::test]
    async fn current_session_passes_origin_facts_without_http_assertion() {
        let backend = Arc::new(FakeBackend::default());
        let (status, value) = body(
            remove_current_session(
                State(state(backend.clone())),
                Path("acme".into()),
                request("DELETE", "", Some("https://evil.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["removed"], true);
        assert_eq!(
            *backend.calls.lock().unwrap(),
            ["current:https://evil.test:https://acme.example.test"]
        );
    }

    #[tokio::test]
    async fn unwired_backend_fails_closed() {
        struct Bare;
        impl PushSessionHttpBackend for Bare {}
        let backend: Arc<dyn PushSessionHttpBackend> = Arc::new(Bare);
        let st = Arc::new(PushSessionHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".into(), "acme".into()),
                PushSessionHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend,
                },
            )]),
        });
        let (status, value) = body(
            remove_current_session(
                State(st),
                Path("acme".into()),
                request("DELETE", "", Some("https://acme.example.test")),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "NATIVE_PUSH_SESSION_UNAVAILABLE");
        let _ = json!({"x": 1});
        let _ = HeaderValue::from_static("x");
    }

    const FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use this workspace's own origin.");
    const ACTION: (&str, &str) = ("INVALID_PUSH_ACTION", "Choose a push settings action.");
    const REQUEST_INVALID: (&str, &str) = (
        "COLLABORATION_REQUEST_INVALID",
        "Use one unambiguous request header value.",
    );
    const INVALID_JSON: (&str, &str) = ("INVALID_JSON", "Provide a valid collaboration command.");
    const TOO_LARGE: (&str, &str) = ("INPUT_TOO_LARGE", "Shorten the content before saving.");
    const UNAVAILABLE: (&str, &str) = (
        "NATIVE_PUSH_SESSION_UNAVAILABLE",
        "A native push session operation is not available.",
    );

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn raw(response: Response) -> (StatusCode, String, HeaderMap) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap(), headers)
    }

    fn assert_success(response: &HeaderMap, expected_bytes: &str, text: &str) {
        assert_eq!(text, expected_bytes);
        assert_eq!(response["content-type"], "application/json");
        assert_eq!(response["cache-control"], "private, no-store");
        assert_eq!(response["referrer-policy"], "no-referrer");
        assert_eq!(response["x-content-type-options"], "nosniff");
    }

    fn assert_error(
        headers: &HeaderMap,
        text: &str,
        status: StatusCode,
        expected_status: StatusCode,
        error: (&str, &str),
    ) {
        assert_eq!(status, expected_status);
        assert_eq!(text, exact_error(error.0, error.1));
        assert_eq!(headers["content-type"], "application/json");
        assert!(!headers.contains_key("cache-control"));
    }

    fn raw_request(method: &str, path_headers: &[(&str, &str)], body: String) -> Request {
        let mut builder = Request::builder().method(method);
        for (name, value) in path_headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body)).unwrap()
    }

    #[tokio::test]
    async fn successes_are_exact_bytes_with_secured_headers() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let good = "https://acme.example.test";

        let (status, text, headers) = raw(
            register(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"subscribe","subscription":{"endpoint":"https://fcm.googleapis.com/fcm/send/x"}}"#,
                    Some(good),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_success(&headers, r#"{"data":{"enabled":true}}"#, &text);

        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            request(
                "POST",
                r#"{"action":"preferences","preferences":{"work":true}}"#,
                Some(good),
            ),
        )
        .await)
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_success(&headers, r#"{"data":{"saved":true}}"#, &text);

        let (status, text, headers) = raw(remove_device(
            State(st.clone()),
            Path("acme".into()),
            request("DELETE", "{}", Some(good)),
        )
        .await)
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_success(&headers, r#"{"data":{"removed":true}}"#, &text);

        let (status, text, headers) = raw(remove_current_session(
            State(st.clone()),
            Path("acme".into()),
            request("DELETE", "", Some(good)),
        )
        .await)
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_success(&headers, r#"{"data":{"removed":true}}"#, &text);
    }

    #[tokio::test]
    async fn register_rejections_are_exact_and_never_reach_backend() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let good = "https://acme.example.test";
        let subscribe = r#"{"action":"subscribe","subscription":{"endpoint":"https://fcm.googleapis.com/fcm/send/x"}}"#;

        let rejected = |status: StatusCode,
                        text: String,
                        headers: HeaderMap,
                        expected: StatusCode,
                        error: (&str, &str)| {
            assert_error(&headers, &text, status, expected, error);
            assert!(backend.calls.lock().unwrap().is_empty());
        };

        // Foreign and absent Origin are the TS 403 before any body reading.
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            request("POST", subscribe, Some("https://evil.test")),
        )
        .await)
        .await;
        rejected(status, text, headers, StatusCode::FORBIDDEN, ORIGIN);
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            request("POST", subscribe, None),
        )
        .await)
        .await;
        rejected(status, text, headers, StatusCode::FORBIDDEN, ORIGIN);

        // Unregistered slug and missing Host are the stable 404.
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("missing".into()),
            request("POST", subscribe, Some(good)),
        )
        .await)
        .await;
        rejected(status, text, headers, StatusCode::NOT_FOUND, FOUND);
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            raw_request(
                "POST",
                &[("origin", good), ("content-type", "application/json")],
                subscribe.to_owned(),
            ),
        )
        .await)
        .await;
        rejected(status, text, headers, StatusCode::NOT_FOUND, FOUND);

        // Duplicate Origin is ambiguous ingress, never a backend call.
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            raw_request(
                "POST",
                &[
                    ("host", "acme.example.test"),
                    ("origin", good),
                    ("origin", good),
                    ("content-type", "application/json"),
                ],
                subscribe.to_owned(),
            ),
        )
        .await)
        .await;
        rejected(
            status,
            text,
            headers,
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        // TS dispatched on `input?.action`: unknown, non-string and every
        // non-object JSON value are INVALID_PUSH_ACTION, not input errors.
        for text_body in [
            r#"{"action":"unsubscribe"}"#,
            r#"{"action":42}"#,
            r#"{}"#,
            "[]",
            r#""subscribe""#,
            "42",
            "null",
            "true",
        ] {
            let (status, text, headers) = raw(register(
                State(st.clone()),
                Path("acme".into()),
                request("POST", text_body, Some(good)),
            )
            .await)
            .await;
            rejected(
                status,
                text,
                headers,
                StatusCode::UNPROCESSABLE_ENTITY,
                ACTION,
            );
        }

        // Unparseable and empty bodies keep the bounded-ingress 422 codes.
        for text_body in ["not json", ""] {
            let (status, text, headers) = raw(register(
                State(st.clone()),
                Path("acme".into()),
                request("POST", text_body, Some(good)),
            )
            .await)
            .await;
            rejected(
                status,
                text,
                headers,
                StatusCode::UNPROCESSABLE_ENTITY,
                INVALID_JSON,
            );
        }

        let oversized = "a".repeat(192_001);
        let (status, text, headers) = raw(register(
            State(st.clone()),
            Path("acme".into()),
            request("POST", &oversized, Some(good)),
        )
        .await)
        .await;
        rejected(
            status,
            text,
            headers,
            StatusCode::UNPROCESSABLE_ENTITY,
            TOO_LARGE,
        );
    }

    #[tokio::test]
    async fn register_passes_front_company_slug_fact_verbatim() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let good = "https://acme.example.test";

        let (status, _) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"subscribe","subscription":{},"frontCompanySlug":"front-co"}"#,
                    Some(good),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // A non-string slug reaches the backend as no slug; the front-host
        // gate in the backend owns INVALID_FRONT_COMPANY.
        let (status, _) = body(
            register(
                State(st.clone()),
                Path("acme".into()),
                request(
                    "POST",
                    r#"{"action":"subscribe","subscription":{},"frontCompanySlug":42}"#,
                    Some(good),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            *backend.calls.lock().unwrap(),
            [
                "register:acme.example.test:acme:null:front-co",
                "register:acme.example.test:acme:null:<none>"
            ]
        );
    }

    #[tokio::test]
    async fn remove_rejections_are_exact_and_never_reach_backend() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let good = "https://acme.example.test";

        let (status, text, headers) = raw(remove_device(
            State(st.clone()),
            Path("acme".into()),
            request("DELETE", "{}", None),
        )
        .await)
        .await;
        assert_error(&headers, &text, status, StatusCode::FORBIDDEN, ORIGIN);
        assert!(backend.calls.lock().unwrap().is_empty());

        let (status, text, headers) = raw(remove_device(
            State(st.clone()),
            Path("missing".into()),
            request("DELETE", "{}", Some(good)),
        )
        .await)
        .await;
        assert_error(&headers, &text, status, StatusCode::NOT_FOUND, FOUND);
        assert!(backend.calls.lock().unwrap().is_empty());

        // Current-session cleanup owns origin precedence in the backend;
        // only ambiguous ingress is rejected at this layer.
        let (status, text, headers) = raw(remove_current_session(
            State(st.clone()),
            Path("acme".into()),
            raw_request(
                "DELETE",
                &[
                    ("host", "acme.example.test"),
                    ("origin", "https://evil.test"),
                    ("origin", "https://evil.test"),
                ],
                String::new(),
            ),
        )
        .await)
        .await;
        assert_error(
            &headers,
            &text,
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(backend.calls.lock().unwrap().is_empty());

        let (status, text, headers) = raw(remove_current_session(
            State(st.clone()),
            Path("acme".into()),
            request("DELETE", "", None),
        )
        .await)
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_success(&headers, r#"{"data":{"removed":true}}"#, &text);
        assert_eq!(
            *backend.calls.lock().unwrap(),
            ["current:<none>:https://acme.example.test"]
        );
    }

    #[tokio::test]
    async fn unwired_and_backend_errors_are_exact_bytes() {
        struct Bare;
        impl PushSessionHttpBackend for Bare {}
        let bare: Arc<dyn PushSessionHttpBackend> = Arc::new(Bare);
        let bare_state = Arc::new(PushSessionHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".into(), "acme".into()),
                PushSessionHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: bare,
                },
            )]),
        });
        let (status, text, headers) = raw(register(
            State(bare_state),
            Path("acme".into()),
            request(
                "POST",
                r#"{"action":"subscribe","subscription":{}}"#,
                Some("https://acme.example.test"),
            ),
        )
        .await)
        .await;
        assert_error(
            &headers,
            &text,
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            UNAVAILABLE,
        );

        let failing = Arc::new(FakeBackend {
            failure: Some(push_disabled()),
            ..Default::default()
        });
        let (status, text, headers) = raw(remove_device(
            State(state(failing)),
            Path("acme".into()),
            request("DELETE", "{}", Some("https://acme.example.test")),
        )
        .await)
        .await;
        assert_error(
            &headers,
            &text,
            status,
            StatusCode::SERVICE_UNAVAILABLE,
            (
                "PUSH_DISABLED",
                "Push is not configured. Inbox remains available.",
            ),
        );
    }
}
