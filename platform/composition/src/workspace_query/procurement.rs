use super::*;
use erpx_commerce_server::public::commerce_overview::{
    CommerceOverviewScope, commerce_overview,
};
use erpx_finance_server::public::document_history::FinanceEnforcementMode;
use erpx_finance_server::public::native_r3_posting_prereq::PostingPrereqPurchasePort;
use erpx_identity_access_server::public::assignment::{
    AssignmentActor, AssignmentRepository, AssignmentRoleRow, AssignmentRow, PgIdentityAssignments,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, RecordId, UserId};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcurementAuthority {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub commerce_read: bool,
    pub order_kinds: Option<String>,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
}

pub trait ProcurementAuthorityPort: Send + Sync {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, ProcurementAuthority>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcurementActor {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub session_id: String,
    pub roles: Vec<String>,
    pub identity_version: i64,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
    pub expires_at: i64,
    pub commerce_read: bool,
}

fn procurement_actor_from_trusted(
    trusted: &TrustedActor,
    holding: &HoldingId,
) -> Result<ProcurementActor, BusinessError> {
    if trusted.holding_id != holding.as_str()
        || !trusted.permissions.contains(COMMERCE_READ)
    {
        return Err(record_denied());
    }
    Ok(ProcurementActor {
        user_id: trusted.user_id.clone(),
        holding_id: trusted.holding_id.clone(),
        company_id: trusted.company_id.clone(),
        branch_id: trusted.branch_id.clone(),
        department_id: trusted.department_id.clone(),
        org_wide: trusted.org_wide,
        session_id: trusted.session_id.clone(),
        roles: trusted.roles.iter().cloned().collect(),
        identity_version: trusted.identity_version,
        assignment_id: trusted.assignment_id.clone(),
        assignment_version: trusted.assignment_version,
        assignment_scope: trusted.assignment_scope,
        assignment_scope_node_id: trusted.assignment_scope_node_id.clone(),
        expires_at: trusted.expires_at,
        commerce_read: true,
    })
}

pub fn procurement_actor_from_context(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
) -> Result<ProcurementActor, BusinessError> {
    if current.holding_id() != holding {
        return Err(record_denied());
    }
    let trusted = TrustedActor::from_context(current)?;
    current
        .require_permission(COMMERCE_READ)
        .map_err(|_| record_denied())?;
    procurement_actor_from_trusted(&trusted, holding)
}

fn actor_matches(actor: &ProcurementActor, admitted: &Admitted) -> bool {
    actor.user_id == admitted.user_id
        && actor.holding_id == admitted.holding_id
        && actor.company_id == admitted.company_id
        && actor.branch_id == admitted.branch_id
        && actor.department_id == admitted.department_id
        && actor.org_wide == admitted.org_wide
        && actor.session_id == admitted.session_id
        && actor.roles == admitted.roles
        && actor.identity_version == admitted.identity_version
        && actor.assignment_id == admitted.assignment_id
        && actor.assignment_version == admitted.assignment_version
        && actor.assignment_scope == admitted.assignment_scope
        && actor.assignment_scope_node_id == admitted.assignment_scope_node_id
        && actor.expires_at > admitted.prepared_at
        && actor.commerce_read
}

pub trait ProcurementOverviewPort: Send + Sync {
    fn overview<'a>(&'a self, scope: &'a CommerceOverviewScope) -> Fut<'a, Value>;
}

pub struct PgProcurementOverview {
    pool: DatabasePool,
}

impl PgProcurementOverview {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ProcurementOverviewPort for PgProcurementOverview {
    fn overview<'a>(&'a self, scope: &'a CommerceOverviewScope) -> Fut<'a, Value> {
        let pool = self.pool.clone();
        let scope = scope.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let scope = scope.clone();
                    Box::pin(async move { commerce_overview(&mut *connection, &scope).await })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })
        })
    }
}

const COMMERCE_READ: &str = "commerce.read";

const CAPABILITIES: [&str; 3] = ["sales.quotes", "sales.orders", "supply.purchasing"];

const OVERVIEW_CAP: usize = 250;

fn authority_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error)
            if matches!(
                error.code,
                "PACKAGE_ENFORCEMENT_CONFIGURATION" | "PACKAGE_ENFORCEMENT_ENVIRONMENT"
            ) =>
        {
            error
        }
        PgTransactionError::Business(_) => record_denied(),
        PgTransactionError::Persistence(_) => owner_down(),
    }
}

fn scope_kind_of(value: &str) -> Result<WorkScopeKind, BusinessError> {
    match value {
        "holding" => Ok(WorkScopeKind::Holding),
        "branch" => Ok(WorkScopeKind::Branch),
        "department" => Ok(WorkScopeKind::Department),
        _ => Err(record_denied()),
    }
}

fn authority_from_facts(
    row: &AssignmentRow,
    roles: &[AssignmentRoleRow],
    role: &str,
    admitted: &Admitted,
    order_kinds: Option<String>,
) -> Result<ProcurementAuthority, BusinessError> {
    if !row.active
        || row.revoked_at.is_some()
        || row.validate_source().is_err()
        || row.id != admitted.assignment_id
        || row.user_id != admitted.user_id
        || row.company_id != admitted.company_id
        || row.role != role
        || row.version != admitted.assignment_version
        || row.identity_version != Some(admitted.identity_version)
        || row.scope_kind != admitted.assignment_scope.as_str()
        || row.scope_node_id != admitted.assignment_scope_node_id
    {
        return Err(record_denied());
    }
    let commerce_read = roles.iter().any(|r| {
        r.id == role
            && r.permissions.iter().any(|permission| permission == COMMERCE_READ)
    });
    let assignment_scope = scope_kind_of(&row.scope_kind)?;
    let branch_id = row.branch_id.clone();
    let department_id = if assignment_scope == WorkScopeKind::Department {
        row.scope_node_id.clone()
    } else {
        None
    };
    if branch_id
        .as_deref()
        .is_some_and(|branch| !valid_id(branch))
        || department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
        || (assignment_scope == WorkScopeKind::Branch
            && branch_id.as_deref() != admitted.branch_id.as_deref())
        || (assignment_scope == WorkScopeKind::Department
            && admitted.branch_id.is_some()
            && branch_id.as_deref() != admitted.branch_id.as_deref())
    {
        return Err(record_denied());
    }
    Ok(ProcurementAuthority {
        user_id: row.user_id.clone(),
        company_id: row.company_id.clone(),
        branch_id,
        department_id,
        org_wide: assignment_scope == WorkScopeKind::Holding,
        commerce_read,
        order_kinds,
        assignment_id: row.id.clone(),
        assignment_version: row.version,
        assignment_scope,
        assignment_scope_node_id: row.scope_node_id.clone(),
    })
}

fn denied<T>(value: Result<T, BusinessError>) -> Result<T, BusinessError> {
    value.map_err(|_| record_denied())
}

fn assignment_actor(
    admitted: &Admitted,
    role: &str,
    holding: &HoldingId,
) -> Result<AssignmentActor, BusinessError> {
    let record = |value: &Option<String>| {
        value
            .as_ref()
            .map(|v| RecordId::new(v.clone()))
            .transpose()
            .map_err(|_| record_denied())
    };
    Ok(AssignmentActor {
        user_id: denied(UserId::new(admitted.user_id.clone()))?,
        session_id: denied(RecordId::new(admitted.session_id.clone()))?,
        holding_id: holding.clone(),
        company_id: denied(CompanyId::new(admitted.company_id.clone()))?,
        branch_id: record(&admitted.branch_id)?,
        department_id: record(&admitted.department_id)?,
        assignment_id: denied(AssignmentId::new(admitted.assignment_id.clone()))?,
        scope_kind: admitted.assignment_scope.as_str().to_owned(),
        scope_node_id: record(&admitted.assignment_scope_node_id)?,
        role: Some(role.to_owned()),
        role_revision: None,
        assignment_version: Some(admitted.assignment_version),
        identity_version: Some(admitted.identity_version),
        authority_revision: None,
        permissions: Vec::new(),
        person_user_ids: Vec::new(),
        platform: false,
        emergency_until: None,
        expires_at: admitted.prepared_at,
    })
}

pub struct PgProcurementAuthority {
    pool: DatabasePool,
    holding: HoldingId,
    actor: ProcurementActor,
}

impl PgProcurementAuthority {
    pub fn scoped(
        pool: DatabasePool,
        holding: &HoldingId,
        current: &AuthorizedWorkContext,
    ) -> Result<Self, BusinessError> {
        let actor = procurement_actor_from_context(current, holding)?;
        Ok(Self {
            pool,
            holding: holding.clone(),
            actor,
        })
    }
}

impl ProcurementAuthorityPort for PgProcurementAuthority {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, ProcurementAuthority> {
        Box::pin(async move {
            if self.holding.as_str() != admitted.holding_id
                || !actor_matches(&self.actor, admitted)
            {
                return Err(record_denied());
            }
            let [role] = admitted.roles.as_slice() else {
                return Err(record_denied());
            };
            let role = role.clone();
            let admitted = admitted.clone();
            let holding = self.holding.clone();
            let mode = crate::commerce_invoicing::finance_enforcement_mode()?;
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let admitted = admitted.clone();
                        let role = role.clone();
                        let holding = holding.clone();
                        Box::pin(async move {
                            let actor = assignment_actor(&admitted, &role, &holding)?;
                            let mut repository = PgIdentityAssignments::new(&mut *connection);
                            let row = repository
                                .assignment_for_update(
                                    &actor,
                                    &admitted.assignment_id,
                                    admitted.prepared_at,
                                )
                                .await
                                .map_err(authority_error)?;
                            let Some(row) = row else {
                                return Err(PgTransactionError::Business(record_denied()));
                            };
                            let role_ids = vec![role.clone()];
                            let roles = repository
                                .workspace_roles(&actor, &role_ids)
                                .await
                                .map_err(authority_error)?;
                            drop(repository);
                            let order_kinds = if mode == FinanceEnforcementMode::Disabled {
                                None
                            } else {
                                let purchases =
                                    crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(
                                        holding.clone(),
                                    );
                                let accesses = purchases
                                    .read_purchased_accesses(
                                        &mut *connection,
                                        mode,
                                        &admitted.company_id,
                                        &CAPABILITIES,
                                    )
                                    .await
                                    .map_err(authority_error)?;
                                let kinds: Vec<&str> = [
                                    ("quote", "sales.quotes"),
                                    ("sales", "sales.orders"),
                                    ("purchase", "supply.purchasing"),
                                ]
                                .into_iter()
                                .filter(|(_, capability)| {
                                    accesses
                                        .get(*capability)
                                        .is_some_and(|access| access.history)
                                })
                                .map(|(kind, _)| kind)
                                .collect();
                                Some(kinds.join(","))
                            };
                            authority_from_facts(&row, &roles, &role, &admitted, order_kinds)
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(authority_error)
        })
    }
}

struct DenyProcurementAuthority(BusinessError);

impl ProcurementAuthorityPort for DenyProcurementAuthority {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, ProcurementAuthority> {
        let error = self.0.clone();
        Box::pin(async move { Err(error) })
    }
}

pub struct ProcurementOwnerQuery {
    overview: Arc<dyn ProcurementOverviewPort>,
    authority: Arc<dyn ProcurementAuthorityPort>,
}

const FIELDS: &[&str] = &[
    "id",
    "number",
    "state",
    "version",
    "party_name",
    "warehouse_id",
    "currency",
    "order_date",
    "due_date",
    "subtotal_minor",
    "tax_minor",
    "total_minor",
];

fn text_val(row: &Value, field: &str) -> Result<Val, BusinessError> {
    match row.get(field) {
        Some(Value::String(value)) => Ok(Val::Text(value.clone())),
        Some(Value::Null) | None => Ok(Val::Null),
        Some(_) => Err(owner_down()),
    }
}

fn int_val(row: &Value, field: &str) -> Result<Val, BusinessError> {
    match row.get(field) {
        Some(Value::Null) | None => Ok(Val::Null),
        Some(value) => {
            let number = value.as_number().ok_or_else(owner_down)?;
            if let Some(int) = number.as_i64() {
                return Ok(Val::Int(int));
            }
            if let Some(uint) = number.as_u64() {
                return i64::try_from(uint)
                    .map(Val::Int)
                    .map_err(|_| owner_down());
            }
            let float = number.as_f64().ok_or_else(owner_down)?;
            if float.is_finite()
                && float.fract() == 0.0
                && float >= -9223372036854775808.0
                && float < 9223372036854775808.0
            {
                return Ok(Val::Int(float as i64));
            }
            Err(owner_down())
        }
    }
}

fn total_val(row: &Value) -> Result<Val, BusinessError> {
    let subtotal = match int_val(row, "subtotal_minor")? {
        Val::Int(value) => value,
        _ => return Err(owner_down()),
    };
    let tax = match int_val(row, "tax_minor")? {
        Val::Int(value) => value,
        _ => return Err(owner_down()),
    };
    subtotal
        .checked_add(tax)
        .map(Val::Int)
        .ok_or_else(owner_down)
}

fn order_val(row: &Value, field: &str) -> Result<Val, BusinessError> {
    match field {
        "total_minor" => total_val(row),
        "version" | "subtotal_minor" | "tax_minor" => int_val(row, field),
        "id" | "number" | "state" | "party_name" | "warehouse_id" | "currency" | "order_date"
        | "due_date" => text_val(row, field),
        _ => Err(field_denied()),
    }
}

impl ProcurementOwnerQuery {
    pub fn new(
        overview: Arc<dyn ProcurementOverviewPort>,
        authority: Arc<dyn ProcurementAuthorityPort>,
    ) -> Self {
        Self {
            overview,
            authority,
        }
    }

    pub fn for_pool(pool: DatabasePool, authority: Arc<dyn ProcurementAuthorityPort>) -> Self {
        Self::new(Arc::new(PgProcurementOverview::new(pool)), authority)
    }

    pub fn target() -> Target {
        Target {
            app: "supply".to_owned(),
            module: "procurement".to_owned(),
            record_type: "purchase_order".to_owned(),
        }
    }

    pub fn registered(
        pool: DatabasePool,
        holding: &HoldingId,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let authority: Arc<dyn ProcurementAuthorityPort> =
            match PgProcurementAuthority::scoped(pool.clone(), holding, current) {
                Ok(authority) => Arc::new(authority),
                Err(error) if !current.has_permission(COMMERCE_READ) => {
                    Arc::new(DenyProcurementAuthority(error))
                }
                Err(error) => return Err(error),
            };
        Ok((
            Self::target(),
            Arc::new(Self::for_pool(pool, authority)),
        ))
    }
}

impl OwnerQuery for ProcurementOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            if admitted.target != Self::target()
                || admitted.record_version < 0
                || admitted.identity_version < 0
                || admitted.prepared_at <= 0
                || admitted.limit == 0
                || admitted.limit > MAX_LIMIT
                || admitted.offset > MAX_OFFSET
                || admitted.fields.is_empty()
                || admitted.fields.iter().any(|plan| !valid_field(&plan.field))
                || !valid_id(&admitted.user_id)
                || !valid_id(&admitted.holding_id)
                || !valid_id(&admitted.company_id)
                || !valid_id(&admitted.session_id)
                || admitted.roles.len() > MAX_ROLES
                || admitted.roles.iter().any(|role| !valid_id(role))
                || admitted
                    .branch_id
                    .as_deref()
                    .is_some_and(|branch| !valid_id(branch))
                || admitted
                    .department_id
                    .as_deref()
                    .is_some_and(|department| !valid_id(department))
            {
                return Err(invalid());
            }
            if admitted.agg.is_some() {
                return Err(agg_denied());
            }
            if !admitted.filters.is_empty() || !admitted.sorts.is_empty() {
                return Err(invalid());
            }
            if admitted
                .fields
                .iter()
                .any(|plan| !FIELDS.contains(&plan.field.as_str()))
            {
                return Err(field_denied());
            }
            super::assignment::validate_assignment(admitted)?;
            if admitted.assignment_scope == WorkScopeKind::Holding
                && (admitted.branch_id.is_some() || admitted.department_id.is_some())
            {
                return Err(record_denied());
            }
            let authority = self.authority.authority(admitted).await?;
            if authority.user_id != admitted.user_id
                || authority.company_id != admitted.company_id
                || authority.org_wide != admitted.org_wide
                || authority.assignment_id != admitted.assignment_id
                || authority.assignment_version != admitted.assignment_version
                || authority.assignment_scope != admitted.assignment_scope
                || authority.assignment_scope_node_id != admitted.assignment_scope_node_id
                || (admitted.branch_id.is_some()
                    && authority.branch_id.as_deref() != admitted.branch_id.as_deref())
                || (authority.department_id.is_some()
                    && authority.department_id.as_deref() != admitted.department_id.as_deref())
                || !authority.commerce_read
            {
                return Err(record_denied());
            }
            if let Some(kinds) = &authority.order_kinds {
                if !kinds.split(',').any(|kind| kind == "purchase") {
                    return Ok(OwnerReply::Rows(Vec::new()));
                }
            }
            let scope = CommerceOverviewScope {
                company_id: admitted.company_id.clone(),
                branch_id: if authority.org_wide {
                    admitted.branch_id.clone()
                } else {
                    authority
                        .branch_id
                        .clone()
                        .or_else(|| admitted.branch_id.clone())
                },
                department_id: if authority.org_wide {
                    admitted.department_id.clone()
                } else {
                    authority
                        .department_id
                        .clone()
                        .or_else(|| admitted.department_id.clone())
                },
                order_kinds: authority.order_kinds.clone(),
            };
            let overview = self.overview.overview(&scope).await?;
            let orders = overview
                .get("orders")
                .and_then(Value::as_array)
                .ok_or_else(owner_down)?;
            let parties = overview
                .get("parties")
                .and_then(Value::as_array)
                .ok_or_else(owner_down)?;
            let total = orders.len();
            let mut purchases: Vec<Value> = Vec::new();
            for order in orders {
                match order.get("company_id") {
                    Some(Value::String(company)) if company == &admitted.company_id => {}
                    Some(Value::String(_)) => return Err(record_denied()),
                    _ => return Err(owner_down()),
                }
                if let Some(branch) = &admitted.branch_id {
                    match order.get("branch_id") {
                        Some(Value::String(value)) if value == branch => {}
                        Some(Value::String(_)) | Some(Value::Null) => {
                            return Err(record_denied());
                        }
                        _ => return Err(owner_down()),
                    }
                }
                if let Some(department) = &admitted.department_id {
                    match order.get("department_id") {
                        Some(Value::String(value)) if value == department => {}
                        Some(Value::String(_)) | Some(Value::Null) => {
                            return Err(record_denied());
                        }
                        _ => return Err(owner_down()),
                    }
                }
                if !authority.org_wide {
                    if let Some(branch) = &authority.branch_id {
                        match order.get("branch_id") {
                            Some(Value::String(value)) if value == branch => {}
                            Some(Value::String(_)) | Some(Value::Null) => {
                                return Err(record_denied());
                            }
                            _ => return Err(owner_down()),
                        }
                    }
                    if let Some(department) = &authority.department_id {
                        match order.get("department_id") {
                            Some(Value::String(value)) if value == department => {}
                            Some(Value::String(_)) | Some(Value::Null) => {
                                return Err(record_denied());
                            }
                            _ => return Err(owner_down()),
                        }
                    }
                }
                if order.get("kind").and_then(Value::as_str) != Some("purchase") {
                    continue;
                }
                match order.get("created_at") {
                    Some(Value::String(value)) if !value.is_empty() => {}
                    _ => return Err(owner_down()),
                }
                match order.get("id") {
                    Some(Value::String(value)) if !value.is_empty() => {}
                    _ => return Err(owner_down()),
                }
                let party_id = match order.get("party_id") {
                    Some(Value::String(value)) => value,
                    _ => return Err(owner_down()),
                };
                let supplier = parties
                    .iter()
                    .find(|party| {
                        party.get("id").and_then(Value::as_str) == Some(party_id.as_str())
                    })
                    .ok_or_else(owner_down)?;
                match supplier.get("company_id") {
                    Some(Value::String(company)) if company == &admitted.company_id => {}
                    Some(Value::String(_)) => return Err(record_denied()),
                    _ => return Err(owner_down()),
                }
                match supplier.get("kind") {
                    Some(Value::String(kind)) if kind == "supplier" => {}
                    Some(Value::String(_)) => return Err(record_denied()),
                    _ => return Err(owner_down()),
                }
                match (order.get("party_name"), supplier.get("name")) {
                    (Some(Value::String(party_name)), Some(Value::String(name)))
                        if party_name == name => {}
                    _ => return Err(owner_down()),
                }
                purchases.push(order.clone());
            }
            if total > OVERVIEW_CAP {
                return Err(owner_down());
            }
            if total == OVERVIEW_CAP
                && admitted.offset as usize + admitted.limit as usize > purchases.len()
            {
                return Err(owner_down());
            }
            purchases.sort_by(|a, b| {
                let a_created = a.get("created_at").and_then(Value::as_str).unwrap_or("");
                let b_created = b.get("created_at").and_then(Value::as_str).unwrap_or("");
                let a_id = a.get("id").and_then(Value::as_str).unwrap_or("");
                let b_id = b.get("id").and_then(Value::as_str).unwrap_or("");
                b_created.cmp(a_created).then_with(|| b_id.cmp(a_id))
            });
            let mut rows = Vec::new();
            for order in purchases
                .iter()
                .skip(admitted.offset as usize)
                .take(admitted.limit as usize)
            {
                let mut row = BTreeMap::new();
                for plan in &admitted.fields {
                    let value = order_val(order, &plan.field)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn authority() -> ProcurementAuthority {
        ProcurementAuthority {
            user_id: "u1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            commerce_read: true,
            order_kinds: Some("quote,sales,purchase".to_owned()),
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
        }
    }

    fn stamp(id: &str) -> String {
        let digits: String = id.chars().filter(|value| value.is_ascii_digit()).collect();
        let number: i64 = digits.parse().unwrap_or(0);
        format!("2026-01-{:02}T00:00:00Z", (28 - number).max(1))
    }

    fn order(id: &str, kind: &str, company: &str) -> Value {
        json!({
            "id": id,
            "created_at": stamp(id),
            "company_id": company,
            "party_id": "p1",
            "branch_id": "b1",
            "department_id": Value::Null,
            "kind": kind,
            "number": "PO-1",
            "state": "draft",
            "version": 3,
            "party_name": "Supplier A",
            "warehouse_id": "w1",
            "currency": "USD",
            "order_date": "2026-01-02",
            "due_date": "2026-01-09",
            "subtotal_minor": 1250,
            "tax_minor": 88
        })
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: ProcurementOwnerQuery::target(),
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

    struct FakeOverview {
        value: Value,
        calls: Arc<AtomicUsize>,
        seen: Arc<Mutex<Option<CommerceOverviewScope>>>,
    }

    impl ProcurementOverviewPort for FakeOverview {
        fn overview<'a>(&'a self, scope: &'a CommerceOverviewScope) -> Fut<'a, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.seen.lock().unwrap() = Some(scope.clone());
            let value = self.value.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    struct FakePort {
        authority: ProcurementAuthority,
    }

    impl ProcurementAuthorityPort for FakePort {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, ProcurementAuthority> {
            let authority = self.authority.clone();
            Box::pin(async move { Ok(authority) })
        }
    }

    fn owner(
        mut value: Value,
        authority: ProcurementAuthority,
    ) -> (ProcurementOwnerQuery, Arc<AtomicUsize>) {
        if value.get("parties").is_none() {
            value["parties"] = json!([{
                "id": "p1",
                "company_id": "c1",
                "kind": "supplier",
                "name": "Supplier A"
            }]);
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let overview = Arc::new(FakeOverview {
            value,
            calls: calls.clone(),
            seen: Arc::new(Mutex::new(None)),
        });
        (
            ProcurementOwnerQuery::new(overview, Arc::new(FakePort { authority })),
            calls,
        )
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn projects_purchase_rows_and_applies_limit() {
        let (owner, calls) = owner(
            json!({"orders": [
                order("o1", "purchase", "c1"),
                order("o2", "sales", "c1"),
                order("o3", "purchase", "c1")
            ]}),
            authority(),
        );
        let mut admitted = admitted(vec![
            ("id", false),
            ("party_name", false),
            ("subtotal_minor", false),
            ("total_minor", false),
            ("version", true),
        ]);
        admitted.limit = 1;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o1".to_owned()));
        assert_eq!(rows[0]["party_name"], Val::Text("Supplier A".to_owned()));
        assert_eq!(rows[0]["subtotal_minor"], Val::Int(1250));
        assert_eq!(rows[0]["total_minor"], Val::Int(1338));
        assert_eq!(rows[0]["version"], Val::Int(3));
    }

    #[test]
    fn paginated_requery_returns_page_and_rechecks_authority() {
        let (owner, _calls) = owner(
            json!({"orders": [
                order("o1", "purchase", "c1"),
                order("o2", "purchase", "c1"),
                order("o3", "purchase", "c1")
            ]}),
            authority(),
        );
        let mut page = admitted(vec![("id", false), ("total_minor", false)]);
        page.limit = 1;
        page.offset = 1;
        let reply = block_on(owner.query(&page)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o2".to_owned()));
        assert_eq!(rows[0]["total_minor"], Val::Int(1338));
        let mut beyond = admitted(vec![("id", false)]);
        beyond.limit = 1;
        beyond.offset = 3;
        let reply = block_on(owner.query(&beyond)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert!(rows.is_empty());
        let mut stale = authority();
        stale.assignment_version = 2;
        let (owner, calls) = self::owner(
            json!({"orders": [order("o1", "purchase", "c1")]}),
            stale,
        );
        let error = block_on(owner.query(&page)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (owner, _calls) = self::owner(
            json!({"orders": [
                order("o1", "purchase", "c2"),
                order("o2", "purchase", "c1")
            ]}),
            authority(),
        );
        let error = block_on(owner.query(&page)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn equal_created_at_ties_break_by_id_descending() {
        let (owner, _calls) = owner(
            json!({"orders": [
                order("oa", "purchase", "c1"),
                order("ob", "purchase", "c1")
            ]}),
            authority(),
        );
        let reply = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], Val::Text("ob".to_owned()));
        assert_eq!(rows[1]["id"], Val::Text("oa".to_owned()));
    }

    #[test]
    fn truncated_universe_offset_beyond_purchases_is_rejected() {
        let orders: Vec<Value> = (1..=250)
            .map(|index| order(&format!("o{index}"), "purchase", "c1"))
            .collect();
        let (owner, _calls) = owner(json!({"orders": orders}), authority());
        let mut beyond = admitted(vec![("id", false)]);
        beyond.limit = 10;
        beyond.offset = 250;
        assert_eq!(
            code(block_on(owner.query(&beyond)).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let mut first = admitted(vec![("id", false)]);
        first.limit = 10;
        let reply = block_on(owner.query(&first)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 10);
    }

    #[test]
    fn capped_short_page_is_rejected() {
        let mut orders: Vec<Value> = (1..=249)
            .map(|index| order(&format!("o{index}"), "sales", "c1"))
            .collect();
        orders.push(order("o250", "purchase", "c1"));
        let (owner, _calls) = owner(json!({"orders": orders}), authority());
        let mut short = admitted(vec![("id", false)]);
        short.limit = 10;
        assert_eq!(
            code(block_on(owner.query(&short)).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let orders: Vec<Value> = (1..=250)
            .map(|index| order(&format!("o{index}"), "purchase", "c1"))
            .collect();
        let (owner, _calls) = self::owner(json!({"orders": orders}), authority());
        let mut tail = admitted(vec![("id", false)]);
        tail.limit = 100;
        tail.offset = 200;
        assert_eq!(
            code(block_on(owner.query(&tail)).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn over_cap_universe_is_rejected() {
        let orders: Vec<Value> = (1..=251)
            .map(|index| order(&format!("o{index}"), "purchase", "c1"))
            .collect();
        let (owner, _calls) = owner(json!({"orders": orders}), authority());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn deny_authority_port_denies_per_query_without_overview() {
        let calls = Arc::new(AtomicUsize::new(0));
        let overview = Arc::new(FakeOverview {
            value: json!({"orders": [order("o1", "purchase", "c1")]}),
            calls: calls.clone(),
            seen: Arc::new(Mutex::new(None)),
        });
        let owner = ProcurementOwnerQuery::new(
            overview,
            Arc::new(DenyProcurementAuthority(record_denied())),
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn enforcement_configuration_error_is_not_masked_as_denial() {
        let error = authority_error(PgTransactionError::Business(BusinessError::new(
            super::super::FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_CONFIGURATION",
            "Package enforcement is unavailable.",
        )));
        assert_eq!(code(error), "PACKAGE_ENFORCEMENT_CONFIGURATION");
        let denied = authority_error(PgTransactionError::Business(record_denied()));
        assert_eq!(code(denied), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn enforcement_disabled_kinds_include_purchase_rows() {
        let mut authority = authority();
        authority.order_kinds = None;
        let (owner, calls) = owner(
            json!({"orders": [order("o1", "purchase", "c1")]}),
            authority,
        );
        let reply = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn purchase_outside_order_kinds_returns_empty_without_overview() {
        let mut authority = authority();
        authority.order_kinds = Some("quote,sales".to_owned());
        let (owner, calls) = owner(
            json!({"orders": [order("o1", "purchase", "c1")]}),
            authority,
        );
        let reply = block_on(owner.query(&admitted(vec![
            ("id", false),
            ("party_name", false),
            ("warehouse_id", false),
            ("subtotal_minor", false),
            ("tax_minor", false),
        ])))
        .unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert!(rows.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_commerce_read_and_wrong_company_fail_before_overview() {
        let mut denied = authority();
        denied.commerce_read = false;
        let (q, c) = owner(json!({"orders": []}), denied);
        let error = block_on(q.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let mut wrong = authority();
        wrong.company_id = "c2".to_owned();
        let (owner, calls) = owner(json!({"orders": []}), wrong);
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_or_scope_fails_before_overview() {
        let mut wrong_id = authority();
        wrong_id.assignment_id = "a2".to_owned();
        let (q, c) = owner(json!({"orders": []}), wrong_id);
        let error = block_on(q.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let mut wrong_scope = authority();
        wrong_scope.assignment_scope = WorkScopeKind::Holding;
        wrong_scope.assignment_scope_node_id = None;
        let (q, c) = owner(json!({"orders": []}), wrong_scope);
        let error = block_on(q.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let mut wrong_wide = authority();
        wrong_wide.org_wide = true;
        let (q, c) = owner(json!({"orders": []}), wrong_wide);
        let error = block_on(q.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let (q, c) = owner(json!({"orders": []}), authority());
        let mut wrong_node = admitted(vec![("id", false)]);
        wrong_node.assignment_scope_node_id = Some("b9".to_owned());
        let error = block_on(q.query(&wrong_node)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let (owner, calls) = owner(json!({"orders": []}), authority());
        let mut wrong_version = admitted(vec![("id", false)]);
        wrong_version.assignment_version = 2;
        let error = block_on(owner.query(&wrong_version)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn foreign_company_row_fails_closed() {
        let (owner, _calls) = owner(
            json!({"orders": [order("o1", "purchase", "c2")]}),
            authority(),
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn foreign_branch_row_fails_closed() {
        let mut row = order("o1", "purchase", "c1");
        row["branch_id"] = json!("b2");
        let (owner, _calls) = owner(json!({"orders": [row]}), authority());
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn foreign_department_row_fails_closed() {
        let mut authority = authority();
        authority.assignment_scope = WorkScopeKind::Department;
        authority.assignment_scope_node_id = Some("d1".to_owned());
        authority.department_id = Some("d1".to_owned());
        let mut row = order("o1", "purchase", "c1");
        row["department_id"] = json!("d2");
        let (owner, _calls) = owner(json!({"orders": [row]}), authority);
        let mut admitted = admitted(vec![("id", false)]);
        admitted.branch_id = None;
        admitted.department_id = Some("d1".to_owned());
        admitted.assignment_scope = WorkScopeKind::Department;
        admitted.assignment_scope_node_id = Some("d1".to_owned());
        let error = block_on(owner.query(&admitted)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
    }

    #[test]
    fn foreign_fact_branch_and_null_fact_rows_fail_closed() {
        let mut authority = authority();
        authority.assignment_scope = WorkScopeKind::Department;
        authority.assignment_scope_node_id = Some("d1".to_owned());
        authority.department_id = Some("d1".to_owned());
        let mut admitted = admitted(vec![("id", false)]);
        admitted.branch_id = None;
        admitted.department_id = Some("d1".to_owned());
        admitted.assignment_scope = WorkScopeKind::Department;
        admitted.assignment_scope_node_id = Some("d1".to_owned());
        let mut foreign_branch = order("o1", "purchase", "c1");
        foreign_branch["branch_id"] = json!("b2");
        foreign_branch["department_id"] = json!("d1");
        let (owner, _calls) = owner(
            json!({"orders": [foreign_branch]}),
            authority.clone(),
        );
        assert_eq!(
            code(block_on(owner.query(&admitted)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut null_branch = order("o1", "purchase", "c1");
        null_branch["branch_id"] = Value::Null;
        null_branch["department_id"] = json!("d1");
        let (owner, _calls) = self::owner(json!({"orders": [null_branch]}), authority.clone());
        assert_eq!(
            code(block_on(owner.query(&admitted)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let null_department = order("o1", "purchase", "c1");
        let (owner, _calls) = self::owner(json!({"orders": [null_department]}), authority.clone());
        assert_eq!(
            code(block_on(owner.query(&admitted)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut valid = order("o1", "purchase", "c1");
        valid["department_id"] = json!("d1");
        let (owner, _calls) = self::owner(json!({"orders": [valid]}), authority);
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("o1".to_owned()));
    }

    #[test]
    fn authority_branch_department_mismatch_denies_and_scope_projects_authority() {
        fn scoped(
            value: Value,
            authority: ProcurementAuthority,
        ) -> (ProcurementOwnerQuery, Arc<AtomicUsize>, Arc<Mutex<Option<CommerceOverviewScope>>>) {
            let calls = Arc::new(AtomicUsize::new(0));
            let seen = Arc::new(Mutex::new(None));
            let overview = Arc::new(FakeOverview {
                value,
                calls: calls.clone(),
                seen: seen.clone(),
            });
            (
                ProcurementOwnerQuery::new(overview, Arc::new(FakePort { authority })),
                calls,
                seen,
            )
        }
        let parties = json!([{
            "id": "p1",
            "company_id": "c1",
            "kind": "supplier",
            "name": "Supplier A"
        }]);
        let mut wrong_branch = authority();
        wrong_branch.branch_id = Some("b2".to_owned());
        let (q, calls, seen) = scoped(
            json!({"orders": [], "parties": parties.clone()}),
            wrong_branch,
        );
        assert_eq!(
            code(block_on(q.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(seen.lock().unwrap().is_none());
        let mut wrong_department = authority();
        wrong_department.assignment_scope = WorkScopeKind::Department;
        wrong_department.assignment_scope_node_id = Some("d2".to_owned());
        wrong_department.department_id = Some("d2".to_owned());
        wrong_department.branch_id = None;
        let (q, calls, seen) = scoped(
            json!({"orders": [], "parties": parties.clone()}),
            wrong_department,
        );
        let mut department = admitted(vec![("id", false)]);
        department.branch_id = None;
        department.department_id = Some("d1".to_owned());
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_owned());
        assert_eq!(
            code(block_on(q.query(&department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(seen.lock().unwrap().is_none());
        let expected_kinds = authority().order_kinds.clone();
        let (q, calls, seen) = scoped(
            json!({"orders": [order("o1", "purchase", "c1")], "parties": parties.clone()}),
            authority(),
        );
        let reply = block_on(q.query(&admitted(vec![("id", false)]))).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            Some(CommerceOverviewScope {
                company_id: "c1".to_owned(),
                branch_id: Some("b1".to_owned()),
                department_id: None,
                order_kinds: expected_kinds.clone(),
            })
        );
        let mut dept_authority = authority();
        dept_authority.assignment_scope = WorkScopeKind::Department;
        dept_authority.assignment_scope_node_id = Some("d1".to_owned());
        dept_authority.department_id = Some("d1".to_owned());
        let mut dept_row = order("o1", "purchase", "c1");
        dept_row["department_id"] = json!("d1");
        let (q, calls, seen) = scoped(
            json!({"orders": [dept_row], "parties": parties}),
            dept_authority,
        );
        let reply = block_on(q.query(&department)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            Some(CommerceOverviewScope {
                company_id: "c1".to_owned(),
                branch_id: Some("b1".to_owned()),
                department_id: Some("d1".to_owned()),
                order_kinds: expected_kinds,
            })
        );
    }

    #[test]
    fn department_scope_links_overview_to_authority_branch() {
        fn scoped(
            value: Value,
            authority: ProcurementAuthority,
        ) -> (ProcurementOwnerQuery, Arc<Mutex<Option<CommerceOverviewScope>>>) {
            let seen = Arc::new(Mutex::new(None));
            let overview = Arc::new(FakeOverview {
                value,
                calls: Arc::new(AtomicUsize::new(0)),
                seen: seen.clone(),
            });
            (
                ProcurementOwnerQuery::new(overview, Arc::new(FakePort { authority })),
                seen,
            )
        }
        let parties = json!([{
            "id": "p1",
            "company_id": "c1",
            "kind": "supplier",
            "name": "Supplier A"
        }]);
        let mut dept_authority = authority();
        dept_authority.assignment_scope = WorkScopeKind::Department;
        dept_authority.assignment_scope_node_id = Some("d1".to_owned());
        dept_authority.department_id = Some("d1".to_owned());
        let mut dept_row = order("o1", "purchase", "c1");
        dept_row["department_id"] = json!("d1");
        let (q, seen) = scoped(
            json!({"orders": [dept_row], "parties": parties.clone()}),
            dept_authority,
        );
        let mut department = admitted(vec![("id", false)]);
        department.branch_id = None;
        department.department_id = Some("d1".to_owned());
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_owned());
        let reply = block_on(q.query(&department)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        let scope_seen = seen.lock().unwrap().clone().unwrap();
        assert_eq!(scope_seen.branch_id.as_deref(), Some("b1"));
        assert_eq!(scope_seen.department_id.as_deref(), Some("d1"));
        let mut holding_authority = authority();
        holding_authority.assignment_scope = WorkScopeKind::Holding;
        holding_authority.assignment_scope_node_id = None;
        holding_authority.org_wide = true;
        let mut wide_row = order("o1", "purchase", "c1");
        wide_row["branch_id"] = json!("b9");
        wide_row["department_id"] = json!("d9");
        let (q, seen) = scoped(
            json!({"orders": [wide_row], "parties": parties}),
            holding_authority,
        );
        let mut wide = admitted(vec![("id", false)]);
        wide.branch_id = None;
        wide.department_id = None;
        wide.org_wide = true;
        wide.assignment_scope = WorkScopeKind::Holding;
        wide.assignment_scope_node_id = None;
        let reply = block_on(q.query(&wide)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        let scope_seen = seen.lock().unwrap().clone().unwrap();
        assert_eq!(scope_seen.branch_id, None);
        assert_eq!(scope_seen.department_id, None);
    }

    #[test]
    fn holding_with_branch_or_department_fails_before_overview() {
        let mut authority = authority();
        authority.assignment_scope = WorkScopeKind::Holding;
        authority.assignment_scope_node_id = None;
        authority.branch_id = None;
        authority.org_wide = true;
        let (owner, calls) = owner(
            json!({"orders": [order("o1", "purchase", "c1")]}),
            authority.clone(),
        );
        let mut branch = admitted(vec![("id", false)]);
        branch.assignment_scope = WorkScopeKind::Holding;
        branch.assignment_scope_node_id = None;
        branch.org_wide = true;
        assert_eq!(
            code(block_on(owner.query(&branch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department = branch.clone();
        department.branch_id = None;
        department.department_id = Some("d1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut wide = branch.clone();
        wide.branch_id = None;
        let mut row = order("o1", "purchase", "c1");
        row["branch_id"] = json!("b9");
        row["department_id"] = json!("d9");
        let (owner, calls) = self::owner(json!({"orders": [row]}), authority);
        let reply = block_on(owner.query(&wide)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn foreign_supplier_purchase_row_fails_closed() {
        let mut row = order("o1", "purchase", "c1");
        row["party_id"] = json!("p9");
        let (q, _calls) = owner(json!({"orders": [row]}), authority());
        let error = block_on(q.query(&admitted(vec![("party_name", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        let customer = json!({
            "orders": [order("o1", "purchase", "c1")],
            "parties": [{"id": "p1", "company_id": "c1", "kind": "customer", "name": "Supplier A"}]
        });
        let (q, _calls) = owner(customer, authority());
        let error = block_on(q.query(&admitted(vec![("party_name", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let foreign = json!({
            "orders": [order("o1", "purchase", "c1")],
            "parties": [{"id": "p1", "company_id": "c2", "kind": "supplier", "name": "Supplier A"}]
        });
        let (q, _calls) = owner(foreign, authority());
        let error = block_on(q.query(&admitted(vec![("party_name", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut late = order("o2", "purchase", "c1");
        late["party_id"] = json!("p9");
        let (q, _calls) = owner(
            json!({"orders": [order("o1", "purchase", "c1"), late]}),
            authority(),
        );
        let mut limited = admitted(vec![("id", false)]);
        limited.limit = 1;
        let error = block_on(q.query(&limited)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        let mut third = order("o4", "purchase", "c1");
        third["party_id"] = json!("p9");
        let (q, _calls) = owner(
            json!({"orders": [order("o1", "purchase", "c1"), order("o3", "purchase", "c1"), third]}),
            authority(),
        );
        let mut limited = admitted(vec![("id", false)]);
        limited.limit = 1;
        let error = block_on(q.query(&limited)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
    }

    #[test]
    fn mirrored_incoherent_holding_scope_fails_before_overview() {
        let mut auth = authority();
        auth.assignment_scope = WorkScopeKind::Holding;
        auth.assignment_scope_node_id = None;
        let (q, c) = owner(json!({"orders": []}), auth);
        let mut adm = admitted(vec![("id", false)]);
        adm.assignment_scope = WorkScopeKind::Holding;
        adm.assignment_scope_node_id = None;
        adm.org_wide = false;
        let error = block_on(q.query(&adm)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(c.load(Ordering::SeqCst), 0);
        let mut authority = authority();
        authority.assignment_scope = WorkScopeKind::Holding;
        authority.assignment_scope_node_id = Some("b1".to_owned());
        let (owner, calls) = owner(json!({"orders": []}), authority);
        let mut admitted = admitted(vec![("id", false)]);
        admitted.assignment_scope = WorkScopeKind::Holding;
        admitted.assignment_scope_node_id = Some("b1".to_owned());
        admitted.org_wide = true;
        let error = block_on(owner.query(&admitted)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn unsupported_field_filter_sort_and_agg_fail_closed() {
        let (owner, calls) = owner(json!({"orders": []}), authority());
        let error = block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "id".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("o1".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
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
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_revision_and_wrong_target_fail_closed() {
        let (owner, calls) = owner(json!({"orders": []}), authority());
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

    fn assignment_row() -> AssignmentRow {
        AssignmentRow {
            id: "a1".to_owned(),
            user_id: "u1".to_owned(),
            role: "r1".to_owned(),
            modules_json: "[]".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            valid_from: 0,
            valid_until: 1_000_000,
            revoked_at: None,
            version: 1,
            scope_kind: "branch".to_owned(),
            scope_node_id: Some("b1".to_owned()),
            parent_id: None,
            source: "manual".to_owned(),
            source_id: None,
            identity_status: Some("active".to_owned()),
            login_policy: Some("local".to_owned()),
            person_id: None,
            connection_id: None,
            identity_version: Some(1),
            group_name: None,
            mapping_connection_id: None,
            directory_enabled: None,
            observed_at: None,
            connection_status: None,
            active: true,
        }
    }

    fn role_row() -> AssignmentRoleRow {
        AssignmentRoleRow {
            id: "r1".to_owned(),
            name: "buyer".to_owned(),
            company_id: "c1".to_owned(),
            revision: 1,
            built_in: false,
            permissions: vec!["commerce.read".to_owned()],
            grantable_permissions: Vec::new(),
            scopes: Vec::new(),
            status: "active".to_owned(),
        }
    }

    #[test]
    fn stale_or_revoked_assignment_row_is_denied() {
        let admitted = admitted(vec![("id", false)]);
        let fresh = authority_from_facts(
            &assignment_row(),
            &[role_row()],
            "r1",
            &admitted,
            Some("purchase".to_owned()),
        )
        .unwrap();
        assert!(fresh.commerce_read);
        assert!(!fresh.org_wide);
        assert_eq!(fresh.assignment_version, 1);
        assert_eq!(fresh.assignment_scope, WorkScopeKind::Branch);
        let mut stale = assignment_row();
        stale.version = 2;
        assert_eq!(
            code(
                authority_from_facts(&stale, &[role_row()], "r1", &admitted, None)
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut revoked = assignment_row();
        revoked.revoked_at = Some(50);
        assert_eq!(
            code(
                authority_from_facts(&revoked, &[role_row()], "r1", &admitted, None)
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut inactive = assignment_row();
        inactive.active = false;
        assert_eq!(
            code(
                authority_from_facts(&inactive, &[role_row()], "r1", &admitted, None)
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn assignment_row_branch_mismatch_is_denied() {
        let admitted = admitted(vec![("id", false)]);
        let mut wrong_branch = assignment_row();
        wrong_branch.branch_id = Some("b2".to_owned());
        assert_eq!(
            code(
                authority_from_facts(&wrong_branch, &[role_row()], "r1", &admitted, None)
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department_admitted = self::admitted(vec![("id", false)]);
        department_admitted.department_id = Some("d1".to_owned());
        department_admitted.assignment_scope = WorkScopeKind::Department;
        department_admitted.assignment_scope_node_id = Some("d1".to_owned());
        let mut department_row = assignment_row();
        department_row.scope_kind = "department".to_owned();
        department_row.scope_node_id = Some("d1".to_owned());
        department_row.branch_id = Some("b2".to_owned());
        assert_eq!(
            code(
                authority_from_facts(
                    &department_row,
                    &[role_row()],
                    "r1",
                    &department_admitted,
                    None
                )
                .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        department_admitted.branch_id = None;
        let facts = authority_from_facts(
            &department_row,
            &[role_row()],
            "r1",
            &department_admitted,
            None,
        )
        .unwrap();
        assert_eq!(facts.branch_id.as_deref(), Some("b2"));
        assert_eq!(facts.department_id.as_deref(), Some("d1"));
        assert!(!facts.org_wide);
    }

    fn trusted() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            session_id: "s1".to_owned(),
            roles: BTreeSet::from(["r1".to_owned()]),
            permissions: BTreeSet::from([COMMERCE_READ.to_owned()]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
        }
    }

    #[test]
    fn context_actor_maps_scope_and_denies_stale_or_wrong_scope() {
        let admitted = admitted(vec![("id", false)]);
        let holding = HoldingId::new("h1").unwrap();
        let actor = procurement_actor_from_trusted(&trusted(), &holding).unwrap();
        assert!(actor.commerce_read);
        assert!(!actor.org_wide);
        assert_eq!(actor.holding_id, "h1");
        assert_eq!(actor.roles, vec!["r1".to_owned()]);
        assert!(actor_matches(&actor, &admitted));
        let mut unpermitted = trusted();
        unpermitted.permissions.clear();
        assert_eq!(
            code(procurement_actor_from_trusted(&unpermitted, &holding).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_holding = trusted();
        wrong_holding.holding_id = "h2".to_owned();
        assert_eq!(
            code(procurement_actor_from_trusted(&wrong_holding, &holding).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(
            code(
                procurement_actor_from_trusted(&trusted(), &HoldingId::new("h2").unwrap())
                    .unwrap_err()
            ),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wide = actor.clone();
        wide.org_wide = true;
        assert!(!actor_matches(&wide, &admitted));
        let mut expired = actor.clone();
        expired.expires_at = admitted.prepared_at;
        assert!(!actor_matches(&expired, &admitted));
        let mut wrong_node = actor.clone();
        wrong_node.assignment_scope_node_id = Some("b9".to_owned());
        assert!(!actor_matches(&wrong_node, &admitted));
        let mut wrong_session = actor;
        wrong_session.session_id = "s2".to_owned();
        assert!(!actor_matches(&wrong_session, &admitted));
    }

    #[test]
    fn holding_scope_actor_binds_org_wide() {
        let holding = HoldingId::new("h1").unwrap();
        let mut trusted = trusted();
        trusted.branch_id = None;
        trusted.org_wide = true;
        trusted.assignment_scope = WorkScopeKind::Holding;
        trusted.assignment_scope_node_id = None;
        let actor = procurement_actor_from_trusted(&trusted, &holding).unwrap();
        assert!(actor.org_wide);
        let mut admitted = admitted(vec![("id", false)]);
        admitted.branch_id = None;
        admitted.org_wide = true;
        admitted.assignment_scope = WorkScopeKind::Holding;
        admitted.assignment_scope_node_id = None;
        assert!(actor_matches(&actor, &admitted));
        admitted.org_wide = false;
        assert!(!actor_matches(&actor, &admitted));
    }
}
