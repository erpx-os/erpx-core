use crate::agent_supplementary_menu::MENU_PUBLISH_PERMISSION;
use crate::http_scope::{BusinessScopeSlugs, selected_company_target};
use crate::workspace_publication::{
    TrustedWorkspacePublisher, VerifiedWorkspacePublisher, WorkspacePublicationAuthorityPort,
    WorkspacePublicationCommand, WorkspacePublicationReceipt, WorkspacePublicationService,
};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

pub const PUBLICATION_PERMISSION: &str = MENU_PUBLISH_PERMISSION;
pub const PUBLICATION_DESTINATION: &str = "workspace/publication";

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_BODY: usize = 4096;
const MAX_ID_CHARS: usize = 180;

type Error = PgTransactionError<BusinessError>;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_PUBLICATION_HTTP_INVALID", message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_PUBLICATION_UNAVAILABLE",
        "The workspace publication service is unavailable.",
    )
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_PUBLICATION_SCOPE_REQUIRED",
        "Use the current Company.",
    )
}

fn actor_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN",
        "Use the authenticated user.",
    )
}

fn publisher_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn configuration() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_PUBLICATION_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn bounded_id(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicationInput {
    pub candidate_version: i64,
    pub expected_pointer_version: i64,
    pub rollback: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PublicationBody {
    candidate_version: Value,
    expected_pointer_version: Value,
}

fn integer(value: &Value) -> Result<i64, BusinessError> {
    value.as_i64().ok_or_else(|| {
        invalid("Provide integer workspace publication versions.")
    })
}

fn parse_body(body: &[u8], rollback: bool) -> Result<PublicationInput, BusinessError> {
    if body.len() > MAX_BODY {
        return Err(invalid("Provide a bounded workspace publication request."));
    }
    let parsed: PublicationBody =
        serde_json::from_slice(body).map_err(|_| invalid("Provide a valid workspace publication request."))?;
    let candidate_version = integer(&parsed.candidate_version)?;
    let expected_pointer_version = integer(&parsed.expected_pointer_version)?;
    if !(1..=MAX_SAFE).contains(&candidate_version)
        || !(0..=MAX_SAFE).contains(&expected_pointer_version)
    {
        return Err(invalid("Provide bounded workspace publication versions."));
    }
    Ok(PublicationInput {
        candidate_version,
        expected_pointer_version,
        rollback,
    })
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePublicationReceiptDto {
    pub company_id: String,
    pub workspace_id: String,
    pub menu_id: String,
    pub candidate_version: i64,
    pub candidate_hash: String,
    pub baseline_version: i64,
    pub baseline_hash: String,
    pub pointer_version: i64,
    pub actor_id: String,
}

fn receipt(
    value: &WorkspacePublicationReceipt,
    company: &CompanyId,
) -> Result<WorkspacePublicationReceiptDto, BusinessError> {
    if value.company_id != company.as_str() {
        return Err(scope_required());
    }
    if !bounded_id(&value.workspace_id)
        || !bounded_id(&value.menu_id)
        || !bounded_id(&value.actor_id)
        || value.candidate_hash.trim().is_empty()
        || value.baseline_hash.trim().is_empty()
        || !(1..=MAX_SAFE).contains(&value.candidate_version)
        || !(0..=MAX_SAFE).contains(&value.baseline_version)
        || !(1..=MAX_SAFE).contains(&value.pointer_version)
    {
        return Err(unavailable());
    }
    Ok(WorkspacePublicationReceiptDto {
        company_id: value.company_id.clone(),
        workspace_id: value.workspace_id.clone(),
        menu_id: value.menu_id.clone(),
        candidate_version: value.candidate_version,
        candidate_hash: value.candidate_hash.clone(),
        baseline_version: value.baseline_version,
        baseline_hash: value.baseline_hash.clone(),
        pointer_version: value.pointer_version,
        actor_id: value.actor_id.clone(),
    })
}

fn publication_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact(PUBLICATION_PERMISSION.into()),
        module: None,
        destination: PUBLICATION_DESTINATION.into(),
        api: true,
    }
}

fn validated_workspace(
    mut workspace: HoldingWorkspaceRequest,
    expected_company: &CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    workspace.mutation = true;
    if workspace.company_id != *expected_company {
        return Err(scope_required());
    }
    Ok(workspace)
}

fn supplied_context_user(headers: &HeaderMap) -> Result<Option<String>, BusinessError> {
    unique_request_header(headers, "x-erpx-context-user")
        .map(|value| value.map(str::to_owned))
        .map_err(|_| actor_forbidden())
}

fn verify_context_user(supplied: Option<&str>, authenticated: &str) -> Result<(), BusinessError> {
    match supplied {
        None => Ok(()),
        Some(value) if bounded_id(value) && value == authenticated => Ok(()),
        Some(_) => Err(actor_forbidden()),
    }
}

#[derive(Clone, Copy)]
pub struct WorkspacePublicationSources;

impl HoldingWorkSourcePreparation for WorkspacePublicationSources {
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

struct Prepared {
    port: TrustedWorkspacePublisher,
    verified: VerifiedWorkspacePublisher,
    workspace_id: String,
    candidate_version: i64,
    expected_pointer_version: i64,
    rollback: bool,
}

#[derive(Clone)]
pub struct WorkspacePublicationHttpService {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub holding_slug: String,
    pub publications: Arc<WorkspacePublicationService>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl WorkspacePublicationHttpService {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        holding_slug: String,
        publications: Arc<WorkspacePublicationService>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            authorizer,
            holding,
            company,
            holding_slug,
            publications,
            clock,
        }
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company
    }

    async fn prepare(
        &self,
        current: &AuthorizedWorkContext,
        workspace_id: &str,
        input: &PublicationInput,
        context_user: Option<&str>,
    ) -> Result<Prepared, BusinessError> {
        current.require_permission(PUBLICATION_PERMISSION)?;
        if current.holding_id() != &self.holding
            || current.selection().workspace().company_id != self.company
        {
            return Err(scope_required());
        }
        verify_context_user(context_user, current.user_id().as_str())?;
        if !bounded_id(workspace_id) || !bounded_id(&self.holding_slug) {
            return Err(invalid("Provide a bounded scoped workspace publication request."));
        }
        let mut port = TrustedWorkspacePublisher::from_context(current, self.holding_slug.clone());
        let verified = port.fresh_publisher(self.clock.now().get()).await?;
        Ok(Prepared {
            port,
            verified,
            workspace_id: workspace_id.to_owned(),
            candidate_version: input.candidate_version,
            expected_pointer_version: input.expected_pointer_version,
            rollback: input.rollback,
        })
    }

    async fn require_same_publisher(
        &self,
        current: &AuthorizedWorkContext,
        verified: &VerifiedWorkspacePublisher,
    ) -> Result<(), BusinessError> {
        current.require_permission(PUBLICATION_PERMISSION)?;
        if current.holding_id() != &self.holding
            || current.selection().workspace().company_id != self.company
        {
            return Err(scope_required());
        }
        let mut port = TrustedWorkspacePublisher::from_context(current, self.holding_slug.clone());
        let fresh = port.fresh_publisher(self.clock.now().get()).await?;
        if &fresh != verified {
            return Err(publisher_changed());
        }
        Ok(())
    }

    pub async fn publish<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        workspace_id: String,
        input: PublicationInput,
        context_user: Option<String>,
    ) -> Result<WorkspacePublicationReceiptDto, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let expected_company = self.company.clone();
        let service = self.clone();
        let slot: Arc<Mutex<Option<HoldingWorkspaceRequest>>> = Arc::new(Mutex::new(None));
        let prepared = service
            .authorizer
            .execute_with_sources_deferred(
                host,
                proof.clone(),
                {
                    let slot = slot.clone();
                    let expected = expected_company.clone();
                    move || {
                        let selected = validated_workspace(workspace()?, &expected)?;
                        let mut slot = slot
                            .lock()
                            .map_err(|_| actor_forbidden())?;
                        *slot = Some(selected.clone());
                        Ok(selected)
                    }
                },
                publication_access(),
                WorkspacePublicationSources,
                {
                    let service = service.clone();
                    move |_connection, current| {
                        let service = service.clone();
                        let workspace_id = workspace_id.clone();
                        let input = input;
                        let context_user = context_user.clone();
                        Box::pin(async move {
                            service
                                .prepare(current, &workspace_id, &input, context_user.as_deref())
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    }
                },
            )
            .await?;
        let selected = {
            let mut slot = slot.lock().map_err(|_| PgTransactionError::Business(actor_forbidden()))?;
            slot.take().ok_or_else(|| PgTransactionError::Business(actor_forbidden()))?
        };
        let verified = prepared.verified.clone();
        service
            .authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                {
                    let expected = expected_company.clone();
                    move || validated_workspace(selected, &expected)
                },
                publication_access(),
                WorkspacePublicationSources,
                {
                    let service = service.clone();
                    move |_connection, current| {
                        let service = service.clone();
                        let verified = verified.clone();
                        Box::pin(async move {
                            service
                                .require_same_publisher(current, &verified)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    }
                },
            )
            .await?;
        let mut port = prepared.port;
        let command = WorkspacePublicationCommand {
            workspace_id: prepared.workspace_id,
            candidate_version: prepared.candidate_version,
            expected_pointer_version: prepared.expected_pointer_version,
            now: service.clock.now().get(),
            rollback: prepared.rollback,
        };
        let published = service
            .publications
            .publish(&mut port, &command)
            .await
            .map_err(PgTransactionError::Business)?;
        receipt(&published, &service.company).map_err(PgTransactionError::Business)
    }
}

pub struct WorkspacePublicationHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub service: Arc<WorkspacePublicationHttpService>,
}

pub struct WorkspacePublicationRegistration {
    pub host: String,
    pub holding_slug: String,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub publications: Arc<WorkspacePublicationService>,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

impl WorkspacePublicationRegistration {
    pub fn new(
        host: String,
        holding_slug: String,
        holding_id: HoldingId,
        company: CompanyId,
        authorizer: Arc<HoldingWorkAuthorizer>,
        publications: Arc<WorkspacePublicationService>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            holding: holding_id,
            company,
            authorizer,
            publications,
            clock,
        }
    }

    pub fn into_target(self) -> Result<WorkspacePublicationHttpTarget, BusinessError> {
        if self.host.is_empty() || self.holding_slug.is_empty() {
            return Err(configuration());
        }
        let service = WorkspacePublicationHttpService::new(
            self.authorizer,
            self.holding,
            self.company,
            self.holding_slug.clone(),
            self.publications,
            self.clock,
        );
        Ok(WorkspacePublicationHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            service: Arc::new(service),
        })
    }
}

struct PublicationState {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: BTreeMap<(String, String, String), Arc<WorkspacePublicationHttpService>>,
}

pub fn workspace_publication_http_router(
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    targets: Vec<WorkspacePublicationHttpTarget>,
) -> Result<Router, BusinessError> {
    policy.validate()?;
    let mut configured = BTreeMap::new();
    for target in targets {
        let key = (
            target.host.clone(),
            target.holding_slug.clone(),
            target.service.company_id().as_str().to_owned(),
        );
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.service.company_id().as_str().trim().is_empty()
            || configured.insert(key, target.service).is_some()
        {
            return Err(configuration());
        }
    }
    if configured.is_empty() {
        return Err(configuration());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding}/workspaces/{workspace}/publications",
            post(publish_workspace),
        )
        .route(
            "/api/v1/holdings/{holding}/workspaces/{workspace}/rollbacks",
            post(rollback_workspace),
        )
        .with_state(Arc::new(PublicationState {
            policy,
            scopes,
            targets: configured,
        })))
}

async fn publish_workspace(
    State(state): State<Arc<PublicationState>>,
    Path((slug, workspace_id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    respond(dispatch(state, slug, workspace_id, headers, body, false).await)
}

async fn rollback_workspace(
    State(state): State<Arc<PublicationState>>,
    Path((slug, workspace_id)): Path<(String, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    respond(dispatch(state, slug, workspace_id, headers, body, true).await)
}

async fn dispatch(
    state: Arc<PublicationState>,
    slug: String,
    workspace_id: String,
    headers: HeaderMap,
    body: Bytes,
    rollback: bool,
) -> Result<WorkspacePublicationReceiptDto, Error> {
    let input = parse_body(&body, rollback).map_err(PgTransactionError::Business)?;
    let host = unique_request_header(&headers, "host")
        .map_err(PgTransactionError::Business)?
        .ok_or_else(|| PgTransactionError::Business(missing()))?;
    let target = selected_company_target(&state.targets, &host, &slug, &headers)
        .map_err(PgTransactionError::Business)?
        .clone();
    let inbound = parse_inbound_account_request(&state.policy, &headers)
        .map_err(PgTransactionError::Business)?;
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return Err(PgTransactionError::Business(missing()));
    }
    if unique_request_header(&headers, "origin")
        .map_err(PgTransactionError::Business)?
        .is_some_and(|value| value != inbound.expected_origin())
    {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )));
    }
    let context_user = supplied_context_user(&headers).map_err(PgTransactionError::Business)?;
    let (branch, department) = state
        .scopes
        .slugs(&headers)
        .map_err(PgTransactionError::Business)?
        .clone();
    let captured = CapturedHoldingMutation::capture(&headers, branch, department);
    target
        .publish(
            &host,
            inbound.into_proof(),
            move || captured.resolve(),
            workspace_id,
            input,
            context_user,
        )
        .await
}

fn respond(result: Result<WorkspacePublicationReceiptDto, Error>) -> Response {
    let mut response = match result {
        Ok(data) => {
            let mut response = Json(serde_json::json!({ "data": data })).into_response();
            *response.status_mut() = StatusCode::OK;
            response
        }
        Err(error) => {
            let error = match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            };
            let status = match error.kind {
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::Conflict => StatusCode::CONFLICT,
                FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            };
            let body = Json(serde_json::json!({
                "error": {"code": error.code, "message": error.message}
            }))
            .into_response();
            let mut response = Response::new(body.into_body());
            *response.status_mut() = status;
            response
        }
    };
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

#[cfg(test)]
#[path = "../../../tests/integration/agent/workspace-publication-http.rs"]
mod http_postgres;

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderName, HeaderValue};
    use erpx_identity_access_server::public::{
        HoldingOrigin, SystemAccountClock,
        account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };
    use std::collections::BTreeSet;

    struct FixedScopes;

    impl BusinessScopeSlugs for FixedScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((Some("north".to_owned()), Some("engineering".to_owned())))
        }
    }

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        }
    }

    fn lazy_pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn clock() -> Arc<dyn Clock + Send + Sync> {
        Arc::new(SystemAccountClock)
    }

    fn authorizer(policy: &AccountPolicy) -> Arc<HoldingWorkAuthorizer> {
        let registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                policy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".to_owned(),
                    write_binding: "HOLDING_H001_DB".to_owned(),
                    read_binding: "HOLDING_H001_READ_DB".to_owned(),
                    files_binding: "HOLDING_H001_FILES".to_owned(),
                }],
            )
            .unwrap(),
        );
        Arc::new(
            HoldingWorkAuthorizer::new(
                lazy_pool(),
                lazy_pool(),
                HoldingId::new("h001").unwrap(),
                policy.clone(),
                clock(),
                registry,
            )
            .unwrap(),
        )
    }

    fn registration(host: &str, slug: &str, company: &str) -> WorkspacePublicationRegistration {
        let policy = policy();
        WorkspacePublicationRegistration::new(
            host.to_owned(),
            slug.to_owned(),
            HoldingId::new("h001").unwrap(),
            CompanyId::new(company).unwrap(),
            authorizer(&policy),
            Arc::new(WorkspacePublicationService::new(
                std::iter::empty(),
                BTreeMap::new(),
            )),
            clock(),
        )
    }

    fn receipt_value(company: &str) -> WorkspacePublicationReceipt {
        WorkspacePublicationReceipt {
            company_id: company.to_owned(),
            workspace_id: "workspace-1".to_owned(),
            menu_id: "menu-1".to_owned(),
            candidate_version: 2,
            candidate_hash: "candidate-hash".to_owned(),
            baseline_version: 1,
            baseline_hash: "baseline-hash".to_owned(),
            pointer_version: 3,
            actor_id: "user-1".to_owned(),
        }
    }

    #[test]
    fn parse_body_accepts_publish_and_rollback_versions() {
        let body = br#"{"candidateVersion":2,"expectedPointerVersion":2}"#;
        assert_eq!(
            parse_body(body, false).unwrap(),
            PublicationInput {
                candidate_version: 2,
                expected_pointer_version: 2,
                rollback: false,
            }
        );
        assert_eq!(
            parse_body(body, true).unwrap(),
            PublicationInput {
                candidate_version: 2,
                expected_pointer_version: 2,
                rollback: true,
            }
        );
        assert_eq!(
            parse_body(br#"{"candidateVersion":1,"expectedPointerVersion":0}"#, false).unwrap(),
            PublicationInput {
                candidate_version: 1,
                expected_pointer_version: 0,
                rollback: false,
            }
        );
    }

    #[test]
    fn parse_body_rejects_claims_types_bounds_and_duplicates() {
        for body in [
            r#"{"candidateVersion":2,"expectedPointerVersion":2,"actorId":"user-1"}"#,
            r#"{"candidateVersion":2,"expectedPointerVersion":2,"companyId":"c1"}"#,
            r#"{"candidateVersion":2,"expectedPointerVersion":2,"rollback":true}"#,
            r#"{"candidateVersion":"2","expectedPointerVersion":2}"#,
            r#"{"candidateVersion":2.0,"expectedPointerVersion":2}"#,
            r#"{"candidateVersion":2}"#,
            r#"{"candidateVersion":0,"expectedPointerVersion":2}"#,
            r#"{"candidateVersion":-1,"expectedPointerVersion":2}"#,
            r#"{"candidateVersion":2,"expectedPointerVersion":-1}"#,
            r#"{"candidateVersion":9007199254740992,"expectedPointerVersion":2}"#,
            r#"{"candidateVersion":2,"candidateVersion":3,"expectedPointerVersion":2}"#,
        ] {
            let error = parse_body(body.as_bytes(), false).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_PUBLICATION_HTTP_INVALID", "{body}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{body}");
        }
        let oversized = "x".repeat(MAX_BODY + 1);
        assert_eq!(
            parse_body(oversized.as_bytes(), false).unwrap_err().code,
            "WORKSPACE_PUBLICATION_HTTP_INVALID"
        );
    }

    #[test]
    fn publication_access_requires_exact_publish_permission() {
        let access = publication_access();
        assert_eq!(access.destination, PUBLICATION_DESTINATION);
        assert!(access.api);
        assert!(access.module.is_none());
        match access.permission {
            WorkPermissionRequirement::Exact(permission) => {
                assert_eq!(permission, MENU_PUBLISH_PERMISSION);
                assert_eq!(permission, "agent.menu.publish");
            }
            _ => panic!("expected exact permission"),
        }
        assert_eq!(PUBLICATION_PERMISSION, "agent.menu.publish");
    }

    #[test]
    fn validated_workspace_forces_mutation_and_pins_company() {
        let company = CompanyId::new("c1").unwrap();
        let selected = validated_workspace(
            HoldingWorkspaceRequest {
                company_id: CompanyId::new("c1").unwrap(),
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: false,
            },
            &company,
        )
        .unwrap();
        assert!(selected.mutation);
        let error = validated_workspace(
            HoldingWorkspaceRequest {
                company_id: CompanyId::new("c2").unwrap(),
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: false,
            },
            &company,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn context_user_absent_or_exact_match_only() {
        assert!(verify_context_user(None, "user-1").is_ok());
        assert!(verify_context_user(Some("user-1"), "user-1").is_ok());
        for supplied in ["user-2", "", " ", "user\n1"] {
            let error = verify_context_user(Some(supplied), "user-1").unwrap_err();
            assert_eq!(error.code, "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN", "{supplied:?}");
            assert_eq!(error.kind, FailureKind::Forbidden, "{supplied:?}");
        }
        let mut headers = HeaderMap::new();
        assert_eq!(supplied_context_user(&headers).unwrap(), None);
        let name = HeaderName::from_static("x-erpx-context-user");
        headers.insert(name.clone(), HeaderValue::from_static("user-1"));
        assert_eq!(supplied_context_user(&headers).unwrap(), Some("user-1".to_owned()));
        headers.append(name, HeaderValue::from_static("user-2"));
        assert_eq!(
            supplied_context_user(&headers).unwrap_err().code,
            "WORKSPACE_PUBLICATION_ACTOR_FORBIDDEN"
        );
    }

    #[test]
    fn receipt_is_company_pinned_with_exact_keys() {
        let company = CompanyId::new("c1").unwrap();
        let dto = receipt(&receipt_value("c1"), &company).unwrap();
        let json = serde_json::to_value(&dto).unwrap();
        let keys: BTreeSet<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys,
            BTreeSet::from([
                "actorId",
                "baselineHash",
                "baselineVersion",
                "candidateHash",
                "candidateVersion",
                "companyId",
                "menuId",
                "pointerVersion",
                "workspaceId",
            ])
        );
        assert_eq!(json["candidateVersion"], 2);
        assert_eq!(json["pointerVersion"], 3);
        let error = receipt(&receipt_value("c2"), &company).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let mut damaged = receipt_value("c1");
        damaged.candidate_hash = " ".to_owned();
        let error = receipt(&damaged, &company).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn registration_rejects_empty_host_or_slug() {
        for (host, slug) in [("", "acme"), ("acme.example.test", "")] {
            let error = registration(host, slug, "c1")
                .into_target()
                .err()
                .expect("empty host or slug must be rejected");
            assert_eq!(error.code, "WORKSPACE_PUBLICATION_HTTP_CONFIGURATION_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let target = registration("acme.example.test", "acme", "c1").into_target().unwrap();
        assert_eq!(target.service.company_id().as_str(), "c1");
    }

    #[tokio::test]
    async fn router_rejects_empty_and_duplicate_targets() {
        let error = workspace_publication_http_router(
            Arc::new(policy()),
            Arc::new(FixedScopes),
            Vec::new(),
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_HTTP_CONFIGURATION_INVALID");
        let first = registration("acme.example.test", "acme", "c1").into_target().unwrap();
        let second = registration("acme.example.test", "acme", "c1").into_target().unwrap();
        let error = workspace_publication_http_router(
            Arc::new(policy()),
            Arc::new(FixedScopes),
            vec![first, second],
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_HTTP_CONFIGURATION_INVALID");
        let only = registration("acme.example.test", "acme", "c1").into_target().unwrap();
        assert!(
            workspace_publication_http_router(
                Arc::new(policy()),
                Arc::new(FixedScopes),
                vec![only],
            )
            .is_ok()
        );
    }

    fn state() -> Arc<PublicationState> {
        let target = registration("acme.example.test", "acme", "c1").into_target().unwrap();
        let mut targets = BTreeMap::new();
        targets.insert(
            (
                target.host.clone(),
                target.holding_slug.clone(),
                target.service.company_id().as_str().to_owned(),
            ),
            target.service,
        );
        Arc::new(PublicationState {
            policy: Arc::new(policy()),
            scopes: Arc::new(FixedScopes),
            targets,
        })
    }

    fn dispatch_error(
        result: Result<WorkspacePublicationReceiptDto, Error>,
    ) -> BusinessError {
        match result {
            Err(PgTransactionError::Business(error)) => error,
            Err(PgTransactionError::Persistence(_)) => panic!("persistence error must not occur"),
            Ok(_) => panic!("dispatch must be denied"),
        }
    }

    #[tokio::test]
    async fn dispatch_rejects_invalid_body_before_auth() {
        let error = dispatch_error(
            dispatch(
                state(),
                "acme".to_owned(),
                "workspace-1".to_owned(),
                HeaderMap::new(),
                Bytes::from_static(br#"{"candidateVersion":0,"expectedPointerVersion":0}"#),
                false,
            )
            .await,
        );
        assert_eq!(error.code, "WORKSPACE_PUBLICATION_HTTP_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn dispatch_rejects_missing_host_and_unknown_target() {
        let body = Bytes::from_static(br#"{"candidateVersion":2,"expectedPointerVersion":2}"#);
        let error = dispatch_error(
            dispatch(
                state(),
                "acme".to_owned(),
                "workspace-1".to_owned(),
                HeaderMap::new(),
                body.clone(),
                false,
            )
            .await,
        );
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("host"),
            HeaderValue::from_static("acme.example.test"),
        );
        let error = dispatch_error(
            dispatch(
                state(),
                "unknown".to_owned(),
                "workspace-1".to_owned(),
                headers,
                body,
                false,
            )
            .await,
        );
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn success_response_wraps_exact_receipt_data_only() {
        let company = CompanyId::new("c1").unwrap();
        let dto = receipt(&receipt_value("c1"), &company).unwrap();
        let response = respond(Ok(dto));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        let data = json.as_object().unwrap();
        assert_eq!(data.len(), 1);
        assert_eq!(data["data"]["workspaceId"], "workspace-1");
        assert_eq!(data["data"]["candidateVersion"], 2);
        assert_eq!(data["data"]["pointerVersion"], 3);
    }

    #[tokio::test]
    async fn business_error_response_maps_status_without_extra_fields() {
        let response = respond(Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "WORKSPACE_PUBLICATION_STALE_POINTER",
            "The active workspace document pointer changed; reload it and retry.",
        ))));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        let error = json.as_object().unwrap();
        assert_eq!(error.len(), 1);
        assert_eq!(error["error"]["code"], "WORKSPACE_PUBLICATION_STALE_POINTER");
        assert!(error["error"].as_object().unwrap().get("candidateHash").is_none());
    }
}





