//! Native Agent governance composition.
//!
//! Account session, current IAM authority and the serializable Holding unit are
//! resolved here; catalogue/pool/assignment/session rules stay in the Agent
//! owner crate. Provider credentials and quota runtime remain A1-deferred and
//! are mounted separately.
use crate::business_http::BusinessScopeSlugs;
#[cfg(any(feature = "private-field-api", test))]
use erpx_agent_server::public::agents_public_read::{
    AgentsPublicReadBackend, AgentsPublicReadFuture, AgentsPublicReadRequest,
};
use erpx_agent_server::public::governance::{
    AgentActor, AgentGovernanceHttpBackend, AgentGovernanceHttpCommandRequest,
    AgentGovernanceHttpFuture, AgentGovernanceHttpReadRequest, AgentGovernanceHttpTarget,
    AgentGovernancePorts, AgentRecordReadKind, AgentWorkspaceHttpBackend, AgentWorkspaceHttpFuture,
    AgentWorkspaceHttpKind, AgentWorkspaceHttpReadRequest, AgentWorkspaceHttpTarget,
    PgAgentGovernance, PgAgentWorkspaceRead, RecordKind, agent_evidence_record_read,
    agent_workspace_read, change_agent_pool, change_agent_record, change_private_session,
    create_agent, create_agent_pool, create_agent_version,
    router_for_holdings as agent_workspace_router_for_holdings, start_agent_assignment,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
#[cfg(any(feature = "private-field-api", test))]
use erpx_platform_administration_server::public::agent_evidence_http::{
    AgentEvidenceHttpBackend, AgentEvidenceHttpQuery, AgentEvidenceHttpReadRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_work_projection_server::public::work_navigation_http::canonical_destination_links;
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "AGENT_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn require_configured_company(
    requested: &CompanyId,
    configured: &CompanyId,
) -> Result<(), BusinessError> {
    if requested != configured {
        return Err(scope());
    }
    Ok(())
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_UNAVAILABLE",
        "The Agent service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

#[derive(Clone, Copy)]
struct AgentSources;

impl HoldingWorkSourcePreparation for AgentSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct AgentGovernanceConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl AgentGovernanceConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn agent_actor(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
) -> Result<AgentActor, BusinessError> {
    Ok(AgentActor::new(
        holding.as_str(),
        crate::finance_journal_actor::command_actor(current)?,
        current.modules().to_vec(),
        current.command_iam_metadata().permissions.clone(),
    ))
}

fn record_kind(entity: &str) -> Option<RecordKind> {
    match entity {
        "agent" => Some(RecordKind::Agent),
        "version" => Some(RecordKind::Version),
        "assignment" => Some(RecordKind::Assignment),
        _ => None,
    }
}

pub struct AgentGovernanceService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: AgentGovernanceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> AgentGovernanceService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: AgentGovernanceConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        key: String,
        body: Value,
    ) -> Result<Value, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let selection_company = company.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    require_configured_company(&request.company_id, &selection_company)?;
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "ai.manage".into(),
                    module: Some("agent".into()),
                    destination: "agents".into(),
                    api: true,
                },
                AgentSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("ai.manage")?;
                        let actor = agent_actor(current, &holding)?;
                        let now = clock.now().get();
                        let mut ports = PgAgentGovernance::new(connection, &actor, now);
                        let id = body.get("id").and_then(Value::as_str);
                        let entity =
                            body.get("entity").and_then(Value::as_str).ok_or_else(|| {
                                invalid(
                                    "AGENT_ENTITY_REQUIRED",
                                    "Choose an Agent governance command.",
                                )
                            })?;
                        let data = match (id, entity) {
                            (Some(id), "pool") => {
                                change_agent_pool(&mut ports, id, &body, &key).await?
                            }
                            (Some(id), "session") => {
                                change_private_session(&mut ports, id, &body, &key).await?
                            }
                            (Some(id), entity) => {
                                let kind = record_kind(entity).ok_or_else(|| {
                                    invalid(
                                        "AGENT_ENTITY_REQUIRED",
                                        "Choose an Agent governance command.",
                                    )
                                })?;
                                change_agent_record(&mut ports, kind, id, &body, &key).await?
                            }
                            (None, "agent") => create_agent(&mut ports, &body, &key).await?,
                            (None, "version") => {
                                create_agent_version(&mut ports, &body, &key).await?
                            }
                            (None, "pool") => create_agent_pool(&mut ports, &body, &key).await?,
                            (None, "assignment") => {
                                start_agent_assignment(&mut ports, &body, &key).await?
                            }
                            (None, _) => {
                                return Err(invalid(
                                    "AGENT_ENTITY_REQUIRED",
                                    "Choose an Agent governance command.",
                                )
                                .into());
                            }
                        };
                        let _ = ports.actor();
                        let mut data = data;
                        canonical_destination_links(&mut data);
                        Ok(data)
                    })
                },
            )
            .await
    }
}

#[derive(Clone)]
enum AgentReadKind {
    Workspace {
        include_evidence: bool,
    },
    Record {
        kind: AgentRecordReadKind,
        id: String,
    },
}

impl<C: Clock + Send + Sync + 'static> AgentGovernanceService<C> {
    async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: AgentReadKind,
    ) -> Result<Value, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("agent".into()),
                    destination: "agent_evidence".into(),
                    api: true,
                },
                AgentSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let actor = agent_actor(current, &holding)?;
                        let now = clock.now().get();
                        let mut ports = PgAgentWorkspaceRead::new(connection, &actor, now);
                        let value = match kind {
                            AgentReadKind::Workspace { include_evidence } => {
                                agent_workspace_read(&actor, include_evidence, &mut ports).await
                            }
                            AgentReadKind::Record { kind, id } => {
                                agent_evidence_record_read(&actor, kind, &id, &mut ports).await
                            }
                        }?;
                        Ok(value)
                    })
                },
            )
            .await
    }
}

/// Exact Host/Holding front end for the native Agent workspace read. Authority
/// and the read-only Holding unit are resolved here; SQL stays in the owner.
pub struct AgentWorkspaceReadBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<AgentGovernanceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> AgentWorkspaceReadBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<AgentGovernanceService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let selection = CapturedHoldingMutation::capture(headers, branch, department);
        let request = if headers.contains_key("x-erpx-context-company") {
            selection.resolve_rendered_read()?
        } else {
            selection.resolve_read(self.service.company().clone())?
        };
        Ok((inbound.into_proof(), request))
    }
}

impl<C: Clock + Send + Sync + 'static> AgentWorkspaceHttpBackend for AgentWorkspaceReadBackend<C> {
    fn read<'a>(
        &'a self,
        request: AgentWorkspaceHttpReadRequest<'a>,
    ) -> AgentWorkspaceHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            let kind = match request.kind {
                AgentWorkspaceHttpKind::Workspace { include_evidence } => {
                    AgentReadKind::Workspace { include_evidence }
                }
                AgentWorkspaceHttpKind::Record { record_kind, id } => AgentReadKind::Record {
                    kind: AgentRecordReadKind::parse(record_kind)?,
                    id: id.to_owned(),
                },
            };
            self.service
                .read(request.host, proof, selection, kind)
                .await
                .map_err(business)
        })
    }
}

#[cfg(any(feature = "private-field-api", test))]
fn evidence_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_AGENT_UNAVAILABLE",
        "The native Agent evidence is unavailable.",
    )
}

#[cfg(any(feature = "private-field-api", test))]
/// Preserve the existing evidence authority and wire projection on the exact browser route.
pub(crate) struct AgentsPublicWorkspace {
    pub(crate) workspace: Arc<dyn AgentWorkspaceHttpBackend>,
    pub(crate) evidence: Option<Arc<dyn AgentEvidenceHttpBackend>>,
}

#[cfg(any(feature = "private-field-api", test))]
impl AgentsPublicReadBackend for AgentsPublicWorkspace {
    fn read<'a>(
        &'a self,
        request: AgentsPublicReadRequest<'a>,
    ) -> AgentsPublicReadFuture<'a, Value> {
        Box::pin(async move {
            let evidence_view = url::form_urlencoded::parse(request.query.unwrap_or("").as_bytes())
                .find(|(name, _)| name == "view")
                .is_some_and(|(_, value)| value == "evidence");
            let mut data = match (&self.evidence, evidence_view) {
                (Some(backend), true) => {
                    backend
                        .read(AgentEvidenceHttpReadRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            headers: request.headers,
                            query: AgentEvidenceHttpQuery::Workspace,
                        })
                        .await
                        .map_err(|error| {
                            if error.kind == FailureKind::Unavailable {
                                evidence_unavailable()
                            } else {
                                error
                            }
                        })?
                        .data
                }
                _ => {
                    let mut data = self
                        .workspace
                        .read(AgentWorkspaceHttpReadRequest {
                            host: request.host,
                            holding_slug: request.holding_slug,
                            holding_id: request.holding_id,
                            headers: request.headers,
                            kind: AgentWorkspaceHttpKind::Workspace {
                                include_evidence: false,
                            },
                        })
                        .await?;
                    if evidence_view {
                        return Err(evidence_unavailable());
                    }
                    if let Some(backend) = &self.evidence {
                        let evidence = backend
                            .read(AgentEvidenceHttpReadRequest {
                                host: request.host,
                                holding_slug: request.holding_slug,
                                headers: request.headers,
                                query: AgentEvidenceHttpQuery::Workspace,
                            })
                            .await
                            .map_err(|error| {
                                if error.kind == FailureKind::Unavailable {
                                    evidence_unavailable()
                                } else {
                                    error
                                }
                            })?
                            .data;
                        data["invocations"] = evidence["invocations"].clone();
                        data["sessions"] = evidence["sessions"].clone();
                    }
                    data
                }
            };
            canonical_destination_links(&mut data);
            Ok(data)
        })
    }
}

pub fn agent_workspace_target(
    host: String,
    holding_slug: String,
    holding_id: String,
    origin: String,
    backend: Arc<dyn AgentWorkspaceHttpBackend>,
) -> AgentWorkspaceHttpTarget {
    AgentWorkspaceHttpTarget {
        host,
        holding_slug,
        holding_id,
        origin,
        backend,
    }
}

pub fn agent_workspace_router(
    targets: Vec<AgentWorkspaceHttpTarget>,
) -> Result<erpx_platform_runtime_server::public::http_support::Router, BusinessError> {
    agent_workspace_router_for_holdings(targets)
}

pub struct AgentGovernanceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<AgentGovernanceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> AgentGovernanceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<AgentGovernanceService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let selection = CapturedHoldingMutation::capture(headers, branch, department);
        let request = if headers.contains_key("x-erpx-context-company") {
            selection.resolve_rendered_read()?
        } else {
            selection.resolve_read(self.service.company().clone())?
        };
        Ok((inbound.into_proof(), request))
    }
}

impl<C: Clock + Send + Sync + 'static> AgentGovernanceHttpBackend for AgentGovernanceBackend<C> {
    fn read<'a>(
        &'a self,
        _request: AgentGovernanceHttpReadRequest<'a>,
    ) -> AgentGovernanceHttpFuture<'a, Value> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "AGENT_WORKSPACE_READ_RETAINED",
                "The Agent workspace read is served by the retained reader.",
            ))
        })
    }

    fn command<'a>(
        &'a self,
        request: AgentGovernanceHttpCommandRequest<'a>,
    ) -> AgentGovernanceHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            if !matches!(
                request.body.get("entity").and_then(Value::as_str),
                Some("agent" | "version" | "pool" | "assignment" | "session")
            ) {
                return Err(invalid(
                    "AGENT_ENTITY_REQUIRED",
                    "Choose an Agent governance command.",
                ));
            }
            self.service
                .command(
                    request.host,
                    proof,
                    selection,
                    request.key.to_owned(),
                    request.body,
                )
                .await
                .map_err(business)
        })
    }
}

pub fn agent_target(
    host: String,
    holding_slug: String,
    origin: String,
    backend: Arc<dyn AgentGovernanceHttpBackend>,
) -> AgentGovernanceHttpTarget {
    AgentGovernanceHttpTarget {
        host,
        holding_slug,
        origin,
        backend,
    }
}

#[cfg(test)]
mod public_workspace_tests {
    use super::*;
    use erpx_platform_administration_server::public::agent_evidence_http::{
        AgentEvidenceHttpFuture, AgentEvidenceHttpResponse,
    };
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Workspace(AtomicUsize);

    impl AgentWorkspaceHttpBackend for Workspace {
        fn read<'a>(
            &'a self,
            request: AgentWorkspaceHttpReadRequest<'a>,
        ) -> AgentWorkspaceHttpFuture<'a, Value> {
            Box::pin(async move {
                assert!(matches!(
                    request.kind,
                    AgentWorkspaceHttpKind::Workspace {
                        include_evidence: false
                    }
                ));
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(json!({"agents": [{"id": "agent"}], "invocations": [], "sessions": []}))
            })
        }
    }

    struct Evidence;

    impl AgentEvidenceHttpBackend for Evidence {
        fn read<'a>(
            &'a self,
            request: AgentEvidenceHttpReadRequest<'a>,
        ) -> AgentEvidenceHttpFuture<'a, AgentEvidenceHttpResponse> {
            Box::pin(async move {
                assert_eq!(request.query, AgentEvidenceHttpQuery::Workspace);
                Ok(AgentEvidenceHttpResponse {
                    data: json!({"now": 123, "invocations": [{"id": "invocation"}], "sessions": []}),
                    context: json!({"notPublic": true}),
                })
            })
        }
    }

    #[tokio::test]
    async fn agent_root_selects_registered_evidence_or_combines_it_with_workspace() {
        let workspace = Arc::new(Workspace::default());
        let backend = AgentsPublicWorkspace {
            workspace: workspace.clone(),
            evidence: Some(Arc::new(Evidence)),
        };
        let headers = HeaderMap::new();
        let request = |query| AgentsPublicReadRequest {
            host: "holding.example",
            holding_slug: "holding",
            holding_id: "holding-id",
            headers: &headers,
            query,
        };
        let evidence = backend
            .read(request(Some("view=%65vidence&view=workspace")))
            .await
            .unwrap();
        assert_eq!(
            evidence,
            json!({"now": 123, "invocations": [{"id": "invocation"}], "sessions": []})
        );
        assert_eq!(workspace.0.load(Ordering::Relaxed), 0);
        let full = backend
            .read(request(Some("view=workspace&view=evidence")))
            .await
            .unwrap();
        assert_eq!(
            full,
            json!({"agents": [{"id": "agent"}], "invocations": [{"id": "invocation"}], "sessions": []})
        );
        let unavailable = AgentsPublicWorkspace {
            workspace,
            evidence: None,
        }
        .read(request(Some("view=evidence")))
        .await
        .unwrap_err();
        assert_eq!(unavailable.code, "NATIVE_AGENT_UNAVAILABLE");
    }

    #[test]
    fn command_selection_must_match_configured_company_scope() {
        let configured = CompanyId::new("company-a").unwrap();
        let other = CompanyId::new("company-b").unwrap();
        assert!(require_configured_company(&configured, &configured).is_ok());
        let error = require_configured_company(&other, &configured).unwrap_err();
        assert_eq!(error.code, "AGENT_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    struct DenyingWorkspace;

    impl AgentWorkspaceHttpBackend for DenyingWorkspace {
        fn read<'a>(
            &'a self,
            _request: AgentWorkspaceHttpReadRequest<'a>,
        ) -> AgentWorkspaceHttpFuture<'a, Value> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "AGENT_SCOPE_REQUIRED",
                    "Choose the current authorized Company workspace.",
                ))
            })
        }
    }

    struct CountingEvidence(Arc<AtomicUsize>);

    impl AgentEvidenceHttpBackend for CountingEvidence {
        fn read<'a>(
            &'a self,
            _request: AgentEvidenceHttpReadRequest<'a>,
        ) -> AgentEvidenceHttpFuture<'a, AgentEvidenceHttpResponse> {
            Box::pin(async move {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(AgentEvidenceHttpResponse {
                    data: json!({"now": 123, "invocations": [{"id": "invocation"}], "sessions": []}),
                    context: json!({"notPublic": true}),
                })
            })
        }
    }

    #[tokio::test]
    async fn policy_denial_skips_supplementary_evidence_fetch() {
        let calls = Arc::new(AtomicUsize::new(0));
        let backend = AgentsPublicWorkspace {
            workspace: Arc::new(DenyingWorkspace),
            evidence: Some(Arc::new(CountingEvidence(calls.clone()))),
        };
        let headers = HeaderMap::new();
        let error = backend
            .read(AgentsPublicReadRequest {
                host: "holding.example",
                holding_slug: "holding",
                holding_id: "holding-id",
                headers: &headers,
                query: None,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "AGENT_SCOPE_REQUIRED");
        assert_eq!(calls.load(Ordering::Relaxed), 0);
    }
}
