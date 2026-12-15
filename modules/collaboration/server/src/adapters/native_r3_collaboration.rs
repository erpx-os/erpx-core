//! Native HTTP ingress for
//! `GET|POST /api/v1/holdings/{holdingSlug}/collaboration`.
//!
//! Deletion-bound port of the retained TS handler
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/
//! collaboration/route.ts`). Transport mirrors the TS route exactly:
//!
//! * GET: `?format=csv` (exact value only; any other format reads the
//!   workspace) with a `field_service` actor fails
//!   `503 NATIVE_FIELD_EXPORT_UNAVAILABLE` before any export read;
//!   otherwise the committed CSV bytes are served with the TS edge
//!   presentation (content type, `erpx-collaboration.csv` disposition,
//!   unquoted SHA-256 ETag). The JSON branch flattens workspace access
//!   facts, validates + merges the Field partition when the actor
//!   carries the module, and answers through
//!   `canonicalDestinationLinks` with `private, no-store`.
//! * POST: origin-if-present (`403 ORIGIN_FORBIDDEN`), Idempotency-Key
//!   presence (`422 COMMAND_KEY_REQUIRED`), actor facts, the
//!   65536-byte TS bound (`422 VALIDATION_FAILED`), JSON parse, then
//!   the lane-15 field-owned decision. A field-owned command re-runs
//!   the strict origin check (absent also fails), executes behind the
//!   composition-bound Field port and must return the receipt the
//!   body + key imply. Legacy commands decode through the retained
//!   wire decoder and execute on the collaboration owner.
//!
//! Owner SQL stays in `collaboration_work_pg` (workspace, command,
//! export receipt) behind [`CollaborationWorkPort`]; session/proof
//! resolution is composition-side as in `collaboration_work_http`.
//! The field-owned decision executes the lane-15 owner SQL in-crate
//! (`PgFieldCommandQuery`); Field read/command execution is the
//! field-service owner's, bound at composition through
//! [`FieldCollaborationPort`], failing closed while unbound.
use crate::adapters::collaboration_work_http::{
    CollaborationWorkspaceData, ReadQuery, canonical_destination_links, merge_collaboration_models,
    valid_field_collaboration_model, workspace_read_model,
};
use crate::adapters::collaboration_work_wire::decode_work_command;
use crate::adapters::http_ingress::{
    bounded, error_response, request_invalid, unique_header, valid_origin,
};
use crate::domain::collaboration_work::{Change, CollaborationExportData, Receipt};
use crate::domain::native_r3_collaboration::{
    COMMAND_BODY_LIMIT, FieldCommandProjection, command_key_value, command_operation,
    command_too_large, export_download, field_command_projection, field_export_unavailable,
    field_response_invalid, lane15_unavailable, matches_collaboration_receipt, origin_forbidden,
    strict_origin_forbidden, workspace_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Path, Query, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

pub type NativeCollaborationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Gateway-injected actor facts (the header set the retained native
/// transports forward). Session proof and module resolution stay
/// behind the backend ports; only the Company fence the lane-15
/// projection needs is read here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeCollaborationActor {
    pub company_id: String,
    pub assignment_id: Option<String>,
    pub revision: Option<String>,
    pub assignment_version: Option<String>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

pub fn native_collaboration_actor(
    headers: &HeaderMap,
) -> Result<NativeCollaborationActor, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    Ok(NativeCollaborationActor {
        company_id,
        assignment_id: unique_header(headers, CONTEXT_ASSIGNMENT)?.map(str::to_owned),
        revision: unique_header(headers, CONTEXT_REVISION)?.map(str::to_owned),
        assignment_version: unique_header(headers, CONTEXT_ASSIGNMENT_VERSION)?.map(str::to_owned),
        branch_slug: unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department_slug: unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

#[derive(Clone, Copy)]
pub struct NativeCollaborationRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub actor: &'a NativeCollaborationActor,
}

/// Collaboration-owner execution (workspace read, CSV export receipt,
/// command). Composition binds this to the retained owner service;
/// the SQL itself lives in `collaboration_work_pg`.
pub trait CollaborationWorkPort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>>;
    fn export<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData>;
    fn command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        change: Change,
        input: Value,
        key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt>;
}

/// Field-service owner execution for the merged partition. Presence
/// answers the TS `modules.includes('field_service')` fact from the
/// resolved actor (no owner IO); the ingress reads the workspace
/// only when presence is true and fails closed on `None` there.
/// Workspace returns the unvalidated Field read model (this ingress
/// validates it); command executes the field-owned POST and returns
/// its data.
pub trait FieldCollaborationPort: Send + Sync {
    fn presence<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, bool>;
    fn workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<Value>>;
    fn command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        raw_body: &str,
        key: &str,
    ) -> NativeCollaborationFuture<'a, Value>;
}

pub trait NativeCollaborationBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>>;
    fn export<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData>;
    fn command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        change: Change,
        input: Value,
        key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt>;
    /// The TS `field_service` module fact. The default derives it
    /// from the Field workspace read, exactly as the retained
    /// `collaboration_work_http` export branch did.
    fn field_presence<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, bool> {
        Box::pin(async move { Ok(self.field_workspace(request).await?.is_some()) })
    }
    fn field_workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<Value>>;
    /// Lane-15 routing decision for one projected command. The
    /// default fails closed like the client without configuration.
    fn field_decision<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _projection: &FieldCommandProjection,
    ) -> NativeCollaborationFuture<'a, bool> {
        Box::pin(async { Err(lane15_unavailable()) })
    }
    fn field_command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        raw_body: &str,
        key: &str,
    ) -> NativeCollaborationFuture<'a, Value>;
}

fn field_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_COLLABORATION_UNAVAILABLE",
        "Field collaboration is unavailable.",
    )
}

/// Fail-closed Field port used until composition binds the Field
/// owner's read/command execution (§g1). Unlike the operations
/// unbound port it never errors on presence/workspace: the TS route
/// serves the legacy-only partition to actors without the
/// `field_service` module (the current PDA posture), so presence is
/// `false` and workspace `None`. A command the lane-15 decision
/// routed as field-owned must never fall through to the legacy
/// owner, so execution fails closed `503`.
pub struct UnboundFieldCollaborationPort;

impl FieldCollaborationPort for UnboundFieldCollaborationPort {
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
        Box::pin(async { Ok(None) })
    }

    fn command<'a>(
        &'a self,
        _request: NativeCollaborationRequest<'a>,
        _raw_body: &str,
        _key: &str,
    ) -> NativeCollaborationFuture<'a, Value> {
        Box::pin(async { Err(field_unavailable()) })
    }
}

/// Backend whose collaboration execution is composition-bound and
/// whose field-owned decision runs the in-crate lane-15 owner SQL
/// when a pool is supplied. [`Self::new`] binds the fail-closed
/// [`UnboundFieldCollaborationPort`]: presence stays false and the
/// workspace stays legacy-only (the current PDA posture), the
/// decision fails closed without a pool, and field execution never
/// falls through to the legacy owner.
pub struct PgNativeCollaborationBackend {
    work: Arc<dyn CollaborationWorkPort>,
    field: Arc<dyn FieldCollaborationPort>,
    decision_pool: Option<DatabasePool>,
}

impl PgNativeCollaborationBackend {
    pub fn new(work: Arc<dyn CollaborationWorkPort>) -> Self {
        Self {
            work,
            field: Arc::new(UnboundFieldCollaborationPort),
            decision_pool: None,
        }
    }

    pub fn with_field(
        work: Arc<dyn CollaborationWorkPort>,
        field: Arc<dyn FieldCollaborationPort>,
        decision_pool: DatabasePool,
    ) -> Self {
        Self {
            work,
            field,
            decision_pool: Some(decision_pool),
        }
    }
}

impl NativeCollaborationBackend for PgNativeCollaborationBackend {
    fn workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
        self.work.workspace(request)
    }

    fn export<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
        self.work.export(request)
    }

    fn command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        change: Change,
        input: Value,
        key: CommandKey,
    ) -> NativeCollaborationFuture<'a, Receipt> {
        self.work.command(request, change, input, key)
    }

    fn field_presence<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, bool> {
        self.field.presence(request)
    }

    fn field_workspace<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
    ) -> NativeCollaborationFuture<'a, Option<Value>> {
        self.field.workspace(request)
    }

    fn field_decision<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        projection: &FieldCommandProjection,
    ) -> NativeCollaborationFuture<'a, bool> {
        let Some(pool) = self.decision_pool.clone() else {
            return Box::pin(async { Err(lane15_unavailable()) });
        };
        let entity = projection.entity.clone();
        let id = projection.id.clone();
        let source_type = projection.source_type.clone();
        let target_type = projection.target_type.clone();
        let company_id = request.actor.company_id.clone();
        Box::pin(async move {
            let query =
                crate::adapters::native_lane_15::field_command::postgres::PgFieldCommandQuery::new(
                    pool,
                );
            let facts = crate::adapters::native_lane_15::field_command::application::load(
                &query,
                &crate::adapters::native_lane_15::field_command::domain::FieldCommandRequest {
                    entity: Some(entity),
                    id,
                    source_type,
                    target_type,
                    company_id: company_id.clone(),
                },
                Some(&company_id),
            )
            .await?;
            Ok(facts.field_owned)
        })
    }

    fn field_command<'a>(
        &'a self,
        request: NativeCollaborationRequest<'a>,
        raw_body: &str,
        key: &str,
    ) -> NativeCollaborationFuture<'a, Value> {
        self.field.command(request, raw_body, key)
    }
}

#[derive(Clone)]
pub struct NativeCollaborationTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn NativeCollaborationBackend>,
}

pub struct NativeCollaborationState {
    targets: BTreeMap<(String, String), NativeCollaborationTarget>,
}

impl NativeCollaborationState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<NativeCollaborationTarget>) -> Result<Self, BusinessError> {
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
                    "COLLABORATION_HTTP_CONFIGURATION_INVALID",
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

fn target<'a>(
    state: &'a NativeCollaborationState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCollaborationTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn origin_forbidden_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn native_r3_collaboration_router(
    targets: Vec<NativeCollaborationTarget>,
) -> Result<Router, BusinessError> {
    let state = NativeCollaborationState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration",
            get(read_workspace).post(command),
        )
        .with_state(Arc::new(state)))
}

pub async fn read_workspace(
    State(state): State<Arc<NativeCollaborationState>>,
    Path(slug): Path<String>,
    Query(query): Query<ReadQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    if query.format.as_deref() == Some("csv") {
        return read_export(&state, slug, &headers).await;
    }
    let result = async {
        let found = target(&state, &headers, &slug)?.clone();
        let actor = native_collaboration_actor(&headers)?;
        let ctx = NativeCollaborationRequest {
            host: &found.host,
            holding_slug: &found.holding_slug,
            headers: &headers,
            actor: &actor,
        };
        let data = found
            .backend
            .workspace(ctx)
            .await?
            .ok_or_else(workspace_invalid)?;
        let legacy = workspace_read_model(&data);
        // TS gates the Field fetch on the actor's `field_service`
        // module: without it the legacy model answers alone and the
        // Field owner is never read. With it, a missing or invalid
        // Field model fails closed — never a silent partial merge.
        if !found.backend.field_presence(ctx).await? {
            return Ok(legacy);
        }
        match found.backend.field_workspace(ctx).await? {
            None => Err(field_response_invalid()),
            Some(model) => {
                if !valid_field_collaboration_model(&model) {
                    return Err(field_response_invalid());
                }
                merge_collaboration_models(&legacy, &model)
            }
        }
    }
    .await;
    match result {
        Ok(model) => bounded(canonical_destination_links(&model)),
        Err(error) => error_response(error),
    }
}

async fn read_export(
    state: &NativeCollaborationState,
    slug: String,
    headers: &HeaderMap,
) -> Response {
    let result = async {
        let found = target(state, headers, &slug)?.clone();
        let actor = native_collaboration_actor(headers)?;
        let ctx = NativeCollaborationRequest {
            host: &found.host,
            holding_slug: &found.holding_slug,
            headers,
            actor: &actor,
        };
        if found.backend.field_presence(ctx).await? {
            return Err(field_export_unavailable());
        }
        let data = found.backend.export(ctx).await?;
        export_download(&data)
    }
    .await;
    let (content, etag) = match result {
        Ok(pair) => pair,
        Err(error) => return error_response(error),
    };
    let Ok(etag) = HeaderValue::from_str(&etag) else {
        return error_response(crate::domain::native_r3_collaboration::export_unavailable());
    };
    let mut response = (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"erpx-collaboration.csv\""),
            ),
            (HeaderName::from_static("etag"), etag),
        ],
        content,
    )
        .into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

pub async fn command(
    State(state): State<Arc<NativeCollaborationState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        let found = target(&state, &headers, &slug)?.clone();
        if origin_forbidden(unique_header(&headers, header::ORIGIN)?, &found.origin) {
            return Err(origin_forbidden_error());
        }
        let key = command_key_value(unique_header(&headers, KEY_HEADER)?)?;
        let actor = native_collaboration_actor(&headers)?;
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
            .await
            .map_err(|_| command_too_large())?;
        let input: Value = serde_json::from_slice(&bytes).map_err(|_| {
            BusinessError::invalid("INVALID_JSON", "Provide a valid collaboration command.")
        })?;
        let raw_body = String::from_utf8_lossy(&bytes).into_owned();
        Ok((found, actor, key, input, raw_body))
    }
    .await;
    let (found, actor, key, input, raw_body) = match prepared {
        Ok(parts) => parts,
        Err(error) => return error_response(error),
    };
    let ctx = NativeCollaborationRequest {
        host: &found.host,
        holding_slug: &found.holding_slug,
        headers: &headers,
        actor: &actor,
    };
    let projection = match field_command_projection(&input, &actor.company_id) {
        Ok(projection) => projection,
        Err(error) => return error_response(error),
    };
    let field_owned = match &projection {
        Some(projection) => match found.backend.field_decision(ctx, projection).await {
            Ok(owned) => owned,
            Err(error) => return error_response(error),
        },
        None => false,
    };
    if field_owned {
        // TS field branch: strict origin re-check, then the Field
        // owner executes; its receipt must bind body + key.
        let origin_ok = !strict_origin_forbidden(
            match unique_header(&headers, header::ORIGIN) {
                Ok(value) => value,
                Err(error) => return error_response(error),
            },
            &found.origin,
        );
        if !origin_ok {
            return error_response(origin_forbidden_error());
        }
        return match found.backend.field_command(ctx, &raw_body, &key).await {
            Ok(value) if matches_collaboration_receipt(&raw_body, &key, &value) => {
                bounded(canonical_destination_links(&value))
            }
            Ok(_) => error_response(field_response_invalid()),
            Err(error) => error_response(error),
        };
    }
    let legacy = async {
        let (operation, id) = command_operation(&input)?;
        let decoded = decode_work_command(&operation, id.as_deref(), &input)?;
        let key = CommandKey::new(key)?;
        let receipt = found
            .backend
            .command(ctx, decoded.change, decoded.input, key)
            .await?;
        let value = serde_json::to_value(&receipt).unwrap_or_else(|_| json!(receipt));
        Ok::<Value, BusinessError>(value)
    }
    .await;
    match legacy {
        Ok(value) => bounded(canonical_destination_links(&value)),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collaboration_work::sha256_hex;
    use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        exports: Mutex<usize>,
        commands: Mutex<Vec<Change>>,
        field_commands: Mutex<usize>,
        field_model: Option<Value>,
        field_owned: bool,
        tamper_receipt: bool,
        field_presence: Option<bool>,
        field_workspace_fails: bool,
    }

    fn valid_field_model() -> Value {
        json!({
            "relations": [{
                "id": "rel-field-1", "source_type": "field_service_order",
                "source_id": "order-1", "target_type": "support_ticket",
                "target_id": "ticket-9", "version": 1
            }],
            "cards": [{
                "id": "card-field-1", "source_type": "field_service_order",
                "source_id": "order-1", "source_title": "Fix pump",
                "source_href": "/field-service/order-1", "owner_id": "user-2",
                "title": "Visit site", "status": "open", "version": 1,
                "due_at": 0, "owner_eligible": 1
            }],
            "people": [{"id": "user-2", "name": "Bo"}],
            "sourceTypes": ["field_service_order", "support_ticket"],
            "cardSourceTypes": ["field_service_order"],
            "fieldOnlyRelations": true, "canWrite": true, "canReview": true
        })
    }

    impl NativeCollaborationBackend for FakeBackend {
        fn workspace<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
            Box::pin(async {
                Ok(Some(CollaborationWorkspaceData {
                    access: json!({"canWrite": true, "canReview": false}),
                    relations: vec![json!({
                        "id": "rel-legacy-1", "source_type": "support_ticket",
                        "target_type": "commerce_order"
                    })],
                    cards: Vec::new(),
                    people: vec![json!({"id": "user-1", "name": "Ann"})],
                    source_types: vec!["support_ticket".into(), "commerce_order".into()],
                }))
            })
        }

        fn export<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
            *self.exports.lock().unwrap() += 1;
            Box::pin(async {
                Ok(CollaborationExportData::new(
                    "collaboration-export-test-1",
                    &[],
                    &[],
                ))
            })
        }

        fn command<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
            change: Change,
            _input: Value,
            _key: CommandKey,
        ) -> NativeCollaborationFuture<'a, Receipt> {
            self.commands.lock().unwrap().push(change);
            Box::pin(async {
                Ok(Receipt {
                    id: "record-relation-test".into(),
                    version: 1,
                    status: "active",
                })
            })
        }

        fn field_presence<'a>(
            &'a self,
            request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, bool> {
            match self.field_presence {
                Some(presence) => Box::pin(async move { Ok(presence) }),
                None => Box::pin(async move { Ok(self.field_workspace(request).await?.is_some()) }),
            }
        }

        fn field_workspace<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, Option<Value>> {
            if self.field_workspace_fails {
                return Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "TEST_FIELD_READ_FAILED",
                        "Field read failed.",
                    ))
                });
            }
            Box::pin(async move { Ok(self.field_model.clone()) })
        }

        fn field_decision<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
            _projection: &FieldCommandProjection,
        ) -> NativeCollaborationFuture<'a, bool> {
            Box::pin(async move { Ok(self.field_owned) })
        }

        fn field_command<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
            _raw_body: &str,
            key: &str,
        ) -> NativeCollaborationFuture<'a, Value> {
            *self.field_commands.lock().unwrap() += 1;
            let tamper = self.tamper_receipt;
            let key = key.to_owned();
            Box::pin(async move {
                Ok(if tamper {
                    json!({"id": "action-card-wrong", "version": 1, "status": "open"})
                } else {
                    json!({"id": format!("action-card-{key}"), "version": 1, "status": "open"})
                })
            })
        }
    }

    fn state(backend: Arc<dyn NativeCollaborationBackend>) -> Arc<NativeCollaborationState> {
        Arc::new(
            NativeCollaborationState::new(vec![NativeCollaborationTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            }])
            .unwrap(),
        )
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/collaboration")
            .header("host", "acme.example.test")
            .header("x-erpx-context-company", "co-1")
            .body(Body::empty())
            .unwrap()
    }

    fn post_request(body: &str, origin: Option<&str>, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/collaboration")
            .header("host", "acme.example.test")
            .header("x-erpx-context-company", "co-1")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn csv_with_a_field_actor_fails_before_export() {
        let backend = Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            ..FakeBackend::default()
        });
        let response = read_workspace(
            State(state(backend.clone())),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("csv".into()),
            }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "NATIVE_FIELD_EXPORT_UNAVAILABLE");
        assert_eq!(*backend.exports.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn csv_download_carries_the_ts_edge_presentation() {
        let backend = Arc::new(FakeBackend::default());
        let response = read_workspace(
            State(state(backend.clone())),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("csv".into()),
            }),
            get_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers().clone();
        assert_eq!(headers["content-type"], "text/csv; charset=utf-8");
        assert_eq!(
            headers["content-disposition"],
            "attachment; filename=\"erpx-collaboration.csv\""
        );
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert_eq!(headers["etag"], sha256_hex(&text));
        assert!(text.starts_with("\"kind\",\"id\""));
        assert_eq!(*backend.exports.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn json_merges_field_partition_and_unknown_format_reads_workspace() {
        let backend = Arc::new(FakeBackend {
            field_model: Some(valid_field_model()),
            ..FakeBackend::default()
        });
        let response = read_workspace(
            State(state(backend)),
            Path("acme".into()),
            Query(ReadQuery {
                format: Some("pdf".into()),
            }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 2);
        assert_eq!(value["data"]["cards"].as_array().unwrap().len(), 1);
        assert_eq!(value["data"]["canWrite"], true);
        assert_eq!(value["data"]["canReview"], false);
    }

    #[tokio::test]
    async fn post_origin_and_key_rules_match_the_route() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(backend.clone());
        let payload = json!({
            "entity": "relation", "sourceType": "support_ticket",
            "sourceId": "ticket-1", "targetType": "field_service_order",
            "targetId": "order-1", "relation": "related",
            "reason": "Same customer issue"
        })
        .to_string();
        // No key: the TS presence rule with its exact message.
        let response = command(
            State(st.clone()),
            Path("acme".into()),
            post_request(&payload, None, None),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(value["error"]["message"], "Idempotency-Key is required.");
        // No origin: the legacy branch accepts (first TS check is
        // origin-if-present), unlike the strict PDA router.
        let response = command(
            State(st),
            Path("acme".into()),
            post_request(&payload, None, Some("collaboration-key-0001")),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["status"], "active");
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn field_branch_requires_strict_origin_and_bound_receipt() {
        let backend = Arc::new(FakeBackend {
            field_owned: true,
            ..FakeBackend::default()
        });
        let st = state(backend.clone());
        let payload = json!({"entity": "card", "sourceType": "field_service_order"}).to_string();
        let response = command(
            State(st.clone()),
            Path("acme".into()),
            post_request(&payload, None, Some("collaboration-key-0002")),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);
        assert_eq!(*backend.field_commands.lock().unwrap(), 0);
        let response = command(
            State(st.clone()),
            Path("acme".into()),
            post_request(
                &payload,
                Some("https://acme.example.test"),
                Some("collaboration-key-0002"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "action-card-collaboration-key-0002");
        assert_eq!(*backend.field_commands.lock().unwrap(), 1);

        let backend = Arc::new(FakeBackend {
            field_owned: true,
            tamper_receipt: true,
            ..FakeBackend::default()
        });
        let response = command(
            State(state(backend.clone())),
            Path("acme".into()),
            post_request(
                &payload,
                Some("https://acme.example.test"),
                Some("collaboration-key-0002"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );
    }

    #[tokio::test]
    async fn absent_field_actor_skips_the_field_read() {
        // TS: without the `field_service` module the Field transport
        // is never called; a failing Field read cannot break the
        // legacy workspace answer.
        let backend = Arc::new(FakeBackend {
            field_presence: Some(false),
            field_workspace_fails: true,
            ..FakeBackend::default()
        });
        let response = read_workspace(
            State(state(backend)),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["relations"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn field_actor_without_a_model_fails_closed() {
        // TS: a `field_service` actor whose Field reply carries no
        // valid model gets 503 RESPONSE_INVALID, never a silent
        // legacy-only merge.
        let backend = Arc::new(FakeBackend {
            field_presence: Some(true),
            ..FakeBackend::default()
        });
        let response = read_workspace(
            State(state(backend)),
            Path("acme".into()),
            Query(ReadQuery { format: None }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "NATIVE_FIELD_COLLABORATION_RESPONSE_INVALID"
        );
    }

    struct StubWorkPort;

    impl CollaborationWorkPort for StubWorkPort {
        fn workspace<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, Option<CollaborationWorkspaceData>> {
            Box::pin(async { Ok(None) })
        }

        fn export<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
        ) -> NativeCollaborationFuture<'a, CollaborationExportData> {
            Box::pin(async {
                Ok(CollaborationExportData::new(
                    "collaboration-export-test-1",
                    &[],
                    &[],
                ))
            })
        }

        fn command<'a>(
            &'a self,
            _request: NativeCollaborationRequest<'a>,
            _change: Change,
            _input: Value,
            _key: CommandKey,
        ) -> NativeCollaborationFuture<'a, Receipt> {
            Box::pin(async {
                Ok(Receipt {
                    id: "record-relation-test".into(),
                    version: 1,
                    status: "active",
                })
            })
        }
    }

    #[tokio::test]
    async fn unbound_pg_backend_fails_closed_owner_side() {
        // Owner-side fail-closed preparation (§g1): until composition
        // binds the Field port, the Pg backend serves the legacy-only
        // partition and refuses every field execution path.
        let headers = HeaderMap::new();
        let actor = NativeCollaborationActor {
            company_id: "co-1".into(),
            assignment_id: None,
            revision: None,
            assignment_version: None,
            branch_slug: None,
            department_slug: None,
        };
        let ctx = NativeCollaborationRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &headers,
            actor: &actor,
        };
        let backend = PgNativeCollaborationBackend::new(Arc::new(StubWorkPort));
        assert!(!backend.field_presence(ctx).await.unwrap());
        assert!(backend.field_workspace(ctx).await.unwrap().is_none());
        let projection = FieldCommandProjection {
            entity: "card".into(),
            id: Some("card-1".into()),
            source_type: None,
            target_type: None,
        };
        assert_eq!(
            backend
                .field_decision(ctx, &projection)
                .await
                .unwrap_err()
                .code,
            "NATIVE_COLLABORATION_LANE15_UNAVAILABLE"
        );
        assert_eq!(
            backend
                .field_command(ctx, "{}", "collaboration-key-0003")
                .await
                .unwrap_err()
                .code,
            "NATIVE_FIELD_COLLABORATION_UNAVAILABLE"
        );
        // The named unbound port carries the same posture directly.
        let unbound = UnboundFieldCollaborationPort;
        assert!(!unbound.presence(ctx).await.unwrap());
        assert!(unbound.workspace(ctx).await.unwrap().is_none());
        assert_eq!(
            unbound
                .command(ctx, "{}", "collaboration-key-0003")
                .await
                .unwrap_err()
                .code,
            "NATIVE_FIELD_COLLABORATION_UNAVAILABLE"
        );
    }
}
