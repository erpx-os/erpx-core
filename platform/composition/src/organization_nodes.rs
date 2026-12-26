//! Native Organization node/tree, sharing, lifecycle and business-unit
//! assembly. Retained Account/Holding authority is supplied by the selected
//! coordinator; this module only projects the actor, runs the owner use case
//! and renders the bounded reply.
use erpx_identity_access_server::public::{
    DeviceProof,
    account_inbound_http::CapturedHoldingMutation,
    command_metadata::project_command_iam,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_organization_server::public::organization_nodes::{
    ChangeFilters, ClockSource, NodeChangeInput, NodeDecisionInput, OrganizationCommand,
    OrganizationCommandActor, OrganizationWorkspace, PgOrganizationNodes, PreviewResult,
    cancel_change, preview_change, read_workspace, review_change, save_change,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use erpx_workflow_server::public::commands::CommandJson;
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
type CommandFuture<'a> = Pin<Box<dyn Future<Output = Result<Value, Error>> + Send + 'a>>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORGANIZATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

#[derive(Clone)]
pub struct OrganizationNodesConfiguration {
    holding: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
}

impl OrganizationNodesConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            companies: Arc::new(BTreeSet::from([company])),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            holding,
            companies: Arc::new(companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        &self.companies
    }

    pub fn company(&self) -> Option<&CompanyId> {
        (self.companies.len() == 1)
            .then(|| self.companies.first())
            .flatten()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        &self.holding == holding && self.companies.contains(company)
    }

    pub(crate) fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        if let Ok(request) = captured.resolve_rendered_read() {
            return if self.companies.contains(&request.company_id) {
                Ok(request)
            } else {
                Err(scope())
            };
        }
        let Some(company) = self.company() else {
            return Err(scope());
        };
        CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company.clone())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct OrganizationSources;

impl HoldingWorkSourcePreparation for OrganizationSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct OrganizationWorkspaceResponse {
    pub data: OrganizationWorkspace,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrganizationCommandResponse {
    pub data: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct OrganizationPreviewResponse {
    pub data: PreviewResult,
}

pub(crate) fn command_actor(
    current: &AuthorizedWorkContext,
) -> Result<OrganizationCommand, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(OrganizationCommand {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().into()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().into()),
        authority: Some(
            erpx_organization_server::public::organization_nodes::OrganizationAuthority {
                session_id: current.session_id().as_str().into(),
                revision: selected.revision(),
                assignment_version: assignment.version,
            },
        ),
        iam_json: CommandJson::from_serializable(&project_command_iam(current)?)?
            .as_str()
            .to_owned(),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().into()),
    })
}

pub(crate) fn organization_actor(
    current: &AuthorizedWorkContext,
) -> Result<OrganizationCommandActor, BusinessError> {
    Ok(OrganizationCommandActor {
        holding_id: current.holding_id().clone(),
        command: command_actor(current)?,
        modules: current.modules().to_vec(),
        permissions: current.command_iam_metadata().permissions.clone(),
    })
}

fn filters(input: &std::collections::BTreeMap<String, String>) -> ChangeFilters {
    ChangeFilters::parse(input)
}

pub struct OrganizationNodeService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: OrganizationNodesConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> OrganizationNodeService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: OrganizationNodesConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn configuration(&self) -> &OrganizationNodesConfiguration {
        &self.configuration
    }

    fn access(write: bool) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: if write {
                "organization.manage".into()
            } else {
                "people.manage".into()
            },
            module: None,
            destination: "people/organization".into(),
            api: true,
        }
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: std::collections::BTreeMap<String, String>,
    ) -> Result<OrganizationWorkspaceResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        let input_configuration = configuration.clone();
        let input = move || {
            let mut request = input()?;
            if !input_configuration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(false),
                OrganizationSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        let actor = organization_actor(current)?;
                        let mut ports = PgOrganizationNodes::new(connection);
                        let data = read_workspace(&mut ports, &actor, &filters(&query)).await?;
                        Ok(OrganizationWorkspaceResponse { data })
                    })
                },
            )
            .await
    }

    pub async fn save<Input, Prepare>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
    ) -> Result<OrganizationCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
    {
        self.command(
            host,
            proof,
            input,
            prepare,
            move |ports, actor, value, key, clock| {
                Box::pin(async move {
                    let id = value
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned);
                    let submit = value
                        .get("submit")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let change = NodeChangeInput::parse(&value).map_err(Error::from)?;
                    save_change(ports, actor, key, id.as_deref(), change, submit, clock).await
                })
            },
        )
        .await
    }

    pub async fn preview<Input, Prepare>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
    ) -> Result<OrganizationPreviewResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
    {
        self.preview_command(host, proof, input, prepare).await
    }

    async fn preview_command<Input, Prepare>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
    ) -> Result<OrganizationPreviewResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
    {
        let configuration = self.configuration.clone();
        let input_configuration = configuration.clone();
        let input = move || {
            let mut request = input()?;
            if !input_configuration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(true),
                OrganizationSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let prepare = prepare.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        let (_key, value) = prepare()?;
                        let change = NodeChangeInput::parse(&value)?;
                        let actor = organization_actor(current)?;
                        let mut ports = PgOrganizationNodes::new(connection);
                        let data = preview_change(&mut ports, actor, change).await?;
                        Ok(OrganizationPreviewResponse { data })
                    })
                },
            )
            .await
    }

    pub async fn review<Input, Prepare>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
        change_id: String,
    ) -> Result<OrganizationCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
    {
        self.command(
            host,
            proof,
            input,
            prepare,
            move |ports, actor, value, key, clock| {
                let change_id = change_id.clone();
                Box::pin(async move {
                    let decision = NodeDecisionInput::parse(&value).map_err(Error::from)?;
                    review_change(ports, actor, &change_id, decision, key, clock).await
                })
            },
        )
        .await
    }

    pub async fn cancel<Input, Prepare>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
        change_id: String,
    ) -> Result<OrganizationCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
    {
        self.command(
            host,
            proof,
            input,
            prepare,
            move |ports, actor, value, key, clock| {
                let change_id = change_id.clone();
                Box::pin(async move {
                    let expected_version = value
                        .get("expectedVersion")
                        .and_then(Value::as_i64)
                        .filter(|value| *value >= 1)
                        .ok_or_else(|| {
                            BusinessError::invalid(
                                "VALIDATION_FAILED",
                                "Provide the change version.",
                            )
                        })
                        .map_err(Error::from)?;
                    cancel_change(ports, actor, &change_id, expected_version, key, clock).await
                })
            },
        )
        .await
    }

    async fn command<Input, Prepare, Action>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        prepare: Prepare,
        action: Action,
    ) -> Result<OrganizationCommandResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Prepare: Fn() -> Result<(CommandKey, Value), BusinessError> + Clone + Send + Sync + 'static,
        Action: for<'a, 'c> Fn(
                &'a mut PgOrganizationNodes<'c>,
                OrganizationCommandActor,
                Value,
                &'a str,
                &'a dyn ClockSource,
            ) -> CommandFuture<'a>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let configuration = self.configuration.clone();
        let input_configuration = configuration.clone();
        let clock = self.clock.clone();
        let input = move || {
            let mut request = input()?;
            if !input_configuration.companies().contains(&request.company_id) {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(true),
                OrganizationSources,
                move |connection, current| {
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let prepare = prepare.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        if !configuration.allows(
                            current.holding_id(),
                            &current.selection().workspace().company_id,
                        ) {
                            return Err(scope().into());
                        }
                        let (key, value) = prepare()?;
                        let actor = organization_actor(current)?;
                        let mut ports = PgOrganizationNodes::new(connection);
                        let data =
                            action(&mut ports, actor, value, key.as_str(), clock.as_ref()).await?;
                        Ok(OrganizationCommandResponse { data })
                    })
                },
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    fn many(count: usize) -> BTreeSet<CompanyId> {
        (0..count)
            .map(|i| company(&format!("local-co-{i}")))
            .collect()
    }

    fn selected_headers(company: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "1"),
        ] {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                value.parse::<HeaderValue>().unwrap(),
            );
        }
        headers
    }

    #[test]
    fn allows_selected_company_in_same_holding_only() {
        let holding = HoldingId::new("h001").unwrap();
        let other = HoldingId::new("h002").unwrap();
        let configuration =
            OrganizationNodesConfiguration::with_companies(holding.clone(), many(257));
        assert!(configuration.allows(&holding, &company("local-co-0")));
        assert!(configuration.allows(&holding, &company("local-co-256")));
        assert!(!configuration.allows(&holding, &company("local-co-257")));
        assert!(!configuration.allows(&other, &company("local-co-0")));
        let empty =
            OrganizationNodesConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert!(!empty.allows(&holding, &company("local-co-0")));
        assert_eq!(configuration.company(), None);
        let sole = OrganizationNodesConfiguration::new(holding.clone(), company("local-co-0"));
        assert_eq!(sole.company().map(CompanyId::as_str), Some("local-co-0"));
        assert_eq!(sole.companies().len(), 1);
    }

    #[test]
    fn resolve_read_uses_selected_actor_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = OrganizationNodesConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_read(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = OrganizationNodesConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-999");
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "ORGANIZATION_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_fails_closed_on_multiple_companies() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = OrganizationNodesConfiguration::with_companies(holding, many(2));
        let error = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "ORGANIZATION_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn resolve_read_without_selection_uses_sole_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = OrganizationNodesConfiguration::new(holding, company("local-co-0"));
        let request = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-0");
        assert!(request.expected.is_none());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_partial_selection() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = OrganizationNodesConfiguration::new(holding, company("local-co-0"));
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            "local-co-0".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
