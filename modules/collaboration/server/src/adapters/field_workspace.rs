//! Field workspace source for the mounted collaboration work ingress.
//!
//! The retained TS route obtained this partition over loopback HTTP:
//! `nativeFieldCollaboration(headers, slug, actor, 'GET')` selected the
//! configured private base URL, forwarded cookie + `x-erpx-context-*`
//! actor headers to `GET /field-service/collaboration`, unwrapped
//! `{data, context}` after context validation, and validated `data`
//! with `validFieldCollaborationReadModel` before merging. In the Rust
//! PDA the same read is in-process (`read_selected_field_collaboration`
//! behind `FieldServiceReservationReadService::collaboration_read`), so
//! the owner-side source is a port, never internal HTTP.
//!
//! [`FieldWorkspaceBackend`] wraps an inner backend (composition owns
//! read/command/export and the `field_service` presence fact) and
//! answers `field_workspace` from a [`FieldWorkspacePort`], validating
//! the model with [`valid_field_collaboration_model`] exactly as the
//! ingress does: presence true + valid merges, presence true + missing
//! or invalid fails closed `NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID`,
//! presence false never reaches the port.
use crate::adapters::collaboration_work_http::{
    CollaborationWorkHttpBackend, CollaborationWorkHttpCommandRequest,
    CollaborationWorkHttpExportRequest, CollaborationWorkHttpFieldCommandRequest,
    CollaborationWorkHttpFieldReadRequest, CollaborationWorkHttpFuture,
    CollaborationWorkHttpReadReply, CollaborationWorkHttpReadRequest, field_response_invalid,
    valid_field_collaboration_model,
};
use crate::adapters::native_r3_collaboration::{
    FieldCollaborationPort, NativeCollaborationRequest, native_collaboration_actor,
};
use crate::domain::collaboration_work::{CollaborationExportData, Receipt};
use serde_json::Value;
use std::sync::Arc;

/// Field read-model source for `GET /collaboration`. Returns the
/// unvalidated Field model (the `data` object, no envelope) or `None`
/// when the actor has no Field partition. Composition implements this
/// over the in-process Field collaboration read; the actor-header
/// deployments use [`FieldPortWorkspace`].
pub trait FieldWorkspacePort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Value>>;
}

/// [`FieldCollaborationPort`] (the native_r3 owner port) behind
/// [`FieldWorkspacePort`]: the gateway-injected actor facts are
/// derived from the headers, as in `native_r3_collaboration`.
pub struct FieldPortWorkspace {
    field: Arc<dyn FieldCollaborationPort>,
}

impl FieldPortWorkspace {
    pub fn new(field: Arc<dyn FieldCollaborationPort>) -> Self {
        Self { field }
    }
}

impl FieldWorkspacePort for FieldPortWorkspace {
    fn workspace<'a>(
        &'a self,
        request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Value>> {
        Box::pin(async move {
            let actor = native_collaboration_actor(request.headers)?;
            self.field
                .workspace(NativeCollaborationRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    actor: &actor,
                })
                .await
        })
    }
}

/// Inner backend with a bound Field workspace source. Every port
/// delegates to the inner backend except `field_workspace`, which
/// calls the source and validates its model before the ingress
/// validates and merges it.
pub struct FieldWorkspaceBackend<B> {
    inner: Arc<B>,
    field: Arc<dyn FieldWorkspacePort>,
}

impl<B> FieldWorkspaceBackend<B> {
    pub fn new(inner: Arc<B>, field: Arc<dyn FieldWorkspacePort>) -> Self {
        Self { inner, field }
    }
}

impl<B: CollaborationWorkHttpBackend> CollaborationWorkHttpBackend for FieldWorkspaceBackend<B> {
    fn read<'a>(
        &'a self,
        request: CollaborationWorkHttpReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, CollaborationWorkHttpReadReply> {
        self.inner.read(request)
    }

    fn command<'a>(
        &'a self,
        request: CollaborationWorkHttpCommandRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Receipt> {
        self.inner.command(request)
    }

    fn export<'a>(
        &'a self,
        request: CollaborationWorkHttpExportRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, CollaborationExportData> {
        self.inner.export(request)
    }

    fn field_presence<'a>(
        &'a self,
        request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, bool> {
        self.inner.field_presence(request)
    }

    fn field_workspace<'a>(
        &'a self,
        request: CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Value>> {
        Box::pin(async move {
            let Some(model) = self.field.workspace(request).await? else {
                return Ok(None);
            };
            if !valid_field_collaboration_model(&model) {
                return Err(field_response_invalid());
            }
            Ok(Some(model))
        })
    }

    fn field_command<'a>(
        &'a self,
        request: CollaborationWorkHttpFieldCommandRequest<'a>,
    ) -> CollaborationWorkHttpFuture<'a, Option<Receipt>> {
        self.inner.field_command(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::collaboration_work_http::{
        CollaborationWorkHttpState, CollaborationWorkHttpTarget, CollaborationWorkspaceData,
        ReadQuery, read_workspace,
    };
    use crate::adapters::native_r3_collaboration::NativeCollaborationFuture;
    use erpx_platform_runtime_server::public::http_support::{
        Path, Query, Request, State, StatusCode, body::to_bytes,
    };
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};
    use serde_json::json;
    use std::sync::Mutex;

    struct Inner {
        presence: bool,
    }

    impl CollaborationWorkHttpBackend for Inner {
        fn read<'a>(
            &'a self,
            _request: CollaborationWorkHttpReadRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, CollaborationWorkHttpReadReply> {
            Box::pin(async {
                Ok(CollaborationWorkHttpReadReply::Workspace(Box::new(
                    CollaborationWorkspaceData {
                        access: json!({"canWrite": true}),
                        relations: vec![json!({
                            "id": "rel-legacy-1",
                            "source_type": "support_ticket",
                            "source_id": "ticket-1",
                            "target_type": "commerce_order",
                            "target_id": "order-9",
                            "version": 1
                        })],
                        cards: vec![json!({
                            "id": "card-legacy-1",
                            "source_type": "support_ticket",
                            "source_id": "ticket-1",
                            "version": 1
                        })],
                        people: vec![json!({"id": "person-1", "name": "Legacy Name"})],
                        source_types: vec!["support_ticket".into()],
                    },
                )))
            })
        }

        fn command<'a>(
            &'a self,
            _request: CollaborationWorkHttpCommandRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, Receipt> {
            Box::pin(async { Err(BusinessError::invalid("NO", "no")) })
        }

        fn field_presence<'a>(
            &'a self,
            _request: CollaborationWorkHttpFieldReadRequest<'a>,
        ) -> CollaborationWorkHttpFuture<'a, bool> {
            Box::pin(async move { Ok(self.presence) })
        }
    }

    #[derive(Default)]
    struct FieldPort {
        calls: Mutex<usize>,
        model: Option<Value>,
        fails: bool,
    }

    impl FieldCollaborationPort for FieldPort {
        fn presence<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, bool> {
            Box::pin(async { Ok(false) })
        }

        fn workspace<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, Option<Value>> {
            *self.calls.lock().unwrap() += 1;
            if self.fails {
                return Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "TEST_FIELD_READ_FAILED",
                        "Field read failed.",
                    ))
                });
            }
            let model = self.model.clone();
            Box::pin(async move { Ok(model) })
        }

        fn command<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
            _raw_body: &str,
            _key: &str,
        ) -> NativeCollaborationFuture<'a, Value> {
            Box::pin(async { Err(BusinessError::invalid("NO", "no")) })
        }
    }

    fn valid_model() -> Value {
        json!({
            "relations": [{
                "id": "rel-field-1",
                "source_type": "field_service_order",
                "source_id": "order-1",
                "target_type": "support_ticket",
                "target_id": "ticket-9",
                "version": 1
            }],
            "cards": [{
                "id": "card-field-1",
                "source_type": "field_service_order",
                "source_id": "order-1",
                "source_title": "Fix pump",
                "source_href": "/field-service/order-1",
                "owner_id": "person-2",
                "title": "Visit site",
                "status": "open",
                "version": 2,
                "due_at": 123,
                "owner_eligible": 1
            }],
            "people": [
                {"id": "person-1", "name": "Native Name"},
                {"id": "person-2", "name": "Tech"}
            ],
            "sourceTypes": ["field_service_order", "support_ticket"],
            "cardSourceTypes": ["field_service_order"],
            "fieldOnlyRelations": true,
            "canWrite": true,
            "canReview": true
        })
    }

    fn target(presence: bool, field: Arc<FieldPort>) -> CollaborationWorkHttpTarget {
        let backend: Arc<dyn CollaborationWorkHttpBackend> = Arc::new(FieldWorkspaceBackend::new(
            Arc::new(Inner { presence }),
            Arc::new(FieldPortWorkspace::new(field)),
        ));
        CollaborationWorkHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(target: CollaborationWorkHttpTarget) -> Arc<CollaborationWorkHttpState> {
        Arc::new(CollaborationWorkHttpState::new(vec![target]).unwrap())
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .header("x-erpx-context-company", "co-1")
            .body(erpx_platform_runtime_server::public::http_support::body::Body::empty())
            .unwrap()
    }

    async fn get(target: CollaborationWorkHttpTarget) -> (StatusCode, Value) {
        let response = read_workspace(
            State(state(target)),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn presence_true_and_valid_model_merges() {
        let field = Arc::new(FieldPort {
            model: Some(valid_model()),
            ..FieldPort::default()
        });
        let loaded = field.clone();
        let (status, value) = get(target(true, field)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["cards"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["people"][0]["name"], "Native Name");
        assert_eq!(*loaded.calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn presence_true_and_invalid_model_fails_closed() {
        let mut invalid = valid_model();
        invalid["cards"][0]["source_href"] = json!("/field-service/other-1");
        let field = Arc::new(FieldPort {
            model: Some(invalid),
            ..FieldPort::default()
        });
        let (status, value) = get(target(true, field)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );
    }

    #[tokio::test]
    async fn presence_true_and_missing_model_fails_closed() {
        let field = Arc::new(FieldPort::default());
        let (status, value) = get(target(true, field)).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );
    }

    #[tokio::test]
    async fn presence_false_skips_the_field_port() {
        let field = Arc::new(FieldPort {
            fails: true,
            ..FieldPort::default()
        });
        let loaded = field.clone();
        let (status, value) = get(target(false, field)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 1);
        assert_eq!(*loaded.calls.lock().unwrap(), 0);
    }
}
