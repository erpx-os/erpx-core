use super::{
    AuthorizedWorkContext, BusinessError, Clock, CompanyId, Error, FailureKind,
    HoldingWorkspaceRequest, PackageEnforcementMode, PgConnection, PgSocialUnit, SocialRecordsPort,
    SocialScope, SocialService, TimestampMillis, WorkAuthorizationRequest, WorkScopeKind, business,
    current_package_catalogue, display_name, scope_error, social_scope,
};
use erpx_collaboration_server::public::inbox::{InboxPostFuture, InboxPostPolicy, encode_uri_component};
use erpx_collaboration_server::public::social::{
    Change, PostSource, Receipt, SocialHomeAdditions, SocialHomeCandidate, SocialHomePolicy, SocialHomePolicyFuture,
    SocialHomeSelection, read_social_thread_candidate, social_audience_teams,
};
use erpx_collaboration_server::public::social_http::{
    SocialAudienceOptionsData, SocialPageData, SocialPresentationData,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess, purchased_accesses,
};
use erpx_commercial_server::public::purchases::CapabilityPurpose;
use erpx_identity_access_server::public::{
    DeviceProof,
    account_work_roles::{lock_account_work_roles, read_account_work_roles},
    effective_authority::{HoldingWorkSourcePreparation, WorkPermissionRequirement},
    pms_social_event_recipients::{pms_social_conversation_readable, pms_social_source_readable},
    work_context::HoldingWorkContextInspector,
};
use erpx_operations_server::public::record_source::{SocialTaskSource, read_social_task_source};
use erpx_organization_server::public::organization_nodes::{
    social_audience_branches, social_department_name,
};
use erpx_pms_server::public::pms_social_event::{PmsSocialSource, pms_social_source_for_company};
use erpx_projects_server::public::staff_facts::{
    SocialProjectAccess, SocialProjectReference, social_project_audiences,
    social_project_reference, staff_project,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandField, CommandJson, WorkAuthority, command_fingerprint,
};
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{AssignmentId, CommandKey, RecordId};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

pub(super) struct SourceEntryInput {
    pub(super) post_id: RecordId,
    pub(super) assignment: AssignmentId,
    pub(super) version: i64,
}

#[derive(Clone, Copy)]
struct CandidateRoleSources;

impl HoldingWorkSourcePreparation for CandidateRoleSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(lock_account_work_roles(c, false))
    }
}

impl<C: Clock + Send + Sync + 'static> SocialService<C> {
    pub(super) async fn source_entry(
        &self,
        inspector: &HoldingWorkContextInspector,
        host: &str,
        proof: DeviceProof,
        workspace: HoldingWorkspaceRequest,
        input: SourceEntryInput,
    ) -> Result<bool, Error> {
        let clock = self.clock.clone();
        let input = Arc::new(input);
        let holding = self.configuration.holding.clone();
        inspector
            .with_account_work(
                host,
                proof,
                workspace,
                CandidateRoleSources,
                move |c, account| {
                    let clock = clock.clone();
                    let input = input.clone();
                    let holding = holding.clone();
                    Box::pin(async move {
                        let request = account.request();
                        if request.holding_id != holding {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let roles = read_account_work_roles(c, account, now, true).await?;
                        let Some(permissions) = roles
                            .eligible_role_permissions(
                                c,
                                &input.assignment,
                                input.version,
                                &["records.read", "finance.read"],
                            )
                            .await?
                        else {
                            return Ok(false);
                        };
                        let [records, finance] = permissions.as_slice() else {
                            return Err(super::unavailable().into());
                        };
                        let workspace = roles.workspace();
                        let reader = SocialScope::new(
                            workspace.company_id.as_str(),
                            roles.user_id().as_str(),
                            input.assignment.as_str(),
                            "",
                            now,
                        )?
                        .assignment_version(input.version)
                        .branch(workspace.branch_id.as_ref().map(RecordId::as_str))?
                        .department(workspace.department_id.as_ref().map(RecordId::as_str))?;
                        let purchase = PagePurchase::load(c, &workspace.company_id, now, "", true)
                            .await?
                            .enforce_source_history();
                        let eligible = included_source_entry(
                            c,
                            &reader,
                            input.post_id.as_str(),
                            &purchase,
                            SourcePermissions {
                                records: *records,
                                finance: *finance,
                            },
                        )
                        .await?;
                        roles.require_current(c, account, clock.now().get()).await?;
                        Ok(eligible)
                    })
                },
            )
            .await
    }
}

#[derive(Clone)]
pub(super) struct PageInput {
    pub(super) post_id: Option<String>,
    pub(super) tag: Option<String>,
    pub(super) skip_milestones: bool,
    pub(super) source_only: bool,
    pub(super) context: Option<String>,
}

impl<C: Clock + Send + Sync + 'static> SocialService<C> {
    pub(super) async fn page(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        input: PageInput,
    ) -> Result<SocialPageData, Error> {
        if input.source_only && input.post_id.is_none() {
            return Err(
                BusinessError::invalid("SOCIAL_THREAD_REQUIRED", "Choose a conversation.").into(),
            );
        }
        let direct_thread = input.post_id.is_some();
        let permission = if direct_thread {
            WorkPermissionRequirement::AnyOf(vec![
                "records.read".into(),
                "pms.read".into(),
                "finance.read".into(),
            ])
        } else {
            "records.read".into()
        };
        let module = (!direct_thread).then(|| "collaboration".into());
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
                    permission,
                    module,
                    destination: "feed".into(),
                    api: true,
                },
                super::CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        present_page(connection, current, company, clock.now().get(), input).await
                    })
                },
            )
            .await
    }
}

async fn present_page(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: CompanyId,
    now: i64,
    input: PageInput,
) -> Result<SocialPageData, Error> {
    let context = input.context.unwrap_or_else(|| {
        let selected = current.selection();
        let workspace = selected.workspace();
        digest(&json!([
            company.as_str(),
            workspace.branch_id.as_ref().map(|id| id.as_str()),
            workspace.department_id.as_ref().map(|id| id.as_str()),
            current.user_id().as_str(),
            selected.assignment().id.as_str(),
            selected.assignment().version,
            selected.revision(),
        ]))
    });
    let purchase =
        PagePurchase::load(connection, &company, now, &context, input.post_id.is_some()).await?;
    let name = display_name(connection, &company, current.user_id().as_str()).await;
    let ai_name =
        erpx_agent_server::public::providers::social_ai_display_name(connection, &company).await?;
    let scope = social_scope(current, &company, name, now, false)?;
    let mut records = SocialRecordsPort {
        actor: crate::records::records_actor(current)?,
        now,
    };
    let mut policy = PagePolicy {
        current,
        purchase,
        ai_name,
        reading_origin: false,
        direct_thread: input.post_id.is_some(),
        require_source_only: input.source_only,
        source_only: false,
    };
    let mut unit = PgSocialUnit::read_only(connection, scope.clone(), &mut records);
    let posts = match input.post_id.as_deref() {
        Some(post_id) => {
            unit.home_posts(SocialHomeSelection::Thread { post_id }, &mut policy)
                .await?
        }
        None => {
            unit.home_posts(
                SocialHomeSelection::Conversations {
                    tag: input.tag.as_deref(),
                },
                &mut policy,
            )
            .await?
        }
    };
    let milestones = if input.post_id.is_some() || input.skip_milestones {
        Vec::new()
    } else {
        unit.home_posts(
            SocialHomeSelection::Milestones {
                tag: input.tag.as_deref(),
            },
            &mut policy,
        )
        .await?
    };
    let post = input.post_id.and_then(|_| posts.first().cloned());
    let options = audience_options(
        connection,
        current,
        &scope,
        &policy.purchase,
        policy.source_only,
    )
    .await?;
    Ok(SocialPageData {
        posts,
        milestones,
        options,
        source_only: policy.source_only,
        moderate: !policy.source_only
            && current.has_permission("manage_erpx.access")
            && current.selection().assignment().scope_kind == WorkScopeKind::Holding,
        presentation: Some(SocialPresentationData {
            context,
            purchase: policy.purchase.composer(),
        }),
        // The Feed page requests skipDay. Records owns the separate Day surface.
        initial_day: None,
        post,
    })
}

async fn audience_options(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    scope: &SocialScope,
    purchase: &PagePurchase,
    source_only: bool,
) -> Result<SocialAudienceOptionsData, Error> {
    let mut data = SocialAudienceOptionsData {
        branches: Vec::new(),
        audiences: Vec::new(),
        projects: Vec::new(),
    };
    if source_only {
        return Ok(data);
    }
    let kind = current.selection().assignment().scope_kind;
    let branches =
        social_audience_branches(connection, &scope.company_id, scope.branch_id.as_deref()).await?;
    let within = match kind {
        WorkScopeKind::Holding => {
            data.audiences
                .push(option("company", "company", "Everyone in the company"));
            ""
        }
        WorkScopeKind::Branch => " · in your branch",
        WorkScopeKind::Department => " · in your department",
    };
    if kind == WorkScopeKind::Department {
        if let Some(id) = scope.department_id.as_deref() {
            let label = social_department_name(connection, &scope.company_id, id)
                .await?
                .unwrap_or_else(|| "Your department".to_owned());
            data.audiences.push(option(
                format!("department:{id}"),
                "department",
                format!("Department · {label}"),
            ));
        }
    } else {
        data.audiences.extend(
            branches
                .iter()
                .filter(|(id, _)| {
                    kind == WorkScopeKind::Holding
                        || scope.branch_id.as_deref() == Some(id.as_str())
                })
                .map(|(id, name)| {
                    option(format!("branch:{id}"), "branch", format!("Branch · {name}"))
                }),
        );
    }
    data.branches = branches
        .into_iter()
        .map(|(id, display_name)| json!({"id": id, "display_name": display_name}))
        .collect();
    data.audiences.push(option(
        "participants",
        "participants",
        format!("Selected people{within}"),
    ));
    for (id, name) in social_audience_teams(connection, scope).await? {
        data.audiences.push(option(
            format!("team:{id}"),
            "team",
            format!("Team · {name}{within}"),
        ));
    }
    if !purchase.projects
        || purchase.project_granted(SourcePermissions::from(current), CapabilityPurpose::History)
    {
        for project in social_project_audiences(
            connection,
            scope.company_id.as_str(),
            scope.user_id.as_str(),
        )
        .await?
        {
            data.audiences.push(option(
                format!("project:{}", project.id),
                "project",
                format!("Project · {}{within}", project.title),
            ));
            data.projects
                .push(json!({"id": project.id, "title": project.title}));
        }
    }
    Ok(data)
}

fn option(value: impl AsRef<str>, kind: &str, label: impl AsRef<str>) -> Value {
    json!({"value": value.as_ref(), "kind": kind, "label": label.as_ref()})
}

fn digest(input: &Value) -> String {
    format!("{:x}", Sha256::digest(input.to_string().as_bytes()))
}

#[derive(Clone)]
struct PagePurchase {
    work: bool,
    projects: bool,
    pms: bool,
    release: bool,
    revision: String,
    access: BTreeMap<String, PurchasedAccess>,
}

fn enforcement(key: &str) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var(key).as_deref() {
        Ok("shadow") => PackageEnforcementMode::Shadow,
        Ok("enforced") => PackageEnforcementMode::Enforced,
        Ok("disabled") | Err(std::env::VarError::NotPresent) => PackageEnforcementMode::Disabled,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

impl PagePurchase {
    async fn load(
        connection: &mut PgConnection,
        company: &CompanyId,
        now: i64,
        context: &str,
        inspect_thread: bool,
    ) -> Result<Self, Error> {
        use PackageEnforcementMode::{Disabled, Enforced};
        let work = enforcement("ERPX_APPS_PACKAGE_ENFORCEMENT")?;
        let projects = enforcement("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?;
        let pms = enforcement("ERPX_PMS_PACKAGE_ENFORCEMENT")?;
        let mut page = Self {
            work: work == Enforced,
            projects: projects == Enforced,
            pms: pms == Enforced,
            // This native read lives on the private development and OASIS adapters.
            // If run with production policy, an unbound release fails closed.
            release: std::env::var("NODE_ENV").ok().as_deref() != Some("production"),
            revision: String::new(),
            access: BTreeMap::new(),
        };
        if inspect_thread || [work, projects, pms].iter().any(|mode| *mode != Disabled) {
            let catalogue = current_package_catalogue()?;
            let facts = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
                .facts()
                .await
                .map_err(business)?;
            let codes = [
                "work.social",
                "work.actions",
                "work.advanced-routines",
                "projects.wbs",
                "projects.tasks",
                "projects.handover",
                "pms.reservations",
                "pms.front-desk",
                "pms.rooms",
                "pms.housekeeping",
                "pms.guest-accounts",
                "pms.night-audit",
                "finance.hotel-posting",
                "finance.accounting",
            ]
            .map(str::to_owned);
            page.access = purchased_accesses(
                &catalogue,
                &facts,
                company.as_str(),
                &codes,
                Enforced,
                TimestampMillis::new(now),
            )?;
            page.revision = digest(&json!([page.access["work.social"].revision, context]));
        }
        Ok(page)
    }

    fn enforce_source_history(&self) -> Self {
        Self {
            work: true,
            projects: true,
            pms: true,
            ..self.clone()
        }
    }

    fn allows(&self, capability: &str, purpose: CapabilityPurpose) -> bool {
        self.access
            .get(capability)
            .is_some_and(|access| match purpose {
                CapabilityPurpose::NewWork => access.new_work,
                CapabilityPurpose::SettleExisting => access.settle_existing,
                CapabilityPurpose::History => access.history,
            })
    }

    fn project_granted(&self, permissions: SourcePermissions, purpose: CapabilityPurpose) -> bool {
        self.release && permissions.records && self.allows("projects.wbs", purpose)
    }

    fn pms_granted(
        &self,
        permissions: SourcePermissions,
        source: &PmsSocialSource,
        purpose: CapabilityPurpose,
    ) -> bool {
        self.release
            && (source
                .capability()
                .is_some_and(|code| self.allows(code, purpose))
                || purpose == CapabilityPurpose::History
                    && matches!(source.kind.as_str(), "guest_account" | "transfer")
                    && permissions.finance
                    && (self.allows("finance.hotel-posting", purpose)
                        || self.allows("finance.accounting", purpose)))
    }

    fn composer(&self) -> Option<Value> {
        use CapabilityPurpose::{History, NewWork, SettleExisting};
        self.work.then(|| {
            json!({
                "newWork": self.release && self.allows("work.social", NewWork),
                "settleExisting": self.release && self.allows("work.social", SettleExisting),
                "history": self.release && self.allows("work.social", History),
                "revision": self.revision,
            })
        })
    }
}

enum LinkedSource {
    Project {
        id: String,
        exists: bool,
        handover_reader: bool,
    },
    Task(Option<SocialTaskSource>),
    Pms(Box<PmsSocialSource>),
}

impl LinkedSource {
    fn included(&self) -> bool {
        match self {
            Self::Project { exists, .. } => *exists,
            Self::Pms(..) => true,
            Self::Task(task) => task.as_ref().is_some_and(|task| task.project_id.is_some()),
        }
    }

    fn exists(&self) -> bool {
        match self {
            Self::Task(task) => task.is_some(),
            _ => self.included(),
        }
    }
}

#[derive(Clone, Copy)]
struct SourcePermissions {
    records: bool,
    finance: bool,
}

impl From<&AuthorizedWorkContext> for SourcePermissions {
    fn from(current: &AuthorizedWorkContext) -> Self {
        Self {
            records: current.has_permission("records.read"),
            finance: current.has_permission("finance.read"),
        }
    }
}

struct PagePolicy<'a> {
    current: &'a AuthorizedWorkContext,
    purchase: PagePurchase,
    ai_name: String,
    reading_origin: bool,
    direct_thread: bool,
    require_source_only: bool,
    source_only: bool,
}

async fn read_sources(
    connection: &mut PgConnection,
    scope: &SocialScope,
    candidate: &SocialHomeCandidate,
) -> Result<Option<Vec<LinkedSource>>, Error> {
    let company = scope.company_id.as_str();
    let user = scope.user_id.as_str();
    let pms_ids = candidate
        .sources
        .iter()
        .filter(|source| source.kind == "pms_record")
        .map(|source| source.id.clone())
        .collect::<Vec<_>>();
    if !pms_social_conversation_readable(
        connection,
        company,
        user,
        &pms_ids,
        candidate.branch_id.as_deref(),
        candidate.department_id.as_deref(),
    )
    .await?
    {
        return Ok(None);
    }
    let mut result = Vec::with_capacity(candidate.sources.len());
    for source in &candidate.sources {
        result.push(match source.kind.as_str() {
            "staff_project" => LinkedSource::Project {
                id: source.id.clone(),
                exists: staff_project(connection, company, &source.id)
                    .await?
                    .is_some(),
                handover_reader: social_project_reference(
                    connection,
                    company,
                    user,
                    &source.id,
                    SocialProjectAccess::Handover,
                )
                .await?
                .is_some(),
            },
            "staff_task" => LinkedSource::Task(
                read_social_task_source(connection, &scope.company_id, &source.id, user, scope.now)
                    .await?,
            ),
            "pms_record" => {
                let Some(hotel) =
                    pms_social_source_for_company(connection, &source.id, company).await?
                else {
                    return Ok(None);
                };
                LinkedSource::Pms(Box::new(hotel))
            }
            _ => return Ok(None),
        });
    }
    if candidate.purpose == "handover"
        && result.iter().any(|source| match source {
            LinkedSource::Project {
                handover_reader, ..
            } => !handover_reader,
            LinkedSource::Task(task) => task.as_ref().is_none_or(|task| !task.handover_participant),
            LinkedSource::Pms(_) => false,
        })
    {
        return Ok(None);
    }
    Ok(Some(result))
}

fn admitted(
    permissions: SourcePermissions,
    purchase: &PagePurchase,
    candidate: &SocialHomeCandidate,
    project_audience: bool,
    sources: &[LinkedSource],
    purpose: CapabilityPurpose,
    card: bool,
) -> bool {
    if purchase.projects {
        if candidate.audience_kind.as_deref() == Some("project")
            && (!project_audience || !purchase.project_granted(permissions, purpose))
        {
            return false;
        }
        if sources.iter().any(|source| {
            let reader = match source {
                LinkedSource::Project {
                    exists: true,
                    handover_reader,
                    ..
                } => *handover_reader,
                LinkedSource::Task(Some(task)) if task.project_id.is_some() => {
                    task.handover_participant && purchase.allows("projects.tasks", purpose)
                }
                _ => return false,
            };
            !reader
                || !purchase.project_granted(permissions, purpose)
                || card
                    && purchase.work
                    && candidate.operational_handover
                    && !purchase.allows("projects.handover", purpose)
        }) {
            return false;
        }
    }
    if purchase.pms && sources.iter().any(|source| {
            matches!(source, LinkedSource::Pms(hotel) if !purchase.pms_granted(permissions, hotel, purpose))
        }) {
            return false;
        }
    if !purchase.work {
        return true;
    }
    if !purchase.release {
        return false;
    }
    if candidate.operational_handover {
        return sources.iter().all(|source| {
            let LinkedSource::Task(Some(task)) = source else {
                return true;
            };
            task.project_id.is_some()
                || task.preview_participant
                    && purchase.allows("work.actions", purpose)
                    && (task.template_id.is_none()
                        || purchase.allows("work.advanced-routines", purpose))
        });
    }
    let native = candidate.kind != "system"
        && (sources.is_empty() || sources.iter().any(|source| !source.included()));
    purchase.allows("work.social", purpose) || !native && sources.iter().all(LinkedSource::exists)
}

async fn included_source_entry(
    c: &mut PgConnection,
    scope: &SocialScope,
    post_id: &str,
    purchase: &PagePurchase,
    permissions: SourcePermissions,
) -> Result<bool, Error> {
    let Some(candidate) = read_social_thread_candidate(c, scope, post_id).await? else {
        return Ok(false);
    };
    if candidate.kind == "system" {
        return Ok(false);
    }
    let Some(sources) = read_sources(c, scope, &candidate).await? else {
        return Ok(false);
    };
    if !sources.iter().any(LinkedSource::included) {
        return Ok(false);
    }
    let project_audience = match (
        candidate.audience_kind.as_deref(),
        candidate.audience_id.as_deref(),
    ) {
        (Some("project"), Some(id)) => social_project_reference(
            c,
            scope.company_id.as_str(),
            scope.user_id.as_str(),
            id,
            SocialProjectAccess::AudienceOrPreview,
        )
        .await?
        .is_some(),
        _ => false,
    };
    Ok(admitted(
        permissions,
        purchase,
        &candidate,
        project_audience,
        &sources,
        CapabilityPurpose::History,
        false,
    ))
}

pub(super) fn legacy_command_actor(current: &AuthorizedWorkContext) -> CommandActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope_field = |node: Option<&RecordId>| {
        node.map(|node| CommandField::Value(node.as_str().to_owned()))
            .unwrap_or(CommandField::Null)
    };
    CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: scope_field(workspace.branch_id.as_ref()),
        department_id: scope_field(workspace.department_id.as_ref()),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Omitted,
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }.into(),
        assignment_scope_node_id: assignment.scope_node_id.as_ref().map(|node| node.as_str().to_owned()),
    }
}

fn legacy_draft_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn legacy_ordered_object(
    value: &CommandJson,
    fields: &[&str],
) -> Result<CommandJson, BusinessError> {
    if value.object_keys()?.is_none() {
        return Err(legacy_draft_conflict());
    }
    let mut properties = Vec::new();
    for field in fields {
        if let Some(value) = value.property(field)? {
            properties.push(format!("\"{field}\":{}", value.as_str()));
        }
    }
    CommandJson::parse(&format!("{{{}}}", properties.join(",")))
}

fn legacy_ordered_array(
    value: &CommandJson,
    fields: &[&str],
) -> Result<CommandJson, BusinessError> {
    let items = value.array_elements()?.ok_or_else(legacy_draft_conflict)?;
    let mut normalized = Vec::with_capacity(items.len());
    for item in items {
        normalized.push(legacy_ordered_object(&item, fields)?.as_str().to_owned());
    }
    CommandJson::parse(&format!("[{}]", normalized.join(",")))
}

/// Reconstruct the ordered, parsed legacy DTO, skipping unknown keys.
/// Rich content was z.unknown(), so preserve every nested property in JS order.
fn legacy_draft_save_input(source: &str) -> Result<CommandJson, BusinessError> {
    let raw = CommandJson::parse(source)?;
    let mut properties = Vec::new();
    for field in [
        "body", "content", "richContent", "mentions", "audience",
        "sources", "branchId", "purpose", "expectedVersion",
    ] {
        let value = match raw.property(field)? {
            None if field == "expectedVersion" => CommandJson::parse("1")?,
            None => continue,
            Some(value) => match field {
                "content" => {
                    let blocks = value.array_elements()?.ok_or_else(legacy_draft_conflict)?;
                    let mut normalized = Vec::with_capacity(blocks.len());
                    for block in blocks {
                        let fields: &[&str] = match block.property("type")?.as_ref().map(CommandJson::as_str) {
                            Some("\"text\"") => &["type", "text"],
                            Some("\"image\"") => &["type", "slotId", "attachmentId", "name", "alt", "width"],
                            _ => return Err(legacy_draft_conflict()),
                        };
                        normalized.push(legacy_ordered_object(&block, fields)?.as_str().to_owned());
                    }
                    CommandJson::parse(&format!("[{}]", normalized.join(",")))?
                }
                "mentions" => legacy_ordered_array(&value, &["kind", "targetId", "label", "start", "end"])?,
                "sources" => legacy_ordered_array(&value, &["kind", "id", "version"])?,
                "audience" if value.as_str() != "null" => {
                    let fields: &[&str] = match value.property("kind")?.as_ref().map(CommandJson::as_str) {
                        Some("\"company\"") => &["kind"],
                        Some("\"participants\"") => &["kind", "userIds"],
                        _ => &["kind", "id"],
                    };
                    legacy_ordered_object(&value, fields)?
                }
                _ => value,
            },
        };
        properties.push(format!("\"{field}\":{}", value.as_str()));
    }
    CommandJson::parse(&format!("{{{}}}", properties.join(",")))
}

pub(super) async fn replay_legacy_draft_save(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    change: &Change,
    key: &CommandKey,
    source: Option<&str>,
) -> Result<Option<Receipt>, Error> {
    let Change::SavePostDraft { id, .. } = change else {
        return Ok(None);
    };
    const SAVE: &str = "social.draft.save";
    let id = id.clone().unwrap_or_else(|| format!("post-draft-{}", key.as_str()));
    let company = current.selection().workspace().company_id.as_str();
    let receipt: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT receipt.request_hash,
                CASE WHEN jsonb_typeof(receipt.result_json::jsonb->'version')='number'
                  THEN (receipt.result_json::jsonb->>'version')::bigint END
         FROM command_receipts receipt
         WHERE receipt.command_id=$1 AND receipt.operation='social.draft.save'
           AND receipt.actor_id=$2 AND receipt.record_id=$3
           AND receipt.authority_json::jsonb->>'companyId'=$4
           AND receipt.result_json::jsonb->>'id'=$3
           AND NOT (receipt.result_json::jsonb ? 'status')",
    )
    .bind(key.as_str())
    .bind(current.user_id().as_str())
    .bind(&id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((hash, Some(version))) = receipt else {
        return Ok(None);
    };
    let input = legacy_draft_save_input(source.ok_or_else(legacy_draft_conflict)?)
        .map_err(|_| legacy_draft_conflict())?;
    if version < 1 || hash != command_fingerprint(&legacy_command_actor(current), SAVE, &id, &input)? {
        return Err(legacy_draft_conflict().into());
    }
    let current_draft: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM social_post_drafts
         WHERE id=$1 AND company_id=$2 AND author_id=$3 AND version >= $4
           AND published_post_id IS NULL AND cancelled_at IS NULL
           AND comment_parent_post_id IS NULL AND published_comment_id IS NULL
           AND edit_post_id IS NULL AND edit_post_version IS NULL AND edit_saved_version IS NULL)",
    )
    .bind(&id)
    .bind(company)
    .bind(current.user_id().as_str())
    .bind(version)
    .fetch_one(&mut *connection)
    .await?;
    if !current_draft {
        return Err(BusinessError::new(FailureKind::NotFound, "DRAFT_NOT_FOUND", "Draft unavailable.").into());
    }
    Ok(Some(Receipt { id, version, status: "draft" }))
}

/// Convert an original TypeScript publish into the native response without
/// issuing any second write, receipt, audit event, or outbox event.
pub(super) async fn replay_legacy_draft_publish(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
    change: &Change,
    key: &CommandKey,
) -> Result<Option<Receipt>, Error> {
    let Change::PublishDraft { id, version } = change else {
        return Ok(None);
    };
    const LEGACY_PUBLISH: &str = "social.post.publish";
    let selected = current.selection();
    let workspace = selected.workspace();
    let post_id = format!("post-{id}");
    let original: bool = sqlx::query_scalar(
        "SELECT EXISTS(
             SELECT 1
             FROM social_post_drafts draft
             JOIN social_posts post ON post.id=draft.published_post_id AND post.company_id=draft.company_id
             JOIN command_receipts receipt ON receipt.record_id=post.id AND receipt.actor_id=draft.author_id
             WHERE draft.id=$1 AND draft.company_id=$2 AND draft.author_id=$3 AND post.id=$4
               AND post.author_id=draft.author_id AND post.state='published'
               AND draft.cancelled_at IS NULL AND draft.comment_parent_post_id IS NULL AND draft.edit_post_id IS NULL
               AND receipt.operation='social.post.publish'
               AND receipt.authority_json::jsonb->>'companyId'=draft.company_id
               AND receipt.result_json::jsonb->>'id'=post.id
               AND receipt.result_json::jsonb->'version'='1'::jsonb
         )",
    )
    .bind(id)
    .bind(workspace.company_id.as_str())
    .bind(current.user_id().as_str())
    .bind(&post_id)
    .fetch_one(&mut *connection)
    .await?;
    if !original {
        return Ok(None);
    }
    let collision: Option<(String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT operation,actor_id,record_id,request_hash,authority_json::jsonb->>'companyId'
         FROM command_receipts WHERE command_id=$1",
    )
    .bind(key.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    if let Some((operation, actor, record, hash, company)) = collision {
        #[derive(serde::Serialize)]
        struct PublishInput<'a> {
            id: &'a str,
            version: i64,
        }
        let input = CommandJson::from_serializable(&PublishInput { id, version: *version })?;
        if operation != LEGACY_PUBLISH
            || actor != current.user_id().as_str()
            || record != post_id
            || company.as_deref() != Some(workspace.company_id.as_str())
            || hash != command_fingerprint(&legacy_command_actor(current), LEGACY_PUBLISH, &post_id, &input)?
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            ).into());
        }
    }
    if !InboxSocialPosts::new(current, now)?.check(connection, &post_id).await? {
        return Err(erpx_collaboration_server::public::social::post_not_found().into());
    }
    Ok(Some(Receipt { id: post_id, version: 1, status: "published" }))
}

type StoredSocialDraft =
    (String, Option<String>, Option<String>, Option<String>);

pub(super) async fn require_draft_purchase(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    scope: &SocialScope,
    change: &Change,
    key: &CommandKey,
) -> Result<(), Error> {
    if let Change::PublishHandoverPost { sources, .. } = change {
        // Mirror the TS handover purchase unit: new-work admission for a
        // first publish, history admission for an exact replay receipt.
        let purchase = PagePurchase::load(connection, &scope.company_id, scope.now, "", false).await?;
        if !(purchase.work || purchase.projects || purchase.pms) {
            return Ok(());
        }
        let receipt: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3)",
        )
        .bind(key.as_str())
        .bind("social.handover.publish")
        .bind(scope.user_id.as_str())
        .fetch_one(&mut *connection)
        .await?;
        let purpose = if receipt {
            CapabilityPurpose::History
        } else {
            CapabilityPurpose::NewWork
        };
        let candidate = SocialHomeCandidate {
            id: format!("post-post-draft-{}", key.as_str()),
            kind: "post".into(),
            version: 0,
            author_id: scope.user_id.as_str().into(),
            purpose: "handover".into(),
            audience_kind: None,
            audience_id: None,
            branch_id: scope.branch_id.clone(),
            department_id: scope.department_id.clone(),
            linked_module: None,
            linked_record_id: None,
            sources: sources
                .iter()
                .map(|source| PostSource { kind: source.kind.clone(), id: source.id.clone() })
                .collect(),
            task_origin: None,
            operational_handover: true,
        };
        let Some(linked) = read_sources(connection, scope, &candidate).await? else {
            return Err(draft_purchase_denied().into());
        };
        if !admitted(SourcePermissions::from(current), &purchase, &candidate, false, &linked, purpose, false) {
            return Err(draft_purchase_denied().into());
        }
        return Ok(());
    }
    let (id, new_sources, new_audience, operation, publishing) = match change {
        Change::SavePostDraft { id, sources_json, audience_kind, audience_id, .. } => (
            id.as_deref(),
            Some(sources_json.as_str()),
            (audience_kind.as_deref() == Some("project")).then_some(audience_id.as_deref()).flatten(),
            "social.draft.save",
            false,
        ),
        Change::PublishDraft { id, .. } => (Some(id.as_str()), None, None, "social.draft.publish", true),
        _ => return Ok(()),
    };
    let purchase = PagePurchase::load(connection, &scope.company_id, scope.now, "", false).await?;
    if !(purchase.work || purchase.projects || purchase.pms) {
        return Ok(());
    }

    let stored: Option<StoredSocialDraft> = sqlx::query_as(
        "SELECT sources_json, audience_kind, audience_id, published_post_id
         FROM social_post_drafts WHERE id=$1 AND company_id=$2 AND author_id=$3",
    )
    .bind(id)
    .bind(scope.company_id.as_str())
    .bind(scope.user_id.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    if id.is_some() && stored.is_none() {
        // The Social owner settles missing/foreign drafts without revealing any purchase facts.
        return Ok(());
    }
    let published = stored.as_ref().and_then(|row| row.3.as_deref()).filter(|_| publishing);
    let receipt: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3)",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(scope.user_id.as_str())
    .fetch_one(&mut *connection)
    .await?;
    let purpose = if receipt || published.is_some() {
        CapabilityPurpose::History
    } else {
        CapabilityPurpose::NewWork
    };
    let mut sources = Vec::new();
    for image in stored.as_ref().map(|row| row.0.as_str()).into_iter().chain(new_sources) {
        let parsed: Vec<_> = serde_json::from_str(image).map_err(|_| draft_purchase_denied())?;
        for source in parsed {
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    if let Some(post) = published {
        let Some(post) = read_social_thread_candidate(connection, scope, post).await? else {
            return Err(draft_purchase_denied().into());
        };
        for source in post.sources {
            if !sources.contains(&source) {
                sources.push(source);
            }
        }
    }
    let project_id = if publishing {
        stored.as_ref().and_then(|row| {
            if row.1.as_deref() == Some("project") { row.2.as_deref() } else { None }
        })
    } else {
        new_audience
    };
    let project = if let Some(id) = project_id {
        social_project_reference(
            connection, scope.company_id.as_str(), scope.user_id.as_str(), id,
            SocialProjectAccess::AudienceOrPreview,
        ).await?.is_some()
    } else {
        false
    };
    if project_id.is_some() && !project {
        return Err(draft_purchase_denied().into());
    }
    let candidate = SocialHomeCandidate {
        id: id.unwrap_or_default().into(),
        kind: "draft".into(),
        version: 0,
        author_id: scope.user_id.as_str().into(),
        purpose: "update".into(),
        audience_kind: project_id.map(|_| "project".into()),
        audience_id: project_id.map(str::to_owned),
        branch_id: scope.branch_id.clone(),
        department_id: scope.department_id.clone(),
        linked_module: None,
        linked_record_id: None,
        sources,
        task_origin: None,
        operational_handover: false,
    };
    let Some(sources) = read_sources(connection, scope, &candidate).await? else {
        return Err(draft_purchase_denied().into());
    };
    if !admitted(SourcePermissions::from(current), &purchase, &candidate, project, &sources, purpose, false) {
        return Err(draft_purchase_denied().into());
    }
    Ok(())
}

fn draft_purchase_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "The current purchase or linked source does not allow this Social draft.",
    )
}

/// Inbox only consumes the protected post identity, never its body or files.
pub(super) struct InboxSocialPosts {
    scope: SocialScope,
    permissions: SourcePermissions,
    purchase: tokio::sync::OnceCell<PagePurchase>,
}

impl InboxSocialPosts {
    pub(super) fn new(current: &AuthorizedWorkContext, now: i64) -> Result<Self, BusinessError> {
        let company = &current.selection().workspace().company_id;
        Ok(Self {
            scope: social_scope(current, company, current.user_id().as_str().to_owned(), now, false)?,
            permissions: SourcePermissions::from(current),
            purchase: tokio::sync::OnceCell::new(),
        })
    }

    async fn check(&self, connection: &mut PgConnection, post_id: &str) -> Result<bool, Error> {
        let scope = &self.scope;
        let Some(candidate) = read_social_thread_candidate(connection, scope, post_id).await? else {
            return Ok(false);
        };
        let project = if candidate.audience_kind.as_deref() == Some("project") {
            let Some(id) = candidate.audience_id.as_deref() else {
                return Ok(false);
            };
            if social_project_reference(
                connection,
                scope.company_id.as_str(),
                scope.user_id.as_str(),
                id,
                SocialProjectAccess::AudienceOrPreview,
            )
            .await?
            .is_none()
            {
                return Ok(false);
            }
            true
        } else {
            false
        };
        let Some(sources) = read_sources(connection, scope, &candidate).await? else {
            return Ok(false);
        };
        let purchase = self.purchase
            .get_or_try_init(|| PagePurchase::load(connection, &scope.company_id, scope.now, "", false))
            .await?;
        Ok(admitted(
            self.permissions,
            purchase,
            &candidate,
            project,
            &sources,
            CapabilityPurpose::History,
            false,
        ))
    }
}

impl InboxPostPolicy for InboxSocialPosts {
    fn visible<'a>(&'a self, connection: &'a mut PgConnection, post_id: &'a str) -> InboxPostFuture<'a> {
        Box::pin(async move {
            self.check(connection, post_id).await.map_err(|error| match error {
                Error::Business(error) => error,
                Error::Persistence(_) => super::unavailable(),
            })
        })
    }
}

impl PagePolicy<'_> {
    async fn task_visible(
        &mut self,
        connection: &mut PgConnection,
        scope: &SocialScope,
        current_post: &str,
        task: &SocialTaskSource,
    ) -> Result<bool, Error> {
        let purchase = &self.purchase;
        let history = CapabilityPurpose::History;
        if !task.preview_participant
            || task.project_id.is_some()
                && purchase.projects
                && (!purchase.project_granted(SourcePermissions::from(self.current), history)
                    || !purchase.allows("projects.tasks", history))
            || task.project_id.is_none()
                && purchase.work
                && (!purchase.release
                    || !purchase.allows("work.actions", history)
                    || task.template_id.is_some()
                        && !purchase.allows("work.advanced-routines", history))
        {
            return Ok(false);
        }
        let Some(origin) = task.origin_post_id.as_deref() else {
            return Ok(true);
        };
        if origin == current_post {
            return Ok(true);
        }
        let mut records = SocialRecordsPort {
            actor: crate::records::records_actor(self.current)?,
            now: scope.now,
        };
        let mut unit = PgSocialUnit::read_only(connection, scope.clone(), &mut records);
        self.reading_origin = true;
        let result = unit
            .home_posts(SocialHomeSelection::Thread { post_id: origin }, self)
            .await;
        self.reading_origin = false;
        match result {
            Ok(_) => Ok(true),
            Err(Error::Business(error)) if error.kind == FailureKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn preview(
        &mut self,
        connection: &mut PgConnection,
        scope: &SocialScope,
        candidate: &SocialHomeCandidate,
        source: &LinkedSource,
    ) -> Result<Value, Error> {
        let history = CapabilityPurpose::History;
        let (kind, visible) = match source {
            LinkedSource::Project { id, .. } => {
                let project = if !self.purchase.projects
                    || self
                        .purchase
                        .project_granted(SourcePermissions::from(self.current), history)
                {
                    social_project_reference(
                        connection,
                        scope.company_id.as_str(),
                        scope.user_id.as_str(),
                        id,
                        SocialProjectAccess::AudienceOrPreview,
                    )
                    .await?
                } else {
                    None
                };
                (
                    "staff_project",
                    project.map(|project| {
                        work_link(
                            "staff_project",
                            "projects",
                            "Project",
                            project.id,
                            project.title,
                            project.version,
                        )
                    }),
                )
            }
            LinkedSource::Task(task) => {
                let link = match task {
                    Some(task)
                        if self
                            .task_visible(connection, scope, &candidate.id, task)
                            .await? =>
                    {
                        Some(work_link(
                            "staff_task",
                            "staff-tasks",
                            "Task",
                            task.id.clone(),
                            task.title.clone(),
                            task.version,
                        ))
                    }
                    _ => None,
                };
                ("staff_task", link)
            }
            LinkedSource::Pms(hotel) => {
                let visible = self.current.has_permission("pms.read")
                    && scope.department_id.is_none()
                    && scope
                        .branch_id
                        .as_ref()
                        .is_none_or(|branch| branch == &hotel.branch_id)
                    && (!self.purchase.pms
                        || self.purchase.release
                            && self.purchase.allows("pms.front-desk", history))
                    && pms_social_source_readable(
                        connection,
                        scope.company_id.as_str(),
                        &hotel.id,
                        scope.user_id.as_str(),
                        Some(scope.assignment_id.as_str()),
                    )
                    .await?;
                let link = if visible { hotel.link() } else { None };
                ("pms_record", link.map(|link| json!({
                    "kind": "pms_record", "available": true, "id": hotel.id, "section": link.section,
                    "sourceKind": link.source_kind, "version": link.version, "label": link.label,
                    "href": link.href, "title": link.title,
                })))
            }
        };
        Ok(visible.unwrap_or_else(|| json!({"kind": kind, "available": false})))
    }
}

fn work_link(
    kind: &str,
    path: &str,
    label: &str,
    id: String,
    title: String,
    version: i64,
) -> Value {
    let href = format!("/{path}/{}", encode_uri_component(&id));
    json!({"kind":kind, "available":true, "id":id,"title":title,
        "sourceKind":kind,"version":version,"label":label,"href":href})
}

fn files_independent() -> bool {
    !matches!(
        std::env::var("ERPX_FILES_DATABASE_URL"),
        Err(std::env::VarError::NotPresent)
    )
}

fn image_scope<'a>(
    company: &'a str,
    post_id: &'a str,
    drafts: &'a [String],
) -> Option<erpx_files_server::public::social_draft_uploads::SocialHomeImageScope<'a>> {
    if company.is_empty()
        || post_id.is_empty()
        || drafts.is_empty()
        || drafts.iter().any(|id| id.is_empty())
    {
        return None;
    }
    Some(erpx_files_server::public::social_draft_uploads::SocialHomeImageScope {
        company_id: company,
        post_id,
        published: true,
        draft_ids: drafts,
    })
}

async fn home_files(
    connection: &mut PgConnection,
    scope: &SocialScope,
    candidate: &SocialHomeCandidate,
) -> Result<Vec<erpx_files_server::public::social_draft_uploads::SocialHomeImage>, Error> {
    use erpx_files_server::public::social_draft_uploads::{
        read_social_home_images, read_social_home_images_independent,
    };
    let company = scope.company_id.as_str();
    if !files_independent() {
        return Ok(read_social_home_images(connection, company, &candidate.id).await?);
    }
    let drafts: Vec<String> = sqlx::query_scalar(
        "SELECT d.id FROM social_posts p \
         JOIN social_post_drafts d ON d.company_id=p.company_id \
           AND (d.published_post_id=p.id OR (d.edit_post_id=p.id AND d.edit_saved_version IS NOT NULL)) \
         WHERE p.id=$1 AND p.company_id=$2 AND p.state='published' ORDER BY d.id",
    )
    .bind(&candidate.id)
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    let Some(scope) = image_scope(company, &candidate.id, &drafts) else {
        return Ok(Vec::new());
    };
    Ok(read_social_home_images_independent(connection, &scope).await?)
}

#[cfg(test)]
mod tests {
    use super::image_scope;

    #[test]
    fn image_scope_requires_tenant_post_and_drafts() {
        let drafts = ["draft-a".to_owned()];
        assert!(image_scope("company-a", "post-a", &drafts).is_some());
        assert!(image_scope("", "post-a", &drafts).is_none());
        assert!(image_scope("company-a", "", &drafts).is_none());
        assert!(image_scope("company-a", "post-a", &[]).is_none());
        assert!(image_scope("company-a", "post-a", &["".to_owned()]).is_none());
    }
}

impl SocialHomePolicy for PagePolicy<'_> {
    fn present<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        scope: &'a SocialScope,
        candidate: &'a SocialHomeCandidate,
    ) -> SocialHomePolicyFuture<'a> {
        Box::pin(async move {
            use CapabilityPurpose::{History, NewWork, SettleExisting};
            let company = scope.company_id.as_str();
            let user = scope.user_id.as_str();
            let project: Option<SocialProjectReference> = match (
                candidate.audience_kind.as_deref(),
                candidate.audience_id.as_deref(),
            ) {
                (Some("project"), Some(id)) => {
                    let Some(project) = social_project_reference(
                        connection,
                        company,
                        user,
                        id,
                        SocialProjectAccess::AudienceOrPreview,
                    )
                    .await?
                    else {
                        return Ok(None);
                    };
                    Some(project)
                }
                _ => None,
            };
            let Some(sources) = read_sources(connection, scope, candidate).await? else {
                return Ok(None);
            };
            // Classify the exact selected thread before loading its text or comments.
            // Linked body access and purchase remain tied to this Company and assignment.
            if self.direct_thread && !self.reading_origin {
                if candidate.kind != "system"
                    && !self.purchase.allows("work.social", History)
                    && sources.iter().any(LinkedSource::included)
                {
                    let source_purchase = self.purchase.enforce_source_history();
                    if admitted(
                        SourcePermissions::from(self.current),
                        &source_purchase,
                        candidate,
                        project.is_some(),
                        &sources,
                        History,
                        false,
                    ) {
                        self.purchase = source_purchase;
                        self.source_only = true;
                    }
                }
                let normal_read = self.current.has_permission("records.read")
                    && self
                        .current
                        .modules()
                        .iter()
                        .any(|module| module == "collaboration");
                if !self.source_only && (self.require_source_only || !normal_read) {
                    return Ok(None);
                }
            }
            if !admitted(
                SourcePermissions::from(self.current),
                &self.purchase,
                candidate,
                project.is_some(),
                &sources,
                History,
                false,
            ) {
                return Ok(None);
            }
            let mut additions = SocialHomeAdditions {
                ai_name: self.ai_name.clone(),
                project_audience_name: project.map(|item| item.title),
                linked_sources: Vec::new(),
                files: Vec::new(),
                task: None,
                tracking_state: None,
                purchase: None,
            };
            if self.reading_origin {
                return Ok(Some(additions));
            }
            if let Some(task_id) = candidate.task_origin.as_deref()
                && let Some(task) =
                    read_social_task_source(connection, &scope.company_id, task_id, user, scope.now)
                        .await?
            {
                if self
                    .task_visible(connection, scope, &candidate.id, &task)
                    .await?
                {
                    additions.task = Some(json!({"id":task.id, "state":task.state}));
                }
                if candidate.author_id == user {
                    additions.tracking_state = Some(task.state);
                }
            }
            for source in &sources {
                additions
                    .linked_sources
                    .push(self.preview(connection, scope, candidate, source).await?);
            }
            additions.files = home_files(connection, scope, candidate)
                .await?
                .into_iter()
                .map(|file| {
                    json!({
                        "post_id": file.post_id, "id": file.id, "original_name": file.original_name,
                        "media_type": file.media_type,
                    })
                })
                .collect();
            if self.purchase.work || self.purchase.projects || self.purchase.pms {
                let allow = |purpose| {
                    admitted(
                        SourcePermissions::from(self.current),
                        &self.purchase,
                        candidate,
                        candidate.audience_kind.as_deref() == Some("project"),
                        &sources,
                        purpose,
                        true,
                    )
                };
                let new_work = allow(NewWork);
                additions.purchase = Some(json!({
                    "newWork": new_work,
                    "settleExisting": allow(SettleExisting),
                    "history": allow(History),
                    "revision": self.purchase.revision,
                    "createTask": new_work && self.purchase.release
                        && (!self.purchase.work || self.purchase.allows("work.actions", NewWork)),
                }));
            }
            Ok(Some(additions))
        })
    }
}
