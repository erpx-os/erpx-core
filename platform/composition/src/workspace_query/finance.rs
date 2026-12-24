use super::*;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_finance_server::public::downstream_reads::ReadFacts;
use erpx_finance_server::public::finance_invoice_read::{
    lock_finance_invoice_read_sources, read_invoice_by_id,
};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;

pub trait FinanceReadFactsPort: Send + Sync {
    fn facts<'a>(
        &'a self,
        admitted: &'a Admitted,
        connection: &'a mut PgConnection,
    ) -> Fut<'a, ReadFacts>;
}

pub trait FinancePermissionPort: Send + Sync {
    fn permission<'a>(
        &'a self,
        admitted: &'a Admitted,
        permission: &'a str,
    ) -> Fut<'a, bool>;
}

pub const FINANCE_READ: &str = "finance.read";
pub const MODULE_FINANCE_READ: &str = "module.finance.read";

fn grants(actor: &TrustedActor, admitted: &Admitted, permission: &str) -> bool {
    matches!(permission, FINANCE_READ | MODULE_FINANCE_READ)
        && actor.permissions.contains(permission)
        && actor.user_id == admitted.user_id
        && actor.holding_id == admitted.holding_id
        && actor.company_id == admitted.company_id
        && actor.branch_id == admitted.branch_id
        && actor.department_id == admitted.department_id
        && actor.org_wide == admitted.org_wide
        && actor.session_id == admitted.session_id
        && actor.identity_version == admitted.identity_version
        && actor.assignment_id == admitted.assignment_id
        && actor.assignment_version == admitted.assignment_version
        && actor.assignment_scope == admitted.assignment_scope
        && actor.assignment_scope_node_id == admitted.assignment_scope_node_id
        && actor.expires_at > admitted.prepared_at
        && actor.roles.len() == admitted.roles.len()
        && admitted.roles.iter().all(|role| actor.roles.contains(role))
}

pub struct FinanceWorkContextPermissionPort {
    actor: TrustedActor,
}

impl FinanceWorkContextPermissionPort {
    pub fn scoped(
        holding: &HoldingId,
        current: &AuthorizedWorkContext,
    ) -> Result<Self, BusinessError> {
        let mut actor = TrustedActor::from_context(current)?;
        if current.holding_id() != holding
            || current.require_permission(FINANCE_READ).is_err()
            || current.require_permission(MODULE_FINANCE_READ).is_err()
        {
            actor.permissions.remove(FINANCE_READ);
            actor.permissions.remove(MODULE_FINANCE_READ);
        }
        Ok(Self { actor })
    }
}

impl FinancePermissionPort for FinanceWorkContextPermissionPort {
    fn permission<'a>(
        &'a self,
        admitted: &'a Admitted,
        permission: &'a str,
    ) -> Fut<'a, bool> {
        Box::pin(async move { Ok(grants(&self.actor, admitted, permission)) })
    }
}

async fn require_permissions(
    port: &dyn FinancePermissionPort,
    admitted: &Admitted,
) -> Result<(), BusinessError> {
    for permission in [FINANCE_READ, MODULE_FINANCE_READ] {
        if !port.permission(admitted, permission).await? {
            return Err(record_denied());
        }
    }
    Ok(())
}

pub struct PgFinanceReadFacts {
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<dyn Clock + Send + Sync>,
    mode: PackageEnforcementMode,
    permissions: Arc<dyn FinancePermissionPort>,
}

impl PgFinanceReadFacts {
    pub fn new(
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<dyn Clock + Send + Sync>,
        mode: PackageEnforcementMode,
        permissions: Arc<dyn FinancePermissionPort>,
    ) -> Self {
        Self {
            catalogue,
            clock,
            mode,
            permissions,
        }
    }
}

fn tx_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => owner_down(),
    }
}

fn facts_scope(admitted: &Admitted) -> Result<(), BusinessError> {
    super::assignment::validate_assignment(admitted)?;
    if admitted.assignment_scope != WorkScopeKind::Holding
        || admitted.branch_id.is_some()
        || admitted.department_id.is_some()
        || !admitted.org_wide
    {
        return Err(record_denied());
    }
    Ok(())
}

impl FinanceReadFactsPort for PgFinanceReadFacts {
    fn facts<'a>(
        &'a self,
        admitted: &'a Admitted,
        connection: &'a mut PgConnection,
    ) -> Fut<'a, ReadFacts> {
        Box::pin(async move {
            facts_scope(admitted)?;
            require_permissions(&*self.permissions, admitted).await?;
            let holding =
                HoldingId::new(admitted.holding_id.clone()).map_err(|_| record_denied())?;
            let company =
                CompanyId::new(admitted.company_id.clone()).map_err(|_| record_denied())?;
            lock_commercial_authority_sources(&mut *connection)
                .await
                .map_err(tx_error)?;
            lock_finance_invoice_read_sources(&mut *connection)
                .await
                .map_err(tx_error)?;
            if self.mode == PackageEnforcementMode::Disabled {
                return Ok(ReadFacts {
                    has_permission: true,
                    purchased: false,
                    enforcement_disabled: true,
                });
            }
            let mut denied = None;
            for capability in ["finance.accounting", "finance.sales-posting"] {
                let inspection = PgCompanyPurchaseReader::new(
                    holding.clone(),
                    company.clone(),
                    &mut *connection,
                    &self.catalogue,
                )
                .inspect(
                    &PurchaseRequest {
                        capabilities: vec![capability.into()],
                        purpose: CapabilityPurpose::History,
                        mode: self.mode,
                    },
                    self.clock.now(),
                )
                .await
                .map_err(tx_error)?;
                match inspection.require_allowed() {
                    Ok(_) => {
                        return Ok(ReadFacts {
                            has_permission: true,
                            purchased: true,
                            enforcement_disabled: false,
                        });
                    }
                    Err(error) => denied.get_or_insert(error),
                };
            }
            Err(denied.unwrap_or_else(record_denied))
        })
    }
}

pub struct FinanceOwnerQuery {
    pool: DatabasePool,
    facts: Arc<dyn FinanceReadFactsPort>,
}

impl FinanceOwnerQuery {
    pub fn new(pool: DatabasePool, facts: Arc<dyn FinanceReadFactsPort>) -> Self {
        Self { pool, facts }
    }

    pub fn for_pool(
        pool: DatabasePool,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<dyn Clock + Send + Sync>,
        mode: PackageEnforcementMode,
        permissions: Arc<dyn FinancePermissionPort>,
    ) -> Self {
        Self::new(
            pool,
            Arc::new(PgFinanceReadFacts::new(
                catalogue,
                clock,
                mode,
                permissions,
            )),
        )
    }

    pub fn scoped(
        pool: DatabasePool,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<dyn Clock + Send + Sync>,
        mode: PackageEnforcementMode,
        holding: &HoldingId,
        current: &AuthorizedWorkContext,
    ) -> Result<Self, BusinessError> {
        let permissions = FinanceWorkContextPermissionPort::scoped(holding, current)?;
        Ok(Self::for_pool(
            pool,
            catalogue,
            clock,
            mode,
            Arc::new(permissions),
        ))
    }

    pub fn target() -> Target {
        Target {
            app: "finance".to_owned(),
            module: "invoices".to_owned(),
            record_type: "invoice".to_owned(),
        }
    }
}

fn int_field(field: &str) -> bool {
    matches!(field, "total_minor" | "version")
}

fn text_field(field: &str) -> bool {
    matches!(
        field,
        "id" | "invoice_number" | "party_name" | "currency" | "status" | "kind" | "source_type"
    )
}

fn plan(admitted: &Admitted) -> Result<String, BusinessError> {
    if admitted.target != FinanceOwnerQuery::target()
        || !valid_id(&admitted.user_id)
        || !valid_id(&admitted.holding_id)
        || !valid_id(&admitted.session_id)
        || admitted.roles.len() > MAX_ROLES
        || admitted.roles.iter().any(|role| !valid_id(role))
    {
        return Err(invalid());
    }
    if admitted.agg.is_some() {
        return Err(agg_denied());
    }
    if !admitted.sorts.is_empty() {
        return Err(field_denied());
    }
    if admitted.limit == 0 || admitted.limit > MAX_LIMIT {
        return Err(invalid());
    }
    if admitted.offset > MAX_OFFSET {
        return Err(invalid());
    }
    if admitted.branch_id.is_some() || admitted.department_id.is_some() {
        return Err(record_denied());
    }
    if admitted.prepared_at <= 0 {
        return Err(expired());
    }
    if admitted.identity_version < 0 || admitted.record_version < 0 {
        return Err(invalid());
    }
    if !valid_id(&admitted.company_id) {
        return Err(invalid());
    }
    super::assignment::validate_assignment(admitted)?;
    match admitted.assignment_scope {
        WorkScopeKind::Holding => {}
        WorkScopeKind::Branch | WorkScopeKind::Department => return Err(record_denied()),
    }
    if admitted.fields.is_empty()
        || admitted
            .fields
            .iter()
            .any(|field| !int_field(&field.field) && !text_field(&field.field))
    {
        return Err(field_denied());
    }
    let projected: BTreeSet<&str> = admitted
        .fields
        .iter()
        .map(|field| field.field.as_str())
        .collect();
    if projected.len() != admitted.fields.len() {
        return Err(field_denied());
    }
    if admitted.filters.len() != 1 {
        return Err(field_denied());
    }
    let filter = &admitted.filters[0];
    if filter.field != "id" || filter.op != Op::Eq || filter.values.len() != 1 {
        return Err(field_denied());
    }
    match &filter.values[0] {
        Val::Text(id) if valid_id(id) => Ok(id.clone()),
        _ => Err(field_denied()),
    }
}

fn values(
    row: &Value,
    company: &str,
    invoice_id: &str,
    fields: &[FieldPlan],
) -> Result<BTreeMap<String, Val>, BusinessError> {
    let Some(row) = row.as_object() else {
        return Err(owner_down());
    };
    if row.get("id").and_then(|value| value.as_str()) != Some(invoice_id) {
        return Err(owner_down());
    }
    if row.get("company_id").and_then(|value| value.as_str()) != Some(company) {
        return Err(owner_down());
    }
    let mut out = BTreeMap::new();
    for field in fields {
        let name = &field.field;
        let Some(value) = row.get(name) else {
            return Err(owner_down());
        };
        let mapped = if int_field(name) {
            match value {
                Value::Null => Val::Null,
                Value::Number(number) => match number.as_i64() {
                    Some(minor) => Val::Int(minor),
                    None => return Err(owner_down()),
                },
                _ => return Err(owner_down()),
            }
        } else {
            match value {
                Value::Null => Val::Null,
                Value::String(text) => Val::Text(text.clone()),
                _ => return Err(owner_down()),
            }
        };
        if !field.masked && !mapped.valid() {
            return Err(owner_down());
        }
        out.insert(name.clone(), mapped);
    }
    Ok(out)
}

fn reply(
    row: &Value,
    company: &str,
    invoice_id: &str,
    fields: &[FieldPlan],
    offset: u32,
) -> Result<OwnerReply, BusinessError> {
    let mapped = values(row, company, invoice_id, fields)?;
    Ok(OwnerReply::Rows(if offset == 0 {
        vec![mapped]
    } else {
        Vec::new()
    }))
}

impl OwnerQuery for FinanceOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            let invoice_id = plan(admitted)?;
            let company = admitted.company_id.clone();
            let fields = admitted.fields.clone();
            let offset = admitted.offset;
            let run_admitted = admitted.clone();
            let run_company = company.clone();
            let run_invoice = invoice_id.clone();
            let port = self.facts.clone();
            let row = PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let port = port.clone();
                        let admitted = run_admitted.clone();
                        let company = run_company.clone();
                        let invoice_id = run_invoice.clone();
                        Box::pin(async move {
                            let facts = port.facts(&admitted, &mut *connection).await?;
                            let row = read_invoice_by_id(
                                &mut *connection,
                                &company,
                                &invoice_id,
                                &facts,
                            )
                            .await?;
                            Ok(row)
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            reply(&row, &company, &invoice_id, &fields, offset)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    struct FakePermissions {
        granted: Vec<String>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl FinancePermissionPort for FakePermissions {
        fn permission<'a>(
            &'a self,
            _admitted: &'a Admitted,
            permission: &'a str,
        ) -> Fut<'a, bool> {
            self.seen.lock().unwrap().push(permission.to_string());
            let granted = self.granted.iter().any(|value| value == permission);
            Box::pin(async move { Ok(granted) })
        }
    }

    fn gate(granted: &[&str]) -> (Result<(), BusinessError>, Vec<String>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = FakePermissions {
            granted: granted.iter().map(|value| value.to_string()).collect(),
            seen: seen.clone(),
        };
        let result = block_on(require_permissions(&port, &admitted()));
        let seen = seen.lock().unwrap().clone();
        (result, seen)
    }

    fn admitted() -> Admitted {
        Admitted {
            target: Target {
                app: "finance".to_string(),
                module: "invoices".to_string(),
                record_type: "invoice".to_string(),
            },
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".to_string(),
            roles: vec!["a".to_string()],
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: vec![
                FieldPlan {
                    field: "id".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "invoice_number".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "party_name".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "total_minor".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "currency".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "status".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "version".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "kind".to_string(),
                    masked: false,
                },
                FieldPlan {
                    field: "source_type".to_string(),
                    masked: false,
                },
            ],
            filters: vec![Filter {
                field: "id".to_string(),
                op: Op::Eq,
                values: vec![Val::Text("i1".to_string())],
            }],
            sorts: vec![],
            limit: 1,
            offset: 0,
            agg: None,
        }
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    fn row() -> Value {
        json!({
            "id": "i1",
            "company_id": "c1",
            "invoice_number": "INV-1",
            "party_name": "Acme",
            "total_minor": 1250,
            "currency": "USD",
            "status": "posted",
            "version": 3,
            "kind": "receivable",
            "source_type": Value::Null
        })
    }

    #[test]
    fn by_id_eq_filter_plans_invoice() {
        assert_eq!(plan(&admitted()).unwrap(), "i1");
    }

    #[test]
    fn aggregation_is_denied() {
        let mut admitted = admitted();
        admitted.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
    }

    #[test]
    fn sort_is_denied_and_offset_pages() {
        let fresh = admitted;
        let mut admitted = admitted();
        admitted.sorts = vec![Sort {
            field: "id".to_string(),
            descending: false,
        }];
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut admitted = fresh();
        admitted.offset = 1;
        assert_eq!(plan(&admitted).unwrap(), "i1");
        let mut admitted = fresh();
        admitted.offset = MAX_OFFSET;
        assert_eq!(plan(&admitted).unwrap(), "i1");
        let mut admitted = fresh();
        admitted.offset = MAX_OFFSET + 1;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn later_page_is_empty_and_owner_fence_still_applies() {
        let admitted = admitted();
        let OwnerReply::Rows(first) = reply(&row(), "c1", "i1", &admitted.fields, 0).unwrap()
        else {
            panic!("expected rows");
        };
        assert_eq!(first.len(), 1);
        let OwnerReply::Rows(later) = reply(&row(), "c1", "i1", &admitted.fields, 1).unwrap()
        else {
            panic!("expected rows");
        };
        assert!(later.is_empty());
        assert_eq!(
            code(reply(&row(), "c2", "i1", &admitted.fields, 1).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn branch_and_department_scope_are_denied() {
        let fresh = admitted;
        let mut admitted = admitted();
        admitted.branch_id = Some("b1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.department_id = Some("d1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn wrong_assignment_scope_is_denied() {
        let fresh = admitted;
        let mut admitted = admitted();
        admitted.assignment_id = String::new();
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.assignment_version = -1;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.assignment_scope_node_id = Some("b 1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.org_wide = false;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.assignment_scope = WorkScopeKind::Branch;
        admitted.assignment_scope_node_id = Some("b1".to_string());
        admitted.branch_id = Some("b1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut admitted = fresh();
        admitted.assignment_scope = WorkScopeKind::Department;
        admitted.assignment_scope_node_id = Some("d1".to_string());
        admitted.department_id = Some("d1".to_string());
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn unsupported_filters_are_denied() {
        let fresh = admitted;
        let mut admitted = admitted();
        admitted.filters = vec![];
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut admitted = fresh();
        admitted.filters[0].field = "status".to_string();
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut admitted = fresh();
        admitted.filters[0].op = Op::In;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut admitted = fresh();
        admitted.filters.push(Filter {
            field: "status".to_string(),
            op: Op::Eq,
            values: vec![Val::Text("posted".to_string())],
        });
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut admitted = fresh();
        admitted.filters[0].values = vec![Val::Int(7)];
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn stale_revision_is_denied() {
        let fresh = admitted;
        let mut admitted = admitted();
        admitted.prepared_at = 0;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_CONTEXT_EXPIRED"
        );
        let mut admitted = fresh();
        admitted.identity_version = -1;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut admitted = fresh();
        admitted.record_version = -1;
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn unsupported_field_is_denied() {
        let mut admitted = admitted();
        admitted.fields = vec![FieldPlan {
            field: "secret".to_string(),
            masked: false,
        }];
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn values_map_invoice_row() {
        let admitted = admitted();
        let mapped = values(&row(), "c1", "i1", &admitted.fields).unwrap();
        let mut expected = BTreeMap::new();
        expected.insert("id".to_string(), Val::Text("i1".to_string()));
        expected.insert(
            "invoice_number".to_string(),
            Val::Text("INV-1".to_string()),
        );
        expected.insert("party_name".to_string(), Val::Text("Acme".to_string()));
        expected.insert("total_minor".to_string(), Val::Int(1250));
        expected.insert("currency".to_string(), Val::Text("USD".to_string()));
        expected.insert("status".to_string(), Val::Text("posted".to_string()));
        expected.insert("version".to_string(), Val::Int(3));
        expected.insert("kind".to_string(), Val::Text("receivable".to_string()));
        expected.insert("source_type".to_string(), Val::Null);
        assert_eq!(mapped, expected);
    }

    #[test]
    fn wrong_company_or_id_fails_closed() {
        let admitted = admitted();
        assert_eq!(
            code(values(&row(), "c2", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(
            code(values(&row(), "c1", "i2", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let mut row = row();
        row.as_object_mut().unwrap().remove("company_id");
        assert_eq!(
            code(values(&row, "c1", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn type_mismatch_fails_closed() {
        let admitted = admitted();
        let fresh = row;
        let mut row = row();
        row["total_minor"] = json!("1250");
        assert_eq!(
            code(values(&row, "c1", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let mut row = fresh();
        row["total_minor"] = json!(12.5);
        assert_eq!(
            code(values(&row, "c1", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let mut row = fresh();
        row["currency"] = json!(7);
        assert_eq!(
            code(values(&row, "c1", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let mut row = fresh();
        row.as_object_mut().unwrap().remove("status");
        assert_eq!(
            code(values(&row, "c1", "i1", &admitted.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn wrong_target_and_identity_are_denied() {
        assert_eq!(FinanceOwnerQuery::target(), admitted().target);
        let mut wrong_app = admitted();
        wrong_app.target.app = "sales".to_string();
        assert_eq!(
            code(plan(&wrong_app).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wrong_record = admitted();
        wrong_record.target.record_type = "payment".to_string();
        assert_eq!(
            code(plan(&wrong_record).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_user = admitted();
        bad_user.user_id = "u 1".to_string();
        assert_eq!(
            code(plan(&bad_user).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_session = admitted();
        bad_session.session_id = String::new();
        assert_eq!(
            code(plan(&bad_session).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_role = admitted();
        bad_role.roles = vec!["bad role".to_string()];
        assert_eq!(
            code(plan(&bad_role).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn duplicate_field_is_denied() {
        let mut admitted = admitted();
        admitted.fields.push(FieldPlan {
            field: "id".to_string(),
            masked: false,
        });
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn facts_scope_denies_branch_assignment() {
        assert!(facts_scope(&admitted()).is_ok());
        let mut branch = admitted();
        branch.org_wide = false;
        branch.branch_id = Some("b1".to_string());
        branch.assignment_scope = WorkScopeKind::Branch;
        branch.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            code(facts_scope(&branch).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".to_string());
        assert_eq!(
            code(facts_scope(&holding_node).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn masked_oversized_text_passes_unmasked_fails_closed() {
        let mut row = row();
        row["party_name"] = json!("x".repeat(501));
        let mut masked = admitted();
        masked.fields = vec![FieldPlan {
            field: "party_name".to_string(),
            masked: true,
        }];
        assert!(values(&row, "c1", "i1", &masked.fields).is_ok());
        let mut unmasked = admitted();
        unmasked.fields = vec![FieldPlan {
            field: "party_name".to_string(),
            masked: false,
        }];
        assert_eq!(
            code(values(&row, "c1", "i1", &unmasked.fields).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn one_finance_permission_alone_is_denied_before_owner_read() {
        let (result, seen) = gate(&["finance.read"]);
        assert_eq!(code(result.unwrap_err()), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(seen, ["finance.read", "module.finance.read"]);
        let (result, seen) = gate(&["module.finance.read"]);
        assert_eq!(code(result.unwrap_err()), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(seen, ["finance.read"]);
        let (result, seen) = gate(&[]);
        assert_eq!(code(result.unwrap_err()), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(seen, ["finance.read"]);
    }

    #[test]
    fn both_finance_permissions_pass_gate() {
        let (result, seen) = gate(&["finance.read", "module.finance.read"]);
        assert!(result.is_ok());
        assert_eq!(seen, ["finance.read", "module.finance.read"]);
    }

    fn trusted() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: BTreeSet::from(["a".to_string()]),
            permissions: BTreeSet::from([FINANCE_READ.to_string(), MODULE_FINANCE_READ.to_string()]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn scoped_port(actor: TrustedActor) -> FinanceWorkContextPermissionPort {
        FinanceWorkContextPermissionPort { actor }
    }

    fn granted(port: &FinanceWorkContextPermissionPort, admitted: &Admitted, permission: &str) -> bool {
        block_on(port.permission(admitted, permission)).unwrap()
    }

    #[test]
    fn scoped_port_grants_both_permissions_for_matching_admitted() {
        let port = scoped_port(trusted());
        assert!(granted(&port, &admitted(), FINANCE_READ));
        assert!(granted(&port, &admitted(), MODULE_FINANCE_READ));
    }

    #[test]
    fn scoped_port_denies_stale_or_wrong_scope() {
        let port = scoped_port(trusted());
        let mut stale = admitted();
        stale.session_id = "s2".to_string();
        assert!(!granted(&port, &stale, FINANCE_READ));
        let mut wrong_company = admitted();
        wrong_company.company_id = "c2".to_string();
        assert!(!granted(&port, &wrong_company, FINANCE_READ));
        let mut reassigned = admitted();
        reassigned.assignment_version = 2;
        assert!(!granted(&port, &reassigned, FINANCE_READ));
        let mut revoked_role = admitted();
        revoked_role.roles = vec!["viewer".to_string()];
        assert!(!granted(&port, &revoked_role, FINANCE_READ));
        let mut expired = admitted();
        expired.prepared_at = 1000;
        assert!(!granted(&port, &expired, FINANCE_READ));
    }

    #[test]
    fn scoped_port_denies_missing_or_unknown_permission() {
        let mut narrowed = trusted();
        narrowed.permissions.remove(MODULE_FINANCE_READ);
        let port = scoped_port(narrowed);
        assert!(granted(&port, &admitted(), FINANCE_READ));
        assert!(!granted(&port, &admitted(), MODULE_FINANCE_READ));
        let port = scoped_port(trusted());
        assert!(!granted(&port, &admitted(), "finance.write"));
    }

    #[test]
    fn cleared_permissions_deny_both_finance_permissions() {
        let mut cleared = trusted();
        cleared.permissions.remove(FINANCE_READ);
        cleared.permissions.remove(MODULE_FINANCE_READ);
        let port = scoped_port(cleared);
        assert!(!granted(&port, &admitted(), FINANCE_READ));
        assert!(!granted(&port, &admitted(), MODULE_FINANCE_READ));
        let (result, seen) = gate(&[]);
        assert_eq!(code(result.unwrap_err()), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(seen, ["finance.read"]);
    }

    #[test]
    fn invalid_limit_is_denied() {
        for limit in [0, MAX_LIMIT + 1] {
            let mut admitted = admitted();
            admitted.limit = limit;
            assert_eq!(
                code(plan(&admitted).unwrap_err()),
                "WORKSPACE_QUERY_INVALID"
            );
        }
        let mut admitted = admitted();
        admitted.limit = MAX_LIMIT;
        assert!(plan(&admitted).is_ok());
    }

    #[test]
    fn amount_aggregates_and_denied_amount_fields_fail_closed() {
        for agg in [
            Agg {
                kind: AggKind::Sum,
                field: Some("total_minor".to_string()),
                group_by: None,
            },
            Agg {
                kind: AggKind::Min,
                field: Some("total_minor".to_string()),
                group_by: None,
            },
            Agg {
                kind: AggKind::Count,
                field: None,
                group_by: Some("currency".to_string()),
            },
        ] {
            let mut admitted = admitted();
            admitted.fields = vec![];
            admitted.agg = Some(agg);
            assert_eq!(
                code(plan(&admitted).unwrap_err()),
                "WORKSPACE_QUERY_AGGREGATE_DENIED"
            );
        }
        for field in ["subtotal_minor", "tax_minor", "outstanding_minor"] {
            let mut admitted = admitted();
            admitted.fields = vec![FieldPlan {
                field: field.to_string(),
                masked: false,
            }];
            assert_eq!(
                code(plan(&admitted).unwrap_err()),
                "WORKSPACE_QUERY_FIELD_DENIED"
            );
        }
        let mut filtered = admitted();
        filtered.filters = vec![Filter {
            field: "total_minor".to_string(),
            op: Op::Gt,
            values: vec![Val::Int(0)],
        }];
        assert_eq!(
            code(plan(&filtered).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "total_minor".to_string(),
            descending: true,
        }];
        assert_eq!(
            code(plan(&sorted).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn scoped_port_denies_identity_role_and_scope_drift() {
        let port = scoped_port(trusted());
        let mut identity = admitted();
        identity.identity_version = 2;
        assert!(!granted(&port, &identity, FINANCE_READ));
        let mut extra_role = admitted();
        extra_role.roles = vec!["a".to_string(), "viewer".to_string()];
        assert!(!granted(&port, &extra_role, FINANCE_READ));
        let mut no_role = admitted();
        no_role.roles = vec![];
        assert!(!granted(&port, &no_role, FINANCE_READ));
        let mut wrong_user = admitted();
        wrong_user.user_id = "u2".to_string();
        assert!(!granted(&port, &wrong_user, FINANCE_READ));
        let mut wrong_holding = admitted();
        wrong_holding.holding_id = "h2".to_string();
        assert!(!granted(&port, &wrong_holding, FINANCE_READ));
        let mut branch = admitted();
        branch.branch_id = Some("b1".to_string());
        assert!(!granted(&port, &branch, FINANCE_READ));
        let mut node = admitted();
        node.assignment_scope_node_id = Some("h1".to_string());
        assert!(!granted(&port, &node, FINANCE_READ));
        let mut reassigned = admitted();
        reassigned.assignment_id = "a2".to_string();
        assert!(!granted(&port, &reassigned, FINANCE_READ));
        let mut narrowed = admitted();
        narrowed.org_wide = false;
        assert!(!granted(&port, &narrowed, FINANCE_READ));
    }

    #[test]
    fn invalid_company_is_denied() {
        let mut admitted = admitted();
        admitted.company_id = "c 1".to_string();
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut admitted = self::admitted();
        admitted.company_id = String::new();
        assert_eq!(
            code(plan(&admitted).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
    }
}
