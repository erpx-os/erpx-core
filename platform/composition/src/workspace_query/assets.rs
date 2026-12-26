use super::*;
use crate::asset_http::{
    AssetReadClock, AssetReadSources, asset_purchase, require_register_history,
};
use crate::assets_read::AssetsActorResolver;
use crate::business_http::BusinessScopeSlugs;
use erpx_assets_server::public::asset_register::{Asset, AssetActor, AssetRegisterFilter};
use erpx_assets_server::public::native_asset_read::{asset_read_for_pool, AssetRead};
use erpx_assets_server::public::native_read_http::{NativeReadActorFuture, ValidatedActor};
use erpx_commercial_server::public::purchases::{CommercialCatalogue, PackageEnforcementMode};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{CompanyId, FailureKind, HoldingId, RecordId, UserId};
use std::time::{SystemTime, UNIX_EPOCH};

pub trait AssetsActorPort: Send + Sync {
    fn actor<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, AssetActor>;
}

pub const READ: &str = "records.read";

fn node_id(value: String) -> Result<RecordId, BusinessError> {
    RecordId::new(value).map_err(|_| invalid())
}

pub fn asset_actor_from_context(
    current: &AuthorizedWorkContext,
) -> Result<AssetActor, BusinessError> {
    let trusted = TrustedActor::from_context(current)?;
    current.require_permission(READ)?;
    if current.expires_at() <= 0 || !valid_id(current.user_id().as_str()) {
        return Err(invalid());
    }
    Ok(AssetActor {
        user_id: UserId::new(trusted.user_id.clone()).map_err(|_| invalid())?,
        company_id: CompanyId::new(trusted.company_id.clone()).map_err(|_| invalid())?,
        branch_id: trusted.branch_id.clone().map(node_id).transpose()?,
        department_id: trusted.department_id.clone().map(node_id).transpose()?,
        permissions: trusted.permissions.into_iter().collect(),
        modules: current.modules().to_vec(),
    })
}

pub struct PgAssetsActorPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    host: String,
    proof: DeviceProof,
    workspace: HoldingWorkspaceRequest,
    catalogue: Option<Arc<CommercialCatalogue>>,
    mode: PackageEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgAssetsActorPort {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        host: String,
        proof: DeviceProof,
        mut workspace: HoldingWorkspaceRequest,
        catalogue: Option<Arc<CommercialCatalogue>>,
        mode: PackageEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        if host.trim().is_empty() {
            return Err(invalid());
        }
        workspace.mutation = false;
        Ok(Self {
            authorizer,
            holding,
            host,
            proof,
            workspace,
            catalogue,
            mode,
            clock,
        })
    }
}

impl AssetsActorPort for PgAssetsActorPort {
    fn actor<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, AssetActor> {
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let host = self.host.clone();
        let proof = self.proof.clone();
        let workspace = self.workspace.clone();
        let company = workspace.company_id.clone();
        let expected_company = company.clone();
        let admitted_company = admitted.company_id.clone();
        let admitted_holding = admitted.holding_id.clone();
        let admitted_user = admitted.user_id.clone();
        let admitted_session = admitted.session_id.clone();
        let admitted_identity = admitted.identity_version;
        let admitted_assignment = admitted.assignment_id.clone();
        let admitted_assignment_version = admitted.assignment_version;
        let admitted_scope = admitted.assignment_scope;
        let admitted_scope_node = admitted.assignment_scope_node_id.clone();
        let admitted_branch = admitted.branch_id.clone();
        let admitted_department = admitted.department_id.clone();
        let admitted_roles = admitted.roles.clone();
        let prepared_at = admitted.prepared_at;
        let catalogue = self.catalogue.clone();
        let mode = self.mode;
        let clock = self.clock.clone();
        Box::pin(async move {
            if admitted_company != workspace.company_id.as_str()
                || admitted_holding != holding.as_str()
            {
                return Err(record_denied());
            }
            let fresh = authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || {
                        let mut selected = workspace;
                        selected.mutation = false;
                        if selected.company_id != expected_company {
                            return Err(invalid());
                        }
                        Ok(selected)
                    },
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::Exact(READ.to_owned()),
                        module: Some("assets".to_owned()),
                        destination: "assets".to_owned(),
                        api: true,
                    },
                    AssetReadSources(catalogue.is_some()),
                    move |connection, current| {
                        let holding = holding.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let admitted_holding = admitted_holding.clone();
                        let admitted_company = admitted_company.clone();
                        let admitted_user = admitted_user.clone();
                        let admitted_session = admitted_session.clone();
                        let admitted_assignment = admitted_assignment.clone();
                        let admitted_scope_node = admitted_scope_node.clone();
                        let admitted_branch = admitted_branch.clone();
                        let admitted_department = admitted_department.clone();
                        let admitted_roles = admitted_roles.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || holding.as_str() != admitted_holding.as_str()
                            {
                                return Err(PgTransactionError::Business(record_denied()));
                            }
                            let workspace = current.selection().workspace();
                            if workspace.company_id.as_str() != admitted_company.as_str() {
                                return Err(PgTransactionError::Business(record_denied()));
                            }
                            if current.expires_at() <= prepared_at {
                                return Err(PgTransactionError::Business(expired()));
                            }
                            let actor = asset_actor_from_context(current)
                                .map_err(PgTransactionError::Business)?;
                            let assignment = current.selection().assignment();
                            let scope_node = assignment
                                .scope_node_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned());
                            if current.user_id().as_str() != admitted_user.as_str()
                                || current.session_id().as_str() != admitted_session.as_str()
                                || current.identity_version() != admitted_identity
                                || assignment.id.as_str() != admitted_assignment.as_str()
                                || assignment.version != admitted_assignment_version
                                || assignment.scope_kind != admitted_scope
                                || scope_node != admitted_scope_node
                                || actor
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned())
                                    != admitted_branch
                                || actor
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned())
                                    != admitted_department
                                || admitted_roles.len() != 1
                                || admitted_roles
                                    .first()
                                    .is_none_or(|role| role != &assignment.role)
                            {
                                return Err(PgTransactionError::Business(record_denied()));
                            }
                            require_register_history(
                                connection,
                                &holding,
                                &workspace.company_id,
                                catalogue.as_deref(),
                                mode,
                                clock.now(),
                            )
                            .await?;
                            Ok(actor)
                        })
                    },
                )
                .await;
            match fresh {
                Ok(actor) => Ok(actor),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(owner_down()),
            }
        })
    }
}

pub struct AssetsOwnerQuery {
    read: Arc<dyn AssetRead>,
    authority: Arc<dyn AssetsActorPort>,
    holding_id: Option<String>,
    company_id: Option<String>,
}

const FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "code",
    "name",
    "category",
    "currency",
    "cost_minor",
    "acquired_date",
    "warranty_end",
    "finance_asset_id",
    "finance_asset_version",
    "condition",
    "lifecycle_status",
    "placement",
    "custodian_id",
    "custodian_name",
    "retirement_reason",
    "version",
    "created_by",
    "created_at",
    "updated_at",
    "can_review",
];

fn text(value: &Option<String>) -> Val {
    value.clone().map_or(Val::Null, Val::Text)
}

fn int(value: &Option<i64>) -> Val {
    value.map_or(Val::Null, Val::Int)
}

fn actor_ok(actor: &AssetActor, admitted: &Admitted) -> bool {
    actor.user_id.as_str() == admitted.user_id
        && actor.company_id.as_str() == admitted.company_id
        && actor
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned())
            == admitted.branch_id
        && actor
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned())
            == admitted.department_id
}

fn asset_ok(asset: &Asset, admitted: &Admitted) -> bool {
    if asset.company_id != admitted.company_id {
        return false;
    }
    if admitted.org_wide {
        return true;
    }
    if admitted
        .branch_id
        .as_deref()
        .is_some_and(|branch| branch != asset.branch_id)
    {
        return false;
    }
    if admitted
        .department_id
        .as_deref()
        .is_some_and(|department| Some(department) != asset.department_id.as_deref())
    {
        return false;
    }
    match admitted.assignment_scope {
        WorkScopeKind::Holding => false,
        WorkScopeKind::Branch => {
            admitted.assignment_scope_node_id.as_deref() == Some(asset.branch_id.as_str())
        }
        WorkScopeKind::Department => {
            admitted.assignment_scope_node_id.as_deref() == asset.department_id.as_deref()
        }
    }
}

fn asset_val(asset: &Asset, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(asset.id.clone()),
        "company_id" => Val::Text(asset.company_id.clone()),
        "branch_id" => Val::Text(asset.branch_id.clone()),
        "department_id" => text(&asset.department_id),
        "code" => Val::Text(asset.code.clone()),
        "name" => Val::Text(asset.name.clone()),
        "category" => Val::Text(asset.category.clone()),
        "currency" => Val::Text(asset.currency.clone()),
        "cost_minor" => Val::Int(asset.cost_minor),
        "acquired_date" => text(&asset.acquired_date),
        "warranty_end" => text(&asset.warranty_end),
        "finance_asset_id" => text(&asset.finance_asset_id),
        "finance_asset_version" => int(&asset.finance_asset_version),
        "condition" => Val::Text(asset.condition.clone()),
        "lifecycle_status" => Val::Text(asset.lifecycle_status.clone()),
        "placement" => text(&asset.placement),
        "custodian_id" => text(&asset.custodian_id),
        "custodian_name" => text(&asset.custodian_name),
        "retirement_reason" => text(&asset.retirement_reason),
        "version" => Val::Int(asset.version),
        "created_by" => Val::Text(asset.created_by.clone()),
        "created_at" => Val::Int(asset.created_at),
        "updated_at" => Val::Int(asset.updated_at),
        "can_review" => Val::Bool(asset.can_review),
        _ => return Err(field_denied()),
    })
}

fn text_field(field: &str) -> bool {
    matches!(
        field,
        "id"
            | "company_id"
            | "branch_id"
            | "department_id"
            | "code"
            | "name"
            | "category"
            | "currency"
            | "acquired_date"
            | "warranty_end"
            | "finance_asset_id"
            | "condition"
            | "lifecycle_status"
            | "placement"
            | "custodian_id"
            | "custodian_name"
            | "retirement_reason"
            | "created_by"
    )
}

fn int_field(field: &str) -> bool {
    matches!(
        field,
        "cost_minor" | "finance_asset_version" | "version" | "created_at" | "updated_at"
    )
}

fn kind_ok(field: &str, value: &Val) -> bool {
    match value {
        Val::Text(_) => text_field(field),
        Val::Int(_) => int_field(field),
        Val::Bool(_) => field == "can_review",
        Val::Null => matches!(
            field,
            "department_id"
                | "acquired_date"
                | "warranty_end"
                | "finance_asset_id"
                | "finance_asset_version"
                | "placement"
                | "custodian_id"
                | "custodian_name"
                | "retirement_reason"
        ),
    }
}

fn filter_ok(filter: &Filter) -> bool {
    if !FIELDS.contains(&filter.field.as_str()) {
        return false;
    }
    if filter.values.iter().any(|value| !value.valid()) {
        return false;
    }
    match filter.op {
        Op::Eq => filter.values.len() == 1 && kind_ok(&filter.field, &filter.values[0]),
        Op::In => {
            !filter.values.is_empty()
                && filter.values.len() <= MAX_IN
                && filter
                    .values
                    .iter()
                    .all(|value| *value != Val::Null && kind_ok(&filter.field, value))
        }
        Op::Gt | Op::Ge | Op::Lt | Op::Le => {
            filter.values.len() == 1
                && filter.values[0].ordered()
                && kind_ok(&filter.field, &filter.values[0])
        }
    }
}

impl AssetsOwnerQuery {
    pub fn new(
        read: Arc<dyn AssetRead>,
        authority: Arc<dyn AssetsActorPort>,
        holding_id: &str,
        company_id: &str,
    ) -> Self {
        Self {
            read,
            authority,
            holding_id: Some(holding_id.to_owned()),
            company_id: Some(company_id.to_owned()),
        }
    }

    pub fn registered(
        read: Arc<dyn AssetRead>,
        authority: Arc<dyn AssetsActorPort>,
        holding_id: &str,
        company_id: &str,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        if !valid_id(holding_id) || !valid_id(company_id) {
            return Err(invalid());
        }
        Ok((Self::target(), Arc::new(Self::new(read, authority, holding_id, company_id))))
    }

    pub fn for_pool(
        pool: DatabasePool,
        authority: Arc<dyn AssetsActorPort>,
        holding_id: &str,
        company_id: &str,
    ) -> Result<Self, BusinessError> {
        if !valid_id(holding_id) || !valid_id(company_id) {
            return Err(invalid());
        }
        Ok(Self::new(
            asset_read_for_pool(pool),
            authority,
            holding_id,
            company_id,
        ))
    }

    pub fn registered_for_pool(
        pool: DatabasePool,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        host: String,
        proof: DeviceProof,
        workspace: HoldingWorkspaceRequest,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let holding_id = holding.as_str().to_owned();
        let company_id = workspace.company_id.as_str().to_owned();
        let (mode, catalogue) = asset_purchase(true)?;
        let authority = PgAssetsActorPort::new(
            authorizer,
            holding,
            host,
            proof,
            workspace,
            catalogue,
            mode,
            Arc::new(AssetReadClock),
        )?;
        Self::registered(
            asset_read_for_pool(pool),
            Arc::new(authority),
            &holding_id,
            &company_id,
        )
    }

    pub fn target() -> Target {
        Target {
            app: "assets".to_owned(),
            module: "assets".to_owned(),
            record_type: "asset".to_owned(),
        }
    }
}

impl OwnerQuery for AssetsOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            if admitted.target != Self::target()
                || admitted.record_version < 0
                || admitted.identity_version < 0
                || admitted.prepared_at <= 0
                || !valid_id(&admitted.user_id)
                || !valid_id(&admitted.holding_id)
                || !valid_id(&admitted.company_id)
                || !valid_id(&admitted.session_id)
                || admitted.limit == 0
                || admitted.limit > MAX_LIMIT
                || admitted.offset > MAX_OFFSET
                || admitted.fields.is_empty()
                || admitted.fields.len() > MAX_FIELDS
                || admitted.fields.iter().any(|plan| !valid_field(&plan.field))
                || admitted.roles.len() > MAX_ROLES
                || admitted.roles.iter().any(|role| !valid_id(role))
            {
                return Err(invalid());
            }
            if admitted.agg.is_some() {
                return Err(agg_denied());
            }
            if !admitted.sorts.is_empty()
                || admitted.filters.len() > MAX_FILTERS
                || !admitted.filters.iter().all(filter_ok)
            {
                return Err(invalid());
            }
            if admitted
                .fields
                .iter()
                .any(|plan| !FIELDS.contains(&plan.field.as_str()))
            {
                return Err(field_denied());
            }
            let projected: BTreeSet<&str> = admitted
                .fields
                .iter()
                .map(|plan| plan.field.as_str())
                .collect();
            if projected.len() != admitted.fields.len() {
                return Err(field_denied());
            }
            super::assignment::validate_assignment(admitted)?;
            if admitted.assignment_scope == WorkScopeKind::Holding
                && (admitted.branch_id.is_some() || admitted.department_id.is_some())
            {
                return Err(record_denied());
            }
            if self
                .holding_id
                .as_deref()
                .is_some_and(|holding| holding != admitted.holding_id)
                || self
                    .company_id
                    .as_deref()
                    .is_some_and(|company| company != admitted.company_id)
            {
                return Err(record_denied());
            }
            let actor = self.authority.actor(admitted).await?;
            if !actor_ok(&actor, admitted) {
                return Err(record_denied());
            }
            actor.require(READ)?;
            actor.require_module()?;
            let workspace = self.read.workspace(actor, AssetRegisterFilter::default()).await?;
            if workspace.actor_id != admitted.user_id {
                return Err(record_denied());
            }
            if workspace.items.len() > MAX_OFFSET as usize + MAX_LIMIT as usize {
                return Err(owner_down());
            }
            if workspace
                .items
                .iter()
                .any(|asset| !asset_ok(asset, admitted))
            {
                return Err(record_denied());
            }
            let mut ids = BTreeSet::new();
            if workspace
                .items
                .iter()
                .any(|asset| !ids.insert(asset.id.clone()))
            {
                return Err(owner_down());
            }
            let mut matched: Vec<&Asset> = workspace
                .items
                .iter()
                .filter(|asset| {
                    admitted.filters.iter().all(|filter| {
                        asset_val(asset, &filter.field)
                            .is_ok_and(|value| filter_matches(filter, &value))
                    })
                })
                .collect();
            matched.sort_by(|left, right| {
                right
                    .updated_at
                    .cmp(&left.updated_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            let mut rows = Vec::new();
            for asset in matched
                .iter()
                .copied()
                .skip(admitted.offset as usize)
                .take(admitted.limit as usize)
            {
                let mut row = BTreeMap::new();
                for plan in &admitted.fields {
                    let value = asset_val(asset, &plan.field)?;
                    if !plan.masked && !value.valid() {
                        return Err(owner_down());
                    }
                    row.insert(plan.field.clone(), value);
                }
                rows.push(row);
            }
            Ok(OwnerReply::Rows(rows))
        })
    }
}


fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().try_into().unwrap_or(i64::MAX))
        .unwrap_or(i64::MAX)
}

fn assets_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

pub fn validated_actor_from_context(
    current: &AuthorizedWorkContext,
) -> Result<ValidatedActor, BusinessError> {
    current.require_permission(READ)?;
    if current.expires_at() <= now_ms() {
        return Err(expired());
    }
    let trusted = TrustedActor::from_context(current)?;
    let selection = current.selection();
    let assignment = selection.assignment();
    Ok(ValidatedActor {
        company_id: trusted.company_id.clone(),
        assignment_id: Some(assignment.id.as_str().to_owned()),
        user_id: Some(current.user_id().as_str().to_owned()),
        role: Some(assignment.role.clone()),
        branch_id: trusted.branch_id.clone(),
        department_id: trusted.department_id.clone(),
        assignment_version: Some(assignment.version),
        role_revision: Some(selection.role_revision()),
        session_id: Some(current.session_id().as_str().to_owned()),
        identity_version: Some(current.identity_version()),
        emergency_until: current.emergency_until(),
        revision: Some(selection.revision()),
        hr_appointment_version: current.hr_appointment_version(),
    })
}

fn company_signal(headers: &HeaderMap, holding_id: &str) -> Option<CompanyId> {
    let cookie_name = format!("erpx_company_{holding_id}=");
    let mut found: Option<String> = None;
    for pair in headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .map(str::trim)
    {
        if let Some(value) = pair.strip_prefix(cookie_name.as_str()) {
            if !value.is_empty() {
                match &found {
                    None => found = Some(value.to_owned()),
                    Some(existing) if *existing == value => {}
                    Some(_) => return None,
                }
            }
        }
    }
    let value = match found {
        Some(value) => value,
        None => {
            let mut requested: Vec<String> = headers
                .get_all("x-erpx-requested-company")
                .iter()
                .filter_map(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .collect();
            if requested.len() != 1 {
                return None;
            }
            requested.pop()?
        }
    };
    CompanyId::new(value).ok()
}

pub struct PgAssetsReadActorEntry {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    host: String,
    holding_slug: String,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
}

impl PgAssetsReadActorEntry {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        host: String,
        holding_slug: String,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
    ) -> Result<Self, BusinessError> {
        if host.trim().is_empty() || holding_slug.trim().is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            authorizer,
            holding,
            host,
            holding_slug,
            policy,
            scopes,
        })
    }
}

pub struct PgAssetsReadActorResolver {
    entries: BTreeMap<(String, String), PgAssetsReadActorEntry>,
}

impl PgAssetsReadActorResolver {
    pub fn new(entries: Vec<PgAssetsReadActorEntry>) -> Result<Self, BusinessError> {
        if entries.is_empty() {
            return Err(invalid());
        }
        let mut configured = BTreeMap::new();
        for entry in entries {
            if configured
                .insert((entry.host.clone(), entry.holding_slug.clone()), entry)
                .is_some()
            {
                return Err(invalid());
            }
        }
        Ok(Self { entries: configured })
    }
}

impl AssetsActorResolver for PgAssetsReadActorResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeReadActorFuture<'a> {
        let entry = self.entries.get(&(host.to_owned(), holding_slug.to_owned()));
        Box::pin(async move {
            let entry = entry.ok_or_else(assets_unauthenticated)?;
            let inbound = parse_inbound_account_request(&entry.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(assets_unauthenticated());
            }
            let proof = inbound.into_proof();
            if proof.active.is_none() {
                return Err(assets_unauthenticated());
            }
            let company_id =
                company_signal(headers, entry.holding.as_str()).ok_or_else(assets_unauthenticated)?;
            let (branch_slug, department_slug) = entry.scopes.slugs(headers)?;
            let workspace = HoldingWorkspaceRequest {
                company_id: company_id.clone(),
                branch_slug,
                department_slug,
                expected: None,
                mutation: false,
            };
            let (mode, catalogue) = asset_purchase(true)?;
            let clock: Arc<dyn Clock + Send + Sync> = Arc::new(AssetReadClock);
            let authorizer = entry.authorizer.clone();
            let host = entry.host.clone();
            let fresh = authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || Ok(workspace),
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::Exact(READ.to_owned()),
                        module: Some("assets".to_owned()),
                        destination: "assets".to_owned(),
                        api: true,
                    },
                    AssetReadSources(catalogue.is_some()),
                    move |connection, current| {
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            let actor = validated_actor_from_context(current)
                                .map_err(PgTransactionError::Business)?;
                            let holding = current.holding_id().clone();
                            let company = current.selection().workspace().company_id.clone();
                            require_register_history(
                                connection,
                                &holding,
                                &company,
                                catalogue.as_deref(),
                                mode,
                                clock.now(),
                            )
                            .await?;
                            Ok(actor)
                        })
                    },
                )
                .await;
            match fresh {
                Ok(actor) => Ok(actor),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(owner_down()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_assets_server::public::asset_register::AssetWorkspace;
    use erpx_assets_server::public::native_asset_read::AssetReadFuture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn actor() -> AssetActor {
        AssetActor {
            user_id: UserId::new("u1").unwrap(),
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: Some(RecordId::new("b1").unwrap()),
            department_id: None,
            permissions: vec!["records.read".to_owned()],
            modules: vec!["assets".to_owned()],
        }
    }

    fn asset(id: &str, company: &str, code: &str) -> Asset {
        Asset {
            id: id.to_owned(),
            company_id: company.to_owned(),
            branch_id: "b1".to_owned(),
            department_id: None,
            code: code.to_owned(),
            name: "Asset".to_owned(),
            category: "tool".to_owned(),
            currency: "USD".to_owned(),
            cost_minor: 1250,
            acquired_date: None,
            warranty_end: None,
            finance_asset_id: None,
            finance_asset_version: None,
            condition: "good".to_owned(),
            lifecycle_status: "registered".to_owned(),
            placement: None,
            custodian_id: None,
            custodian_name: None,
            retirement_reason: None,
            version: 3,
            created_by: "u1".to_owned(),
            created_at: 10,
            updated_at: 20,
            can_review: true,
        }
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: AssetsOwnerQuery::target(),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["r1".to_owned()],
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
            prepared_at: 100,
            fields: fields
                .into_iter()
                .map(|(field, masked)| FieldPlan {
                    field: field.to_owned(),
                    masked,
                })
                .collect(),
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    struct FakeRead {
        items: Vec<Asset>,
        actor_id: String,
        calls: Arc<AtomicUsize>,
    }

    impl AssetRead for FakeRead {
        fn workspace<'a>(
            &'a self,
            _actor: AssetActor,
            _filter: AssetRegisterFilter,
        ) -> AssetReadFuture<'a, AssetWorkspace> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let items = self.items.clone();
            let actor_id = self.actor_id.clone();
            Box::pin(async move {
                Ok(AssetWorkspace {
                    items,
                    people: Vec::new(),
                    nodes: Vec::new(),
                    finance_assets: Vec::new(),
                    can_link_finance: false,
                    can_create: false,
                    actor_id,
                })
            })
        }

        fn detail<'a>(
            &'a self,
            _actor: AssetActor,
            _id: &'a str,
        ) -> AssetReadFuture<'a, erpx_assets_server::public::asset_register::AssetDetail> {
            Box::pin(async move {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "STUB", "stub",
                ))
            })
        }
    }

    struct FakePort {
        actor: AssetActor,
        calls: Arc<AtomicUsize>,
    }

    impl AssetsActorPort for FakePort {
        fn actor<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, AssetActor> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let actor = self.actor.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    fn owner(items: Vec<Asset>, actor: AssetActor) -> (AssetsOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let read = Arc::new(FakeRead {
            items,
            actor_id: "u1".to_owned(),
            calls: calls.clone(),
        });
        (
            AssetsOwnerQuery::new(
                read,
                Arc::new(FakePort {
                    actor,
                    calls: Arc::new(AtomicUsize::new(0)),
                }),
                "h1",
                "c1",
            ),
            calls,
        )
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn projects_fields_and_slices_rows() {
        let (owner, calls) = owner(
            vec![
                asset("a1", "c1", "A-1"),
                asset("a2", "c1", "A-2"),
                asset("a3", "c1", "A-3"),
            ],
            actor(),
        );
        let mut admitted = admitted(vec![
            ("id", false),
            ("cost_minor", false),
            ("version", true),
        ]);
        admitted.limit = 1;
        admitted.offset = 1;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a2".to_owned()));
        assert_eq!(rows[0]["cost_minor"], Val::Int(1250));
        assert_eq!(rows[0]["version"], Val::Int(3));
    }

    #[test]
    fn filter_applies_before_pagination() {
        let mut retired = asset("a2", "c1", "A-2");
        retired.lifecycle_status = "retired".to_owned();
        let (owner, calls) = owner(
            vec![
                asset("a1", "c1", "A-1"),
                retired,
                asset("a3", "c1", "A-3"),
            ],
            actor(),
        );
        let mut filtered = admitted(vec![("id", false), ("lifecycle_status", false)]);
        filtered.filters = vec![Filter {
            field: "lifecycle_status".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("registered".to_owned())],
        }];
        filtered.limit = 1;
        filtered.offset = 1;
        let reply = block_on(owner.query(&filtered)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a3".to_owned()));
        let mut first_page = filtered.clone();
        first_page.offset = 0;
        let reply = block_on(owner.query(&first_page)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a1".to_owned()));
    }

    #[test]
    fn page_order_is_updated_at_desc_then_id_asc_regardless_of_owner_order() {
        let mut newest = asset("a2", "c1", "A-2");
        newest.updated_at = 30;
        let mut tied_b = asset("a3", "c1", "A-3");
        tied_b.updated_at = 20;
        let mut tied_a = asset("a1", "c1", "A-1");
        tied_a.updated_at = 20;
        let (owner, calls) = owner(vec![tied_b, tied_a, newest], actor());
        let mut first = admitted(vec![("id", false)]);
        first.limit = 2;
        let reply = block_on(owner.query(&first)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["id"], Val::Text("a2".to_owned()));
        assert_eq!(rows[1]["id"], Val::Text("a1".to_owned()));
        let mut second = admitted(vec![("id", false)]);
        second.limit = 1;
        second.offset = 2;
        let reply = block_on(owner.query(&second)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["id"], Val::Text("a3".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn oversized_owner_workspace_fails_closed_without_partial_rows() {
        let items = (0..MAX_OFFSET as usize + MAX_LIMIT as usize + 1)
            .map(|index| asset(&format!("a{index}"), "c1", "A"))
            .collect();
        let (owner, calls) = owner(items, actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn duplicate_asset_id_fails_closed() {
        let mut duplicate = asset("a1", "c1", "A-1");
        duplicate.code = "A-1B".to_owned();
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1"), duplicate], actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn filtered_query_still_fails_closed_on_out_of_scope_row() {
        let mut foreign = asset("a2", "c1", "A-2");
        foreign.branch_id = "b2".to_owned();
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1"), foreign], actor());
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "lifecycle_status".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("registered".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn holding_assignment_projects_rows() {
        let mut wide_actor = actor();
        wide_actor.branch_id = None;
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], wide_actor);
        let mut admitted = admitted(vec![("id", false)]);
        admitted.branch_id = None;
        admitted.department_id = None;
        admitted.org_wide = true;
        admitted.assignment_scope = WorkScopeKind::Holding;
        admitted.assignment_scope_node_id = None;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a1".to_owned()));
    }

    #[test]
    fn holding_scope_projects_asset_from_another_branch() {
        let mut wide_actor = actor();
        wide_actor.branch_id = None;
        let mut foreign_branch = asset("a1", "c1", "A-1");
        foreign_branch.branch_id = "b2".to_owned();
        let (owner, calls) = owner(vec![foreign_branch], wide_actor);
        let mut admitted = admitted(vec![("id", false), ("branch_id", false)]);
        admitted.branch_id = None;
        admitted.department_id = None;
        admitted.org_wide = true;
        admitted.assignment_scope = WorkScopeKind::Holding;
        admitted.assignment_scope_node_id = None;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["branch_id"], Val::Text("b2".to_owned()));
    }

    #[test]
    fn holding_scope_with_scoped_actor_fails_before_reader() {
        let mut holding = admitted(vec![("id", false)]);
        holding.branch_id = None;
        holding.department_id = None;
        holding.org_wide = true;
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.assignment_scope_node_id = None;
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut dept_actor = actor();
        dept_actor.branch_id = None;
        dept_actor.department_id = Some(RecordId::new("d1").unwrap());
        let (owner, calls) = self::owner(vec![asset("a1", "c1", "A-1")], dept_actor);
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn department_assignment_projects_rows() {
        let mut dept_actor = actor();
        dept_actor.department_id = Some(RecordId::new("d1").unwrap());
        let mut dept_asset = asset("a1", "c1", "A-1");
        dept_asset.department_id = Some("d1".to_owned());
        let (owner, calls) = owner(vec![dept_asset], dept_actor);
        let mut admitted = admitted(vec![("id", false), ("department_id", false)]);
        admitted.department_id = Some("d1".to_owned());
        admitted.assignment_scope = WorkScopeKind::Department;
        admitted.assignment_scope_node_id = Some("d1".to_owned());
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a1".to_owned()));
        assert_eq!(rows[0]["department_id"], Val::Text("d1".to_owned()));
    }

    #[test]
    fn default_filter_preserves_authorization_before_paging() {
        let (owner, calls) = owner(
            vec![
                asset("a1", "c1", "A-1"),
                asset("a2", "c1", "A-2"),
                asset("a3", "c1", "A-3"),
            ],
            actor(),
        );
        let mut page = admitted(vec![("id", false)]);
        page.limit = 1;
        page.offset = 1;
        let reply = block_on(owner.query(&page)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("a2".to_owned()));
        let mut limited = actor();
        limited.permissions.clear();
        let (owner, calls) = self::owner(vec![asset("a1", "c1", "A-1")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "ASSETS_ACCESS_CHANGED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut limited = actor();
        limited.modules.clear();
        let (owner, calls) = self::owner(vec![asset("a1", "c1", "A-1")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "MODULE_FORBIDDEN");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_company_actor_fails_before_reader() {
        let mut wrong = actor();
        wrong.company_id = CompanyId::new("c2").unwrap();
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], wrong);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_permission_fails_before_reader() {
        let mut limited = actor();
        limited.permissions.clear();
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "ASSETS_ACCESS_CHANGED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_module_and_workspace_actor_mismatch_fail_closed() {
        let mut limited = actor();
        limited.modules.clear();
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], limited);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "MODULE_FORBIDDEN");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let read_calls = Arc::new(AtomicUsize::new(0));
        let read = Arc::new(FakeRead {
            items: vec![asset("a1", "c1", "A-1")],
            actor_id: "u2".to_owned(),
            calls: read_calls.clone(),
        });
        let owner = AssetsOwnerQuery::new(
            read,
            Arc::new(FakePort {
                actor: actor(),
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            "h1",
            "c1",
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(read_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unscoped_actor_branch_fails_before_reader() {
        let mut unscoped = actor();
        unscoped.branch_id = None;
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], unscoped);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_scope_fails_before_reader() {
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        let mut wrong_node = admitted(vec![("id", false)]);
        wrong_node.assignment_scope_node_id = Some("b2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&wrong_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_wide = admitted(vec![("id", false)]);
        wrong_wide.org_wide = true;
        assert_eq!(
            code(block_on(owner.query(&wrong_wide)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut blank_assignment = admitted(vec![("id", false)]);
        blank_assignment.assignment_id = String::new();
        assert_eq!(
            code(block_on(owner.query(&blank_assignment)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale_assignment = admitted(vec![("id", false)]);
        stale_assignment.assignment_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale_assignment)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted(vec![("id", false)]);
        holding_node.org_wide = true;
        holding_node.assignment_scope = WorkScopeKind::Holding;
        holding_node.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&holding_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department_mismatch = admitted(vec![("id", false)]);
        department_mismatch.department_id = Some("d1".to_owned());
        department_mismatch.assignment_scope = WorkScopeKind::Department;
        department_mismatch.assignment_scope_node_id = Some("d2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&department_mismatch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn out_of_scope_asset_branch_fails_closed() {
        let mut foreign = asset("a1", "c1", "A-1");
        foreign.branch_id = "b2".to_owned();
        let (owner, _calls) = owner(vec![foreign], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn foreign_company_row_fails_closed() {
        let (owner, _calls) = owner(vec![asset("a1", "c2", "A-1")], actor());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn unsupported_field_filter_sort_and_agg_fail_closed() {
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        let error = block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        for filter in [
            Filter {
                field: "code".to_owned(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            },
            Filter {
                field: "can_review".to_owned(),
                op: Op::Gt,
                values: vec![Val::Bool(true)],
            },
            Filter {
                field: "unknown".to_owned(),
                op: Op::Eq,
                values: vec![Val::Text("a1".to_owned())],
            },
            Filter {
                field: "code".to_owned(),
                op: Op::In,
                values: vec![Val::Null],
            },
        ] {
            let mut filtered = admitted(vec![("id", false)]);
            filtered.filters = vec![filter];
            assert_eq!(
                code(block_on(owner.query(&filtered)).unwrap_err()),
                "WORKSPACE_QUERY_INVALID"
            );
        }
        let mut sorted = admitted(vec![("id", false)]);
        sorted.sorts = vec![Sort {
            field: "id".to_owned(),
            descending: false,
        }];
        assert_eq!(
            code(block_on(owner.query(&sorted)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut aggregated = admitted(vec![("id", false)]);
        aggregated.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            code(block_on(owner.query(&aggregated)).unwrap_err()),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let oversized = admitted((0..=MAX_FIELDS).map(|_| ("id", false)).collect());
        assert_eq!(
            code(block_on(owner.query(&oversized)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn duplicate_field_bad_role_and_overlong_filter_fail_closed() {
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        let duplicated = admitted(vec![("id", false), ("id", false)]);
        assert_eq!(
            code(block_on(owner.query(&duplicated)).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut bad_role = admitted(vec![("id", false)]);
        bad_role.roles = vec!["bad role".to_owned()];
        assert_eq!(
            code(block_on(owner.query(&bad_role)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut many_roles = admitted(vec![("id", false)]);
        many_roles.roles = (0..=MAX_ROLES).map(|index| format!("r{index}")).collect();
        assert_eq!(
            code(block_on(owner.query(&many_roles)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "code".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("x".repeat(MAX_TEXT_LEN + 1))],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_revision_and_wrong_target_fail_closed() {
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        let mut stale = admitted(vec![("id", false)]);
        stale.record_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wrong = admitted(vec![("id", false)]);
        wrong.target.record_type = "other".to_owned();
        assert_eq!(
            code(block_on(owner.query(&wrong)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    fn registered_owner(
        items: Vec<Asset>,
        actor: AssetActor,
        holding: &str,
        company: &str,
    ) -> (Arc<dyn OwnerQuery>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let read = Arc::new(FakeRead {
            items,
            actor_id: "u1".to_owned(),
            calls: calls.clone(),
        });
        let (_, owner) = AssetsOwnerQuery::registered(
            read,
            Arc::new(FakePort {
                actor,
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            holding,
            company,
        )
        .unwrap();
        (owner, calls)
    }

    #[test]
    fn registered_holding_or_company_mismatch_fails_before_reader() {
        let (owner, calls) =
            registered_owner(vec![asset("a1", "c1", "A-1")], actor(), "h2", "c1");
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (owner, calls) =
            registered_owner(vec![asset("a1", "c1", "A-1")], actor(), "h1", "c2");
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn new_pin_mismatch_fails_before_authority_and_reader() {
        for (holding, company) in [("h2", "c1"), ("h1", "c2")] {
            let read_calls = Arc::new(AtomicUsize::new(0));
            let authority_calls = Arc::new(AtomicUsize::new(0));
            let read = Arc::new(FakeRead {
                items: vec![asset("a1", "c1", "A-1")],
                actor_id: "u1".to_owned(),
                calls: read_calls.clone(),
            });
            let owner = AssetsOwnerQuery::new(
                read,
                Arc::new(FakePort {
                    actor: actor(),
                    calls: authority_calls.clone(),
                }),
                holding,
                company,
            );
            assert_eq!(
                code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
                "WORKSPACE_QUERY_RECORD_DENIED"
            );
            assert_eq!(authority_calls.load(Ordering::SeqCst), 0);
            assert_eq!(read_calls.load(Ordering::SeqCst), 0);
        }
        let read_calls = Arc::new(AtomicUsize::new(0));
        let authority_calls = Arc::new(AtomicUsize::new(0));
        let read = Arc::new(FakeRead {
            items: vec![asset("a1", "c1", "A-1")],
            actor_id: "u1".to_owned(),
            calls: read_calls.clone(),
        });
        let owner = AssetsOwnerQuery::new(
            read,
            Arc::new(FakePort {
                actor: actor(),
                calls: authority_calls.clone(),
            }),
            "h1",
            "c1",
        );
        block_on(owner.query(&admitted(vec![("id", false)]))).unwrap();
        assert_eq!(authority_calls.load(Ordering::SeqCst), 1);
        assert_eq!(read_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn holding_scope_with_branch_fails_before_reader() {
        let (owner, calls) = owner(vec![asset("a1", "c1", "A-1")], actor());
        let mut admitted = admitted(vec![("id", false)]);
        admitted.org_wide = true;
        admitted.assignment_scope = WorkScopeKind::Holding;
        admitted.assignment_scope_node_id = None;
        assert_eq!(admitted.branch_id.as_deref(), Some("b1"));
        assert_eq!(
            code(block_on(owner.query(&admitted)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    fn lazy_pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn fake_port(calls: Arc<AtomicUsize>) -> Arc<dyn AssetsActorPort> {
        Arc::new(FakePort {
            actor: actor(),
            calls,
        })
    }

    #[tokio::test]
    async fn for_pool_rejects_invalid_pin_at_construction() {
        for (holding, company) in [("", "c1"), ("h1", ""), ("bad id", "c1"), ("h1", "bad id")] {
            let error = AssetsOwnerQuery::for_pool(
                lazy_pool(),
                fake_port(Arc::new(AtomicUsize::new(0))),
                holding,
                company,
            )
            .err()
            .unwrap();
            assert_eq!(code(error), "WORKSPACE_QUERY_INVALID");
        }
        assert!(
            AssetsOwnerQuery::for_pool(
                lazy_pool(),
                fake_port(Arc::new(AtomicUsize::new(0))),
                "h1",
                "c1",
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn for_pool_pin_mismatch_fails_before_authority() {
        for (holding, company) in [("h2", "c1"), ("h1", "c2")] {
            let authority_calls = Arc::new(AtomicUsize::new(0));
            let owner = AssetsOwnerQuery::for_pool(
                lazy_pool(),
                fake_port(authority_calls.clone()),
                holding,
                company,
            )
            .unwrap();
            assert_eq!(
                code(owner.query(&admitted(vec![("id", false)])).await.unwrap_err()),
                "WORKSPACE_QUERY_RECORD_DENIED"
            );
            assert_eq!(authority_calls.load(Ordering::SeqCst), 0);
        }
    }

    fn resolver_policy() -> Arc<AccountPolicy> {
        Arc::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![erpx_identity_access_server::public::HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: Vec::new(),
        })
    }

    struct NoSlugs;

    impl BusinessScopeSlugs for NoSlugs {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((None, None))
        }
    }

    fn resolver_entry() -> PgAssetsReadActorEntry {
        use erpx_identity_access_server::public::SystemAccountClock;
        use erpx_identity_access_server::public::account_holding_bindings::{
            ConfiguredAccountHolding, ConfiguredHoldingRegistry,
        };
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        let registry = Arc::new(
            ConfiguredHoldingRegistry::new(
                &resolver_policy(),
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "HOLDING_H001_DB".into(),
                    read_binding: "HOLDING_H001_READ_DB".into(),
                    files_binding: "HOLDING_H001_FILES".into(),
                }],
            )
            .unwrap(),
        );
        PgAssetsReadActorEntry::new(
            Arc::new(
                HoldingWorkAuthorizer::new(
                    pool.clone(),
                    pool,
                    HoldingId::new("h001").unwrap(),
                    (*resolver_policy()).clone(),
                    Arc::new(SystemAccountClock),
                    registry,
                )
                .unwrap(),
            ),
            HoldingId::new("h001").unwrap(),
            "acme.example.test".into(),
            "acme".into(),
            resolver_policy(),
            Arc::new(NoSlugs),
        )
        .unwrap()
    }

    fn forged_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "acme.example.test".parse().unwrap());
        headers.insert("x-erpx-context-company", "company-b".parse().unwrap());
        headers.insert("x-erpx-context-user", "attacker".parse().unwrap());
        headers.insert("x-erpx-context-assignment", "forged".parse().unwrap());
        headers.insert("x-erpx-context-role", "owner".parse().unwrap());
        headers.insert("x-erpx-context-session", "forged".parse().unwrap());
        headers
    }

    #[tokio::test]
    async fn read_actor_resolver_rejects_empty_and_duplicate_entries() {
        assert!(PgAssetsReadActorResolver::new(Vec::new()).is_err());
        let duplicate = resolver_entry();
        let host = duplicate.host.clone();
        let slug = duplicate.holding_slug.clone();
        assert!(PgAssetsReadActorResolver::new(vec![resolver_entry(), resolver_entry()]).is_err());
        assert!(PgAssetsReadActorResolver::new(vec![resolver_entry()]).is_ok());
        assert_eq!((host, slug), ("acme.example.test".to_owned(), "acme".to_owned()));
    }

    #[tokio::test]
    async fn read_actor_resolver_denies_unknown_target() {
        let resolver = PgAssetsReadActorResolver::new(vec![resolver_entry()]).unwrap();
        let error = resolver
            .resolve("unknown.example.test", "acme", &forged_headers())
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn read_actor_resolver_denies_forged_headers_without_session_proof() {
        let resolver = PgAssetsReadActorResolver::new(vec![resolver_entry()]).unwrap();
        let error = resolver
            .resolve("acme.example.test", "acme", &forged_headers())
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn read_actor_resolver_denies_proof_without_company_signal() {
        let resolver = PgAssetsReadActorResolver::new(vec![resolver_entry()]).unwrap();
        let mut headers = forged_headers();
        headers.insert(
            "cookie",
            format!("__Host-erpx-product={}", "a".repeat(64)).parse().unwrap(),
        );
        let error = resolver.resolve("acme.example.test", "acme", &headers).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
    }
}
