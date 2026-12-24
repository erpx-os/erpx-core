use super::*;
use crate::workspace_query_http::WorkspaceQuerySources;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::{HoldingWorkspaceRequest, WorkScopeKind};
use erpx_identity_access_server::public::DeviceProof;
use erpx_inventory_server::public::availability_read::{
    AvailabilityRow, lock_availability_sources,
};
use erpx_inventory_server::public::native_command::READ_PERMISSION;
use erpx_inventory_server::public::flow_purchase_guard::InventoryFlowActor;
use erpx_inventory_server::public::native_inventory_detail_reads::read_availability_detail_pg;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use sqlx::PgConnection;

pub trait InventoryScopePort: Send + Sync {
    fn scope<'a>(
        &'a self,
        admitted: &'a Admitted,
        connection: &'a mut PgConnection,
    ) -> Fut<'a, Option<InventoryFlowActor>>;
}

pub struct InventoryOwnerQuery<C: Clock + Send + Sync + 'static> {
    pool: DatabasePool,
    holding: HoldingId,
    company: CompanyId,
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<C>,
    scopes: Arc<dyn InventoryScopePort>,
}

fn availability_target() -> Target {
    Target {
        app: "ops".to_string(),
        module: "inventory".to_string(),
        record_type: "availability".to_string(),
    }
}

fn scope_ok(actor: &InventoryFlowActor, admitted: &Admitted) -> bool {
    actor.has_inventory_read
        && valid_id(&actor.user_id)
        && actor.user_id == admitted.user_id
        && valid_id(&actor.assignment_id)
        && actor.assignment_id == admitted.assignment_id
        && valid_id(&actor.role)
        && admitted.roles.iter().any(|role| role == &actor.role)
        && valid_id(&actor.company_id)
        && actor.company_id == admitted.company_id
        && actor.branch_id.as_deref().is_none_or(valid_id)
        && actor.department_id.as_deref().is_none_or(valid_id)
        && actor.branch_id == admitted.branch_id
        && actor.department_id == admitted.department_id
}

fn fresh_scope(
    actor: InventoryFlowActor,
    admitted: &Admitted,
    holding_id: &str,
    session_id: &str,
    identity_version: i64,
    assignment_version: i64,
    expires_at: i64,
    revoked: bool,
) -> Option<InventoryFlowActor> {
    if revoked
        || expires_at <= admitted.prepared_at
        || identity_version != admitted.identity_version
        || assignment_version != admitted.assignment_version
        || session_id != admitted.session_id
        || holding_id != admitted.holding_id
        || !scope_ok(&actor, admitted)
    {
        return None;
    }
    Some(actor)
}

fn scope_binding_ok(kind: WorkScopeKind, node: Option<&str>, admitted: &Admitted) -> bool {
    kind == admitted.assignment_scope && node == admitted.assignment_scope_node_id.as_deref()
}

fn projected_ids(
    kind: WorkScopeKind,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> (Option<String>, Option<String>) {
    if kind == WorkScopeKind::Holding {
        (None, None)
    } else {
        (branch_id, department_id)
    }
}

fn scope_from(
    current: &AuthorizedWorkContext,
    admitted: &Admitted,
    holding: &HoldingId,
) -> Option<InventoryFlowActor> {
    if current.holding_id() != holding {
        return None;
    }
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    if assignment.company_id != workspace.company_id {
        return None;
    }
    let scope_node = assignment
        .scope_node_id
        .as_ref()
        .map(|value| value.as_str().to_owned());
    if !scope_binding_ok(assignment.scope_kind, scope_node.as_deref(), admitted) {
        return None;
    }
    match assignment.scope_kind {
        WorkScopeKind::Holding => {}
        WorkScopeKind::Branch => {
            if assignment.scope_node_id.is_none() || assignment.scope_node_id != workspace.branch_id {
                return None;
            }
        }
        WorkScopeKind::Department => return None,
    }
    let (branch_id, department_id) = projected_ids(
        assignment.scope_kind,
        workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
    );
    let actor = InventoryFlowActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id,
        department_id,
        has_inventory_read: current.has_permission(READ_PERMISSION),
    };
    fresh_scope(
        actor,
        admitted,
        current.holding_id().as_str(),
        current.session_id().as_str(),
        current.identity_version(),
        assignment.version,
        current.expires_at(),
        assignment.revoked,
    )
}

pub struct PgInventoryScopePort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    host: String,
    proof: DeviceProof,
    workspace: HoldingWorkspaceRequest,
}

impl PgInventoryScopePort {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        host: String,
        proof: DeviceProof,
        mut workspace: HoldingWorkspaceRequest,
    ) -> Result<Self, BusinessError> {
        if host.trim().is_empty() || workspace.company_id != company {
            return Err(invalid());
        }
        workspace.mutation = false;
        Ok(Self {
            authorizer,
            holding,
            company,
            host,
            proof,
            workspace,
        })
    }
}

impl InventoryScopePort for PgInventoryScopePort {
    fn scope<'a>(
        &'a self,
        admitted: &'a Admitted,
        _connection: &'a mut PgConnection,
    ) -> Fut<'a, Option<InventoryFlowActor>> {
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        let host = self.host.clone();
        let proof = self.proof.clone();
        let workspace = self.workspace.clone();
        let admitted = admitted.clone();
        Box::pin(async move {
            if admitted.company_id != company.as_str() {
                return Ok(None);
            }
            let expected_company = company.clone();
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
                        permission: WorkPermissionRequirement::Exact(READ_PERMISSION.into()),
                        module: Some("inventory".into()),
                        destination: "inventory.availability.read".into(),
                        api: true,
                    },
                    WorkspaceQuerySources,
                    move |_connection, current| {
                        let admitted = admitted.clone();
                        let holding = holding.clone();
                        Box::pin(async move { Ok(scope_from(current, &admitted, &holding)) })
                    },
                )
                .await;
            match fresh {
                Ok(actor) => Ok(actor),
                Err(PgTransactionError::Business(_)) => Ok(None),
                Err(PgTransactionError::Persistence(_)) => Err(owner_down()),
            }
        })
    }
}

impl<C: Clock + Send + Sync + 'static> InventoryOwnerQuery<C> {
    pub fn new(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        scopes: Arc<dyn InventoryScopePort>,
    ) -> Self {
        Self {
            pool,
            holding,
            company,
            catalogue,
            clock,
            scopes,
        }
    }

    pub fn registered(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        host: String,
        proof: DeviceProof,
        workspace: HoldingWorkspaceRequest,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let scopes = Arc::new(PgInventoryScopePort::new(
            authorizer,
            holding.clone(),
            company.clone(),
            host,
            proof,
            workspace,
        )?);
        Ok((
            Self::target(),
            Arc::new(Self::new(pool, holding, company, catalogue, clock, scopes)),
        ))
    }

    pub fn target() -> Target {
        availability_target()
    }
}

const KNOWN_FIELDS: [&str; 14] = [
    "available_milli",
    "in_transit_milli",
    "name",
    "product_id",
    "quantity_milli",
    "quarantined_milli",
    "reserved_milli",
    "sku",
    "tracking_mode",
    "unit",
    "value_minor",
    "version",
    "warehouse_id",
    "warehouse_name",
];

fn admitted_branch(
    admitted: &Admitted,
    holding_id: &str,
    company_id: &str,
) -> Result<Option<String>, BusinessError> {
    if admitted.target != availability_target() {
        return Err(invalid());
    }
    if admitted.agg.is_some() {
        return Err(agg_denied());
    }
    if admitted.holding_id != holding_id || admitted.company_id != company_id {
        return Err(record_denied());
    }
    if admitted.department_id.is_some() {
        return Err(record_denied());
    }
    if admitted.record_version < 1 {
        return Err(record_denied());
    }
    super::assignment::validate_assignment(admitted)?;
    if admitted.identity_version < 0 || admitted.prepared_at <= 0 {
        return Err(invalid());
    }
    if !valid_id(&admitted.user_id)
        || !valid_id(&admitted.session_id)
        || admitted.roles.len() > MAX_ROLES
        || admitted.roles.iter().any(|role| !valid_id(role))
        || admitted
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
    {
        return Err(invalid());
    }
    if !admitted.sorts.is_empty() {
        return Err(invalid());
    }
    if admitted.limit == 0 || admitted.limit > MAX_LIMIT {
        return Err(invalid());
    }
    if admitted.offset > MAX_OFFSET {
        return Err(invalid());
    }
    if admitted.assignment_scope == WorkScopeKind::Holding && admitted.branch_id.is_some() {
        return Err(record_denied());
    }
    if admitted.fields.is_empty() || admitted.fields.len() > MAX_FIELDS {
        return Err(invalid());
    }
    let projected: BTreeSet<&str> = admitted
        .fields
        .iter()
        .map(|field| field.field.as_str())
        .collect();
    if projected.len() != admitted.fields.len()
        || !projected.iter().all(|field| KNOWN_FIELDS.contains(field))
    {
        return Err(field_denied());
    }
    Ok(admitted.branch_id.clone())
}

fn stock_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn position(admitted: &Admitted) -> Result<(String, String), BusinessError> {
    if admitted.filters.len() != 2 {
        return Err(invalid());
    }
    let mut warehouse_id: Option<String> = None;
    let mut product_id: Option<String> = None;
    for filter in &admitted.filters {
        if filter.op != Op::Eq || filter.values.len() != 1 {
            return Err(invalid());
        }
        let Val::Text(value) = &filter.values[0] else {
            return Err(invalid());
        };
        if !stock_id(value) {
            return Err(invalid());
        }
        match filter.field.as_str() {
            "warehouse_id" if warehouse_id.is_none() => {
                warehouse_id = Some(value.clone());
            }
            "product_id" if product_id.is_none() => {
                product_id = Some(value.clone());
            }
            _ => return Err(invalid()),
        }
    }
    match (warehouse_id, product_id) {
        (Some(warehouse_id), Some(product_id)) => Ok((warehouse_id, product_id)),
        _ => Err(invalid()),
    }
}

fn row_values(
    row: &AvailabilityRow,
    warehouse_id: &str,
    product_id: &str,
    fields: &[FieldPlan],
) -> Result<BTreeMap<String, Val>, BusinessError> {
    if row.warehouse_id != warehouse_id || row.product_id != product_id {
        return Err(owner_down());
    }
    let all = BTreeMap::from([
        (
            "warehouse_id".to_string(),
            Val::Text(row.warehouse_id.clone()),
        ),
        (
            "product_id".to_string(),
            Val::Text(row.product_id.clone()),
        ),
        ("sku".to_string(), Val::Text(row.sku.clone())),
        ("name".to_string(), Val::Text(row.name.clone())),
        ("unit".to_string(), Val::Text(row.unit.clone())),
        (
            "tracking_mode".to_string(),
            Val::Text(row.tracking_mode.clone()),
        ),
        (
            "warehouse_name".to_string(),
            Val::Text(row.warehouse_name.clone()),
        ),
        ("quantity_milli".to_string(), Val::Int(row.quantity_milli)),
        ("reserved_milli".to_string(), Val::Int(row.reserved_milli)),
        (
            "quarantined_milli".to_string(),
            Val::Int(row.quarantined_milli),
        ),
        (
            "in_transit_milli".to_string(),
            Val::Int(row.in_transit_milli),
        ),
        ("value_minor".to_string(), Val::Int(row.value_minor)),
        ("version".to_string(), Val::Int(row.version)),
        (
            "available_milli".to_string(),
            Val::Int(row.available_milli),
        ),
    ]);
    let mut out = BTreeMap::new();
    for plan in fields {
        let Some(value) = all.get(&plan.field) else {
            return Err(field_denied());
        };
        if !plan.masked && !value.valid() {
            return Err(owner_down());
        }
        out.insert(plan.field.clone(), value.clone());
    }
    Ok(out)
}

fn reply(
    found: Option<AvailabilityRow>,
    offset: u32,
    limit: u32,
    warehouse_id: &str,
    product_id: &str,
    fields: &[FieldPlan],
) -> Result<OwnerReply, BusinessError> {
    if let Some(row) = &found {
        if row.warehouse_id != warehouse_id || row.product_id != product_id {
            return Err(owner_down());
        }
    }
    let rows = match &found {
        Some(row) if offset == 0 && limit > 0 => {
            vec![row_values(row, warehouse_id, product_id, fields)?]
        }
        _ => Vec::new(),
    };
    Ok(OwnerReply::Rows(rows))
}

impl<C: Clock + Send + Sync + 'static> OwnerQuery for InventoryOwnerQuery<C> {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            let _branch =
                admitted_branch(admitted, self.holding.as_str(), self.company.as_str())?;
            let (warehouse_id, product_id) = position(admitted)?;
            let pool = self.pool.clone();
            let holding = self.holding.clone();
            let company = self.company.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let scopes = self.scopes.clone();
            let fields = admitted.fields.clone();
            let offset = admitted.offset;
            let limit = admitted.limit;
            let want_warehouse = warehouse_id.clone();
            let want_product = product_id.clone();
            let run_admitted = admitted.clone();
            let found = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let scopes = scopes.clone();
                        let admitted = run_admitted.clone();
                        let warehouse_id = warehouse_id.clone();
                        let product_id = product_id.clone();
                        Box::pin(async move {
                            let actor = match scopes.scope(&admitted, &mut *connection).await {
                                Ok(Some(actor)) if scope_ok(&actor, &admitted) => actor,
                                Ok(_) => {
                                    return Err(PgTransactionError::Business(
                                        record_denied(),
                                    ));
                                }
                                Err(error) => {
                                    return Err(PgTransactionError::Business(error));
                                }
                            };
                            lock_commercial_authority_sources(&mut *connection).await?;
                            let now = clock.now();
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding,
                                company.clone(),
                                &mut *connection,
                                &catalogue,
                            );
                            reader
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec![
                                            "inventory.stock-core".to_string()
                                        ],
                                        purpose: CapabilityPurpose::History,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    now,
                                )
                                .await?
                                .require_allowed()?;
                            drop(reader);
                            lock_availability_sources(&mut *connection).await?;
                            match read_availability_detail_pg(
                                &mut *connection,
                                &actor,
                                &warehouse_id,
                                &product_id,
                            )
                            .await
                            {
                                Ok(row) => Ok(Some(row)),
                                Err(PgTransactionError::Business(error))
                                    if error.kind == FailureKind::NotFound =>
                                {
                                    Ok(None)
                                }
                                Err(error) => Err(error),
                            }
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            reply(found, offset, limit, &want_warehouse, &want_product, &fields)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Admitted, Agg, AggKind, FieldPlan, Filter, Op, Sort, Target, Val, WorkScopeKind,
    };
    use super::*;

    fn text(value: &str) -> Val {
        Val::Text(value.to_string())
    }

    fn admitted() -> Admitted {
        Admitted {
            target: Target {
                app: "ops".to_string(),
                module: "inventory".to_string(),
                record_type: "availability".to_string(),
            },
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".to_string(),
            roles: vec!["tech".to_string()],
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 10,
            fields: vec![FieldPlan {
                field: "sku".to_string(),
                masked: false,
            }],
            filters: vec![
                Filter {
                    field: "warehouse_id".to_string(),
                    op: Op::Eq,
                    values: vec![text("w1")],
                },
                Filter {
                    field: "product_id".to_string(),
                    op: Op::Eq,
                    values: vec![text("p1")],
                },
            ],
            sorts: Vec::new(),
            limit: 1,
            offset: 0,
            agg: None,
        }
    }

    #[test]
    fn valid_scope_and_position_pass() {
        let admitted = admitted();
        assert_eq!(admitted_branch(&admitted, "h1", "c1").unwrap(), None);
        assert_eq!(
            position(&admitted).unwrap(),
            ("w1".to_string(), "p1".to_string())
        );
    }

    #[test]
    fn branch_scope_passes_through() {
        let mut admitted = admitted();
        admitted.branch_id = Some("b1".to_string());
        admitted.org_wide = false;
        admitted.assignment_scope = WorkScopeKind::Branch;
        admitted.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            admitted_branch(&admitted, "h1", "c1").unwrap(),
            Some("b1".to_string())
        );
    }

    #[test]
    fn wrong_assignment_or_scope_fails_closed() {
        let mut branch_node = admitted();
        branch_node.branch_id = Some("b1".to_string());
        branch_node.org_wide = false;
        branch_node.assignment_scope = WorkScopeKind::Branch;
        branch_node.assignment_scope_node_id = Some("b2".to_string());
        assert_eq!(
            admitted_branch(&branch_node, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut org_wide_branch = admitted();
        org_wide_branch.branch_id = Some("b1".to_string());
        org_wide_branch.assignment_scope = WorkScopeKind::Branch;
        org_wide_branch.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            admitted_branch(&org_wide_branch, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            admitted_branch(&holding_node, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_not_org_wide = admitted();
        holding_not_org_wide.org_wide = false;
        assert_eq!(
            admitted_branch(&holding_not_org_wide, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut blank_assignment = admitted();
        blank_assignment.assignment_id = String::new();
        assert_eq!(
            admitted_branch(&blank_assignment, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale_assignment = admitted();
        stale_assignment.assignment_version = -1;
        assert_eq!(
            admitted_branch(&stale_assignment, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut branch_missing = admitted();
        branch_missing.org_wide = false;
        branch_missing.assignment_scope = WorkScopeKind::Branch;
        branch_missing.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            admitted_branch(&branch_missing, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut branch_invalid = admitted();
        branch_invalid.org_wide = false;
        branch_invalid.branch_id = Some("b 1".to_string());
        branch_invalid.assignment_scope = WorkScopeKind::Branch;
        branch_invalid.assignment_scope_node_id = Some("b 1".to_string());
        assert_eq!(
            admitted_branch(&branch_invalid, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_branch_invalid = admitted();
        holding_branch_invalid.branch_id = Some("b 1".to_string());
        assert_eq!(
            admitted_branch(&holding_branch_invalid, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn wrong_company_fails_closed() {
        let admitted = admitted();
        assert_eq!(
            admitted_branch(&admitted, "h1", "c2").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            admitted_branch(&admitted, "h2", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn department_scope_fails_closed() {
        let mut with_department = admitted();
        with_department.department_id = Some("d1".to_string());
        assert_eq!(
            admitted_branch(&with_department, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department = admitted();
        department.org_wide = false;
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_string());
        assert_eq!(
            admitted_branch(&department, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn stale_revision_fails_closed() {
        let mut admitted = admitted();
        admitted.record_version = 0;
        assert_eq!(
            admitted_branch(&admitted, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn invalid_limit_fails_closed() {
        let mut zero = admitted();
        zero.limit = 0;
        assert_eq!(
            admitted_branch(&zero, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut over = admitted();
        over.limit = MAX_LIMIT + 1;
        assert_eq!(
            admitted_branch(&over, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut max = admitted();
        max.limit = MAX_LIMIT;
        assert!(admitted_branch(&max, "h1", "c1").is_ok());
    }

    #[test]
    fn oversized_offset_fails_closed() {
        let mut max = admitted();
        max.offset = MAX_OFFSET;
        assert!(admitted_branch(&max, "h1", "c1").is_ok());
        let mut over = admitted();
        over.offset = MAX_OFFSET + 1;
        assert_eq!(
            admitted_branch(&over, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn holding_scope_with_branch_fails_closed() {
        let mut holding_branch = admitted();
        holding_branch.branch_id = Some("b1".to_string());
        assert_eq!(
            admitted_branch(&holding_branch, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn aggregate_fails_closed() {
        let mut admitted = admitted();
        admitted.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            admitted_branch(&admitted, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
    }

    #[test]
    fn sorts_and_unknown_fields_fail_closed() {
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "sku".to_string(),
            descending: false,
        }];
        assert_eq!(
            admitted_branch(&sorted, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut offset = admitted();
        offset.offset = 1;
        assert!(admitted_branch(&offset, "h1", "c1").is_ok());
        let mut unknown = admitted();
        unknown.fields = vec![FieldPlan {
            field: "secret".to_string(),
            masked: false,
        }];
        assert_eq!(
            admitted_branch(&unknown, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn position_requires_exact_eq_text_pair() {
        let mut in_filter = admitted();
        in_filter.filters[0].op = Op::In;
        in_filter.filters[0].values = vec![text("w1"), text("w2")];
        assert_eq!(
            position(&in_filter).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut missing = admitted();
        missing.filters.pop();
        assert_eq!(
            position(&missing).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut extra = admitted();
        extra.filters.push(Filter {
            field: "sku".to_string(),
            op: Op::Eq,
            values: vec![text("s1")],
        });
        assert_eq!(
            position(&extra).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut duplicate = admitted();
        duplicate.filters[1].field = "warehouse_id".to_string();
        assert_eq!(
            position(&duplicate).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut int_value = admitted();
        int_value.filters[0].values = vec![Val::Int(1)];
        assert_eq!(
            position(&int_value).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn position_accepts_owner_stock_id_charset() {
        let mut colon = admitted();
        colon.filters[0].values = vec![text("wh:1")];
        colon.filters[1].values = vec![text("prod.a:1")];
        assert_eq!(
            position(&colon).unwrap(),
            ("wh:1".to_string(), "prod.a:1".to_string())
        );
        let mut spaced = admitted();
        spaced.filters[0].values = vec![text("wh 1")];
        assert_eq!(
            position(&spaced).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut oversized = admitted();
        oversized.filters[1].values = vec![text(&"p".repeat(MAX_ID_LEN + 1))];
        assert_eq!(
            position(&oversized).unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
    }

    fn availability_row() -> AvailabilityRow {
        AvailabilityRow {
            warehouse_id: "w1".to_string(),
            product_id: "p1".to_string(),
            sku: "SKU-1".to_string(),
            name: "Widget".to_string(),
            unit: "pcs".to_string(),
            tracking_mode: "none".to_string(),
            warehouse_name: "Main".to_string(),
            quantity_milli: 10_000,
            reserved_milli: 3_000,
            quarantined_milli: 1_000,
            in_transit_milli: 500,
            value_minor: 250,
            version: 2,
            available_milli: 7_000,
        }
    }

    fn plans(fields: &[&str]) -> Vec<FieldPlan> {
        fields
            .iter()
            .map(|field| FieldPlan {
                field: field.to_string(),
                masked: false,
            })
            .collect()
    }

    #[test]
    fn row_values_map_all_fourteen_fields() {
        let row = availability_row();
        let values = row_values(&row, "w1", "p1", &plans(&KNOWN_FIELDS)).unwrap();
        assert_eq!(values.len(), 14);
        assert_eq!(values["sku"], Val::Text("SKU-1".to_string()));
        assert_eq!(values["quantity_milli"], Val::Int(10_000));
        assert_eq!(values["available_milli"], Val::Int(7_000));
        assert_eq!(values["version"], Val::Int(2));
    }

    #[test]
    fn row_values_projects_only_requested_fields() {
        let row = availability_row();
        let values = row_values(&row, "w1", "p1", &plans(&["sku"])).unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values["sku"], Val::Text("SKU-1".to_string()));
        assert!(!values.contains_key("value_minor"));
        assert!(!values.contains_key("quantity_milli"));
    }

    #[test]
    fn paginated_requery_slices_single_row_after_scope_validation() {
        let row = availability_row();
        let OwnerReply::Rows(first) =
            reply(Some(row.clone()), 0, 1, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert_eq!(first.len(), 1);
        let OwnerReply::Rows(wide) =
            reply(Some(row.clone()), 0, MAX_LIMIT, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert_eq!(wide.len(), 1);
        let OwnerReply::Rows(zero) =
            reply(Some(row.clone()), 0, 0, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert!(zero.is_empty());
        let OwnerReply::Rows(second) =
            reply(Some(row.clone()), 1, 1, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert!(second.is_empty());
        assert_eq!(
            reply(Some(row.clone()), 1, 1, "w2", "p1", &plans(&["sku"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(
            reply(Some(row.clone()), 1, 1, "w1", "p2", &plans(&["sku"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let OwnerReply::Rows(missing) = reply(None, 0, 1, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert!(missing.is_empty());
    }

    #[test]
    fn row_outside_page_window_is_not_projected() {
        let mut row = availability_row();
        row.sku = "x".repeat(MAX_TEXT_LEN + 1);
        let OwnerReply::Rows(paged) =
            reply(Some(row.clone()), 1, 1, "w1", "p1", &plans(&["sku"])).unwrap()
        else {
            panic!("rows expected");
        };
        assert!(paged.is_empty());
        assert_eq!(
            reply(Some(row), 0, 1, "w1", "p1", &plans(&["sku"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn row_values_mismatched_record_fails_closed() {
        let row = availability_row();
        assert_eq!(
            row_values(&row, "w2", "p1", &plans(&["sku"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(
            row_values(&row, "w1", "p2", &plans(&["sku"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(
            row_values(&row, "w1", "p1", &plans(&["secret"]))
                .unwrap_err()
                .code,
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "u1".to_string(),
            assignment_id: "a1".to_string(),
            role: "tech".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
        }
    }

    #[test]
    fn fresh_scope_mismatch_fails_closed() {
        let admitted = admitted();
        assert!(scope_ok(&actor(), &admitted));
        let mut stale = actor();
        stale.has_inventory_read = false;
        assert!(!scope_ok(&stale, &admitted));
        let mut wrong_company = actor();
        wrong_company.company_id = "c2".to_string();
        assert!(!scope_ok(&wrong_company, &admitted));
        let mut foreign_role = actor();
        foreign_role.role = "holding_owner".to_string();
        assert!(!scope_ok(&foreign_role, &admitted));
        let mut wrong_user = actor();
        wrong_user.user_id = "u2".to_string();
        assert!(!scope_ok(&wrong_user, &admitted));
        let mut wrong_assignment = actor();
        wrong_assignment.assignment_id = "a2".to_string();
        assert!(!scope_ok(&wrong_assignment, &admitted));
        let mut department = actor();
        department.department_id = Some("d1".to_string());
        assert!(!scope_ok(&department, &admitted));
        let mut scoped = admitted.clone();
        scoped.branch_id = Some("b1".to_string());
        scoped.org_wide = false;
        scoped.assignment_scope = WorkScopeKind::Branch;
        scoped.assignment_scope_node_id = Some("b1".to_string());
        let mut wrong_branch = actor();
        wrong_branch.branch_id = Some("b2".to_string());
        assert!(!scope_ok(&wrong_branch, &scoped));
        let mut right_branch = actor();
        right_branch.branch_id = Some("b1".to_string());
        assert!(scope_ok(&right_branch, &scoped));
        let mut holding_branch = actor();
        holding_branch.branch_id = Some("b1".to_string());
        assert!(!scope_ok(&holding_branch, &admitted));
        let mut department_admitted = admitted.clone();
        department_admitted.department_id = Some("d1".to_string());
        assert!(!scope_ok(&actor(), &department_admitted));
        let mut null_branch = actor();
        assert!(!scope_ok(&null_branch, &scoped));
        null_branch.branch_id = Some("b 1".to_string());
        assert!(!scope_ok(&null_branch, &scoped));
    }

    #[test]
    fn fresh_scope_requires_current_session_identity_and_assignment() {
        let admitted = admitted();
        assert_eq!(
            fresh_scope(actor(), &admitted, "h1", "s1", 1, 1, 100, false),
            Some(actor())
        );
        assert_eq!(fresh_scope(actor(), &admitted, "h2", "s1", 1, 1, 100, false), None);
        assert_eq!(fresh_scope(actor(), &admitted, "h1", "s2", 1, 1, 100, false), None);
        assert_eq!(fresh_scope(actor(), &admitted, "h1", "s1", 2, 1, 100, false), None);
        assert_eq!(fresh_scope(actor(), &admitted, "h1", "s1", 1, 2, 100, false), None);
        assert_eq!(fresh_scope(actor(), &admitted, "h1", "s1", 1, 1, 10, false), None);
        assert_eq!(fresh_scope(actor(), &admitted, "h1", "s1", 1, 1, 100, true), None);
        let mut stale = actor();
        stale.has_inventory_read = false;
        assert_eq!(fresh_scope(stale, &admitted, "h1", "s1", 1, 1, 100, false), None);
    }

    #[test]
    fn holding_scope_nulls_branch_and_department_ids() {
        let (branch_id, department_id) = projected_ids(
            WorkScopeKind::Holding,
            Some("b1".to_string()),
            Some("d1".to_string()),
        );
        assert_eq!(branch_id, None);
        assert_eq!(department_id, None);
        let mut holding_actor = actor();
        holding_actor.branch_id = branch_id;
        holding_actor.department_id = department_id;
        assert!(scope_ok(&holding_actor, &admitted()));
        let (branch_id, department_id) = projected_ids(
            WorkScopeKind::Branch,
            Some("b1".to_string()),
            Some("d1".to_string()),
        );
        assert_eq!(branch_id, Some("b1".to_string()));
        assert_eq!(department_id, Some("d1".to_string()));
    }

    #[test]
    fn fresh_assignment_scope_must_match_admitted_scope() {
        let holding = admitted();
        assert!(scope_binding_ok(WorkScopeKind::Holding, None, &holding));
        assert!(!scope_binding_ok(
            WorkScopeKind::Holding,
            Some("b1"),
            &holding
        ));
        assert!(!scope_binding_ok(
            WorkScopeKind::Branch,
            Some("b1"),
            &holding
        ));
        let mut branch = admitted();
        branch.branch_id = Some("b1".to_string());
        branch.org_wide = false;
        branch.assignment_scope = WorkScopeKind::Branch;
        branch.assignment_scope_node_id = Some("b1".to_string());
        assert!(scope_binding_ok(WorkScopeKind::Branch, Some("b1"), &branch));
        assert!(!scope_binding_ok(WorkScopeKind::Holding, None, &branch));
        assert!(!scope_binding_ok(WorkScopeKind::Branch, Some("b2"), &branch));
        assert!(!scope_binding_ok(WorkScopeKind::Branch, None, &branch));
    }

    #[test]
    fn wrong_target_fails_closed() {
        let mut movement = admitted();
        movement.target.record_type = "movement".to_string();
        assert_eq!(
            admitted_branch(&movement, "h1", "c1").unwrap_err().code,
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(availability_target(), admitted().target);
    }
}
