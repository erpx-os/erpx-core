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

fn authority_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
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
    Ok(ProcurementAuthority {
        user_id: row.user_id.clone(),
        company_id: row.company_id.clone(),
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
                            let mode = crate::commerce_invoicing::finance_enforcement_mode()?;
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

fn order_val(row: &Value, field: &str) -> Result<Val, BusinessError> {
    match field {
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
        let authority = PgProcurementAuthority::scoped(pool.clone(), holding, current)?;
        Ok((
            Self::target(),
            Arc::new(Self::for_pool(pool, Arc::new(authority))),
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
            if !admitted.filters.is_empty() || !admitted.sorts.is_empty() || admitted.offset != 0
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
            super::assignment::validate_assignment(admitted)?;
            let authority = self.authority.authority(admitted).await?;
            if authority.user_id != admitted.user_id
                || authority.company_id != admitted.company_id
                || authority.org_wide != admitted.org_wide
                || authority.assignment_id != admitted.assignment_id
                || authority.assignment_version != admitted.assignment_version
                || authority.assignment_scope != admitted.assignment_scope
                || authority.assignment_scope_node_id != admitted.assignment_scope_node_id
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
                branch_id: admitted.branch_id.clone(),
                department_id: admitted.department_id.clone(),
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
            let mut rows = Vec::new();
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
                if order.get("kind").and_then(Value::as_str) != Some("purchase") {
                    continue;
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
                if rows.len() >= admitted.limit as usize {
                    continue;
                }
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
            org_wide: false,
            commerce_read: true,
            order_kinds: Some("quote,sales,purchase".to_owned()),
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
        }
    }

    fn order(id: &str, kind: &str, company: &str) -> Value {
        json!({
            "id": id,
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
    }

    impl ProcurementOverviewPort for FakeOverview {
        fn overview<'a>(&'a self, _scope: &'a CommerceOverviewScope) -> Fut<'a, Value> {
            self.calls.fetch_add(1, Ordering::SeqCst);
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
        assert_eq!(rows[0]["version"], Val::Int(3));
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
    fn unsupported_field_filter_sort_offset_and_agg_fail_closed() {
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
        let mut offset = admitted(vec![("id", false)]);
        offset.offset = 1;
        assert_eq!(
            code(block_on(owner.query(&offset)).unwrap_err()),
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
