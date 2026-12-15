//! Native backend for `GET|POST /api/v1/front-access/quick-access` (R3).
//!
//! The HTTP ingress already exists as
//! `crate::adapters::account_entry_http::front_quick_access_router`
//! (registered Host targets carrying the Front app, the exact-origin and
//! idempotency-key guards, the 256 KB body bound, the strict preference
//! schema with duplicate pins allowed, the `{data}` envelope and
//! `Cache-Control: private, no-store`); this module supplies the missing
//! composition backend behind its `FrontQuickAccessBackend` trait,
//! executing the retired `front-quick-access-request.ts` order exactly:
//!
//! 1. session resolution (`currentSession`),
//! 2. save only: the Front company catalogue ids, consulted only for a
//!    non-empty pin list (`frontCompanyChoices` + `frontCompanyItems`),
//! 3. preference read/save through the composition ports, reply pinned by
//!    the exact `preference(data, false)` rule (`domain` module).
//!
//! No SQL, session minting or catalogue inference lives here: the ports are
//! composition-bound (verified Account session, the work-projection Front
//! company catalogue, and the native session-preference transaction that
//! owns the `quick_access_preferences` rows). This is the GET|POST twin of
//! the work-projection GET-only ingress; composition mounts exactly one.
use crate::adapters::account_entry_http::{
    front_quick_access_router, AccountEntryFuture, FrontQuickAccessApp, FrontQuickAccessBackend,
    FrontQuickAccessCommand, FrontQuickAccessRequest, FrontQuickAccessTarget,
};
use crate::domain::native_r3_front_quick_access::{
    available_ids_for_change, derive_front_scope, pin_front_preference, FrontPreferenceScope,
    FrontQuickAccessChange,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

/// Composition-bound authority and preference ports. Error codes/messages
/// from the underlying owners surface verbatim, exactly as the retired
/// TypeScript request relayed them.
pub trait FrontQuickAccessPorts: Send + Sync {
    /// Verified Account session user id for the presented headers
    /// (`currentSession`); the ingress has already fixed the Front app
    /// from the registered Host target.
    fn session_user_id<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> AccountEntryFuture<'a, String>;
    /// Front company catalogue ids for the app (`frontCompanyItems(
    /// frontCompanyChoices(app))` id projection). Consulted only when the
    /// save carries a non-empty pin list.
    fn company_choice_ids<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        app: FrontQuickAccessApp,
    ) -> AccountEntryFuture<'a, Vec<String>>;
    fn read_preference<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a FrontPreferenceScope,
    ) -> AccountEntryFuture<'a, Value>;
    fn save_preference<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a FrontPreferenceScope,
        change: &'a FrontQuickAccessChange,
    ) -> AccountEntryFuture<'a, Value>;
}

/// `FrontQuickAccessBackend` over the composition ports, in retired
/// request order (session first, catalogue only for non-empty pins).
pub struct NativeR3FrontQuickAccessBackend {
    ports: Arc<dyn FrontQuickAccessPorts>,
}

impl NativeR3FrontQuickAccessBackend {
    pub fn new(ports: Arc<dyn FrontQuickAccessPorts>) -> Self {
        Self { ports }
    }
}

impl FrontQuickAccessBackend for NativeR3FrontQuickAccessBackend {
    fn execute<'a>(
        &'a self,
        request: FrontQuickAccessRequest<'a>,
    ) -> AccountEntryFuture<'a, Value> {
        Box::pin(async move {
            let user_id = self
                .ports
                .session_user_id(request.host, request.headers)
                .await?;
            let reply = match &request.command {
                FrontQuickAccessCommand::Read { app } => {
                    let scope = derive_front_scope(*app, Vec::new());
                    self.ports
                        .read_preference(request.host, request.headers, &user_id, &scope)
                        .await?
                }
                FrontQuickAccessCommand::Save {
                    app,
                    pinned_ids,
                    expected_version,
                    idempotency_key,
                } => {
                    // The retired request consulted the catalogue exactly
                    // when the pin list was present and non-empty.
                    let catalogue_ids = match pinned_ids {
                        Some(ids) if !ids.is_empty() => {
                            self.ports
                                .company_choice_ids(request.host, request.headers, *app)
                                .await?
                        }
                        _ => Vec::new(),
                    };
                    let available_ids = available_ids_for_change(pinned_ids, catalogue_ids);
                    let scope = derive_front_scope(*app, available_ids);
                    let change = FrontQuickAccessChange {
                        pinned_ids: pinned_ids.clone(),
                        expected_version: *expected_version,
                        request_key: idempotency_key.clone(),
                    };
                    self.ports
                        .save_preference(request.host, request.headers, &user_id, &scope, &change)
                        .await?
                }
            };
            Ok(pin_front_preference(&reply)?.into_value())
        })
    }
}

/// Build the Front quick-access router over exact distinct registered
/// targets sharing one composition backend. Façade over the existing
/// entry ingress (`account_entry_http::front_quick_access_router`);
/// composition mounts exactly one Front ingress, never both this and the
/// work-projection GET-only router.
pub fn native_r3_front_quick_access_router(
    targets: Vec<(String, String, FrontQuickAccessApp)>,
    ports: Arc<dyn FrontQuickAccessPorts>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn FrontQuickAccessBackend> =
        Arc::new(NativeR3FrontQuickAccessBackend::new(ports));
    front_quick_access_router(
        targets
            .into_iter()
            .map(|(host, origin, app)| FrontQuickAccessTarget {
                host,
                origin,
                app,
                backend: Arc::clone(&backend),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{header, Request, StatusCode};
    use serde_json::json;
    use std::sync::Mutex;
    use tower::ServiceExt;

    type Seen = Arc<Mutex<Vec<String>>>;

    struct Ports {
        seen: Seen,
        reply: Value,
    }

    impl Ports {
        fn new(reply: Value) -> Self {
            Self {
                seen: Arc::new(Mutex::new(Vec::new())),
                reply,
            }
        }

        fn record(&self, entry: String) {
            self.seen.lock().unwrap().push(entry);
        }
    }

    impl FrontQuickAccessPorts for Ports {
        fn session_user_id<'a>(
            &'a self,
            host: &'a str,
            _headers: &'a HeaderMap,
        ) -> AccountEntryFuture<'a, String> {
            self.record(format!("session:{host}"));
            Box::pin(async move { Ok("user-1".to_owned()) })
        }

        fn company_choice_ids<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            app: FrontQuickAccessApp,
        ) -> AccountEntryFuture<'a, Vec<String>> {
            self.record(format!("catalogue:{}", app.as_str()));
            Box::pin(async move { Ok(vec!["co-1".to_owned(), "co-2".to_owned()]) })
        }

        fn read_preference<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            user_id: &'a str,
            scope: &'a FrontPreferenceScope,
        ) -> AccountEntryFuture<'a, Value> {
            self.record(format!(
                "read:{}:{}:{}:{}",
                user_id,
                scope.surface,
                scope.context_key,
                scope.available_ids.len()
            ));
            let reply = self.reply.clone();
            Box::pin(async move { Ok(reply) })
        }

        fn save_preference<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            user_id: &'a str,
            scope: &'a FrontPreferenceScope,
            change: &'a FrontQuickAccessChange,
        ) -> AccountEntryFuture<'a, Value> {
            self.record(format!(
                "save:{}:{}:{}:available={:?}:key={}",
                user_id, scope.surface, scope.context_key, scope.available_ids, change.request_key
            ));
            let reply = self.reply.clone();
            Box::pin(async move { Ok(reply) })
        }
    }

    fn router(ports: Arc<Ports>) -> Router {
        native_r3_front_quick_access_router(
            vec![(
                "pos.example.test".into(),
                "https://pos.example.test".into(),
                FrontQuickAccessApp::Pos,
            )],
            ports,
        )
        .unwrap()
    }

    fn request(method: &str, path: &str, body: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .uri(format!("https://pos.example.test{path}"))
            .header(header::HOST, "pos.example.test")
            .header(header::ORIGIN, "https://pos.example.test");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        if !body.is_empty() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        builder.body(body.to_owned().into()).unwrap()
    }

    #[tokio::test]
    async fn get_reads_the_front_picker_preference() {
        let ports = Arc::new(Ports::new(
            json!({"pinnedIds": ["co-1", "co-1"], "version": 2}),
        ));
        let seen = ports.seen.clone();
        let response = router(ports)
            .oneshot(request(
                "GET",
                "/api/v1/front-access/quick-access",
                "",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        // Duplicate pins pass the Front reply pin (unique = false).
        assert_eq!(
            value,
            json!({"data": {"pinnedIds": ["co-1", "co-1"], "version": 2}})
        );
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            ["session:pos.example.test", "read:user-1:front-picker:pos:0"]
        );
    }

    #[tokio::test]
    async fn post_save_consults_catalogue_only_for_non_empty_pins() {
        let ports = Arc::new(Ports::new(json!({"pinnedIds": ["co-2"], "version": 3})));
        let seen = ports.seen.clone();
        let response = router(ports)
            .oneshot(request(
                "POST",
                "/api/v1/front-access/quick-access",
                r#"{"pinnedIds":["co-2"],"expectedVersion":2}"#,
                Some("save-key-0001"),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            seen.lock().unwrap().clone(),
            [
                "session:pos.example.test",
                "catalogue:pos",
                "save:user-1:front-picker:pos:available=[\"co-1\", \"co-2\"]:key=save-key-0001",
            ]
        );
    }

    #[tokio::test]
    async fn post_null_pins_skips_catalogue_and_drifted_reply_fails_closed() {
        let ports = Arc::new(Ports::new(json!({"pinnedIds": null, "version": 1})));
        let seen = ports.seen.clone();
        let response = router(ports)
            .oneshot(request(
                "POST",
                "/api/v1/front-access/quick-access",
                r#"{"pinnedIds":null,"expectedVersion":0}"#,
                Some("save-key-0002"),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let seen = seen.lock().unwrap().clone();
        assert!(
            seen.iter().all(|entry| !entry.starts_with("catalogue:")),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|entry| entry.contains("available=[]")),
            "{seen:?}"
        );

        let ports = Arc::new(Ports::new(json!({"pinnedIds": ["co-1"], "version": -1})));
        let response = router(ports)
            .oneshot(request(
                "GET",
                "/api/v1/front-access/quick-access",
                "",
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            value["error"]["code"],
            "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID"
        );
        assert_eq!(
            value["error"]["message"],
            "The native Account entry reply was invalid."
        );
    }

    #[tokio::test]
    async fn unknown_host_keeps_picker_unavailable_404() {
        let ports = Arc::new(Ports::new(json!({"pinnedIds": null, "version": 0})));
        let mut builder = Request::builder()
            .method("GET")
            .uri("https://other.example.test/api/v1/front-access/quick-access")
            .header(header::HOST, "other.example.test");
        let request = builder.body(String::new()).unwrap();
        let response = router(ports).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "NOT_FOUND");
        assert_eq!(
            value["error"]["message"],
            "This Front picker is unavailable."
        );
    }
}
