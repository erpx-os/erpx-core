use super::*;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use super::support::{PgSupportSourceVisibility, SupportSourceVisibility};
use erpx_support_server::public::support_ticket_read::{
    SupportReadScope, SupportTicketWorkspaceRow, read_ticket_workspace,
};
use sqlx::PgConnection;

pub trait ServiceAuthorityPort: Send + Sync {
    fn scope<'a>(
        &'a self,
        admitted: &'a Admitted,
        connection: &'a mut PgConnection,
    ) -> Fut<'a, SupportReadScope>;
    fn source_visible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        scope: &'a SupportReadScope,
        raw: Option<&'a str>,
    ) -> Fut<'a, bool>;
}

const FRESH_SCOPE_SQL: &str = "SELECT role,version,scope_kind,scope_node_id,iam_assignment_active(id,$4) AND iam_principal_active(user_id,company_id,$4) AS active,iam_role_allows(role,company_id,'support.read'),iam_role_allows(role,company_id,'records.read'),iam_role_allows(role,company_id,'support.create'),iam_role_allows(role,company_id,'support.work'),iam_role_allows(role,company_id,'support.manage'),iam_role_allows(role,company_id,'commerce.read') FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3";

type FreshScope = (
    String,
    i64,
    String,
    Option<String>,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
    bool,
);

#[derive(Clone, Debug)]
struct FreshScopeFacts {
    role: String,
    version: i64,
    scope_kind: WorkScopeKind,
    scope_node_id: Option<String>,
    active: bool,
    support_read: bool,
    records_read: bool,
    support_create: bool,
    support_work: bool,
    support_manage: bool,
    commerce_read: bool,
}

fn scope_kind_of(raw: &str) -> Option<WorkScopeKind> {
    match raw {
        "holding" => Some(WorkScopeKind::Holding),
        "branch" => Some(WorkScopeKind::Branch),
        "department" => Some(WorkScopeKind::Department),
        _ => None,
    }
}

fn checked_scope(admitted: &Admitted, fresh: &FreshScopeFacts) -> Option<SupportReadScope> {
    if !fresh.active
        || fresh.version != admitted.assignment_version
        || !valid_id(&fresh.role)
        || !admitted.roles.iter().any(|role| role == &fresh.role)
        || fresh.scope_kind != admitted.assignment_scope
        || fresh.scope_node_id != admitted.assignment_scope_node_id
    {
        return None;
    }
    Some(SupportReadScope {
        company_id: CompanyId::new(admitted.company_id.clone()).ok()?,
        branch_id: admitted.branch_id.clone(),
        department_id: admitted.department_id.clone(),
        user_id: admitted.user_id.clone(),
        assignment_id: admitted.assignment_id.clone(),
        role: fresh.role.clone(),
        support_read: fresh.support_read,
        records_read: fresh.records_read,
        support_create: fresh.support_create,
        support_work: fresh.support_work,
        support_manage: fresh.support_manage,
        commerce_read: fresh.commerce_read,
    })
}

pub struct PgServiceAuthority<C: Clock + Send + Sync + 'static> {
    clock: Arc<C>,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl<C: Clock + Send + Sync + 'static> PgServiceAuthority<C> {
    pub fn new(
        clock: Arc<C>,
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
    ) -> Self {
        Self {
            clock,
            holding,
            catalogue,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> ServiceAuthorityPort for PgServiceAuthority<C> {
    fn scope<'a>(
        &'a self,
        admitted: &'a Admitted,
        connection: &'a mut PgConnection,
    ) -> Fut<'a, SupportReadScope> {
        Box::pin(async move {
            let row: Option<FreshScope> = sqlx::query_as(FRESH_SCOPE_SQL)
                .bind(&admitted.assignment_id)
                .bind(&admitted.user_id)
                .bind(&admitted.company_id)
                .bind(self.clock.now().get())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| owner_down())?;
            let Some((
                role,
                version,
                kind_raw,
                scope_node_id,
                active,
                support_read,
                records_read,
                support_create,
                support_work,
                support_manage,
                commerce_read,
            )) = row
            else {
                return Err(record_denied());
            };
            let Some(scope_kind) = scope_kind_of(&kind_raw) else {
                return Err(record_denied());
            };
            let fresh = FreshScopeFacts {
                role,
                version,
                scope_kind,
                scope_node_id,
                active,
                support_read,
                records_read,
                support_create,
                support_work,
                support_manage,
                commerce_read,
            };
            checked_scope(admitted, &fresh).ok_or_else(record_denied)
        })
    }

    fn source_visible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        scope: &'a SupportReadScope,
        raw: Option<&'a str>,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            PgSupportSourceVisibility::new(
                self.holding.clone(),
                self.catalogue.clone(),
                self.clock.clone(),
            )
            .source_visible(connection, scope, raw)
            .await
        })
    }
}

pub struct ServiceOwnerQuery<C: Clock + Send + Sync + 'static> {
    pool: DatabasePool,
    holding: HoldingId,
    company: CompanyId,
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<C>,
    authority: Arc<dyn ServiceAuthorityPort>,
}

const FIELDS: [&str; 13] = [
    "id",
    "title",
    "issue",
    "status",
    "due_date",
    "owner_id",
    "version",
    "updated_at",
    "source_kind",
    "resolution",
    "owner_name",
    "customer_name",
    "order_number",
];

fn ticket_target() -> Target {
    Target {
        app: "support".to_owned(),
        module: "support".to_owned(),
        record_type: "ticket".to_owned(),
    }
}

fn text(value: &Option<String>) -> Val {
    value.clone().map_or(Val::Null, Val::Text)
}

fn row_val(row: &SupportTicketWorkspaceRow, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(row.id.clone()),
        "title" => Val::Text(row.title.clone()),
        "issue" => text(&row.issue),
        "status" => Val::Text(row.status.clone()),
        "due_date" => text(&row.due_date),
        "owner_id" => text(&row.owner_id),
        "version" => Val::Int(row.version),
        "updated_at" => Val::Int(row.updated_at),
        "source_kind" => Val::Text(row.source_kind.clone()),
        "resolution" => text(&row.resolution),
        "owner_name" => text(&row.owner_name),
        "customer_name" => text(&row.customer_name),
        "order_number" => text(&row.order_number),
        _ => return Err(field_denied()),
    })
}

fn row_values(
    row: &SupportTicketWorkspaceRow,
    fields: &[FieldPlan],
) -> Result<BTreeMap<String, Val>, BusinessError> {
    let mut out = BTreeMap::new();
    for plan in fields {
        let value = row_val(row, &plan.field)?;
        if !plan.masked && !value.valid() {
            return Err(owner_down());
        }
        out.insert(plan.field.clone(), value);
    }
    Ok(out)
}

fn scope_ok(scope: &SupportReadScope, admitted: &Admitted) -> bool {
    (scope.support_read || scope.records_read)
        && valid_id(&scope.assignment_id)
        && scope.assignment_id == admitted.assignment_id
        && valid_id(&scope.user_id)
        && valid_id(&scope.role)
        && scope.branch_id.as_deref().is_none_or(valid_id)
        && scope.department_id.as_deref().is_none_or(valid_id)
        && scope.company_id.as_str() == admitted.company_id
        && scope.user_id == admitted.user_id
        && admitted.roles.iter().any(|role| role == &scope.role)
        && scope.branch_id == admitted.branch_id
        && scope.department_id == admitted.department_id
}

fn plan(
    admitted: &Admitted,
    holding: &HoldingId,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    if admitted.target != ticket_target() {
        return Err(invalid());
    }
    if admitted.agg.is_some() {
        return Err(agg_denied());
    }
    if admitted.holding_id != holding.as_str() || admitted.company_id != company.as_str() {
        return Err(record_denied());
    }
    if admitted.record_version < 1 {
        return Err(record_denied());
    }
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
        || admitted
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
    {
        return Err(invalid());
    }
    super::assignment::validate_assignment(admitted)?;
    if matches!(admitted.assignment_scope, WorkScopeKind::Holding)
        && (admitted.branch_id.is_some() || admitted.department_id.is_some())
    {
        return Err(record_denied());
    }
    if !admitted.filters.is_empty() || admitted.offset != 0 {
        return Err(invalid());
    }
    let sort_ok = admitted.sorts.is_empty()
        || (admitted.sorts.len() == 1
            && admitted.sorts[0].field == "updated_at"
            && admitted.sorts[0].descending
            && admitted
                .fields
                .iter()
                .any(|field| field.field == "updated_at"));
    if !sort_ok {
        return Err(invalid());
    }
    if admitted.limit == 0 || admitted.limit > MAX_LIMIT {
        return Err(invalid());
    }
    if admitted.fields.is_empty() || admitted.fields.len() > MAX_FIELDS {
        return Err(invalid());
    }
    let projected: BTreeSet<&str> = admitted
        .fields
        .iter()
        .map(|field| field.field.as_str())
        .collect();
    if projected.len() != admitted.fields.len() {
        return Err(invalid());
    }
    if !projected.iter().all(|field| FIELDS.contains(field)) {
        return Err(field_denied());
    }
    Ok(())
}

impl<C: Clock + Send + Sync + 'static> ServiceOwnerQuery<C> {
    pub fn new(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        authority: Arc<dyn ServiceAuthorityPort>,
    ) -> Self {
        Self {
            pool,
            holding,
            company,
            catalogue,
            clock,
            authority,
        }
    }

    pub fn for_pool(
        pool: DatabasePool,
        holding: HoldingId,
        company: CompanyId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
    ) -> Self {
        let authority = Arc::new(PgServiceAuthority::new(
            clock.clone(),
            holding.clone(),
            catalogue.clone(),
        ));
        Self::new(pool, holding, company, catalogue, clock, authority)
    }

    pub fn target() -> Target {
        ticket_target()
    }
}

impl<C: Clock + Send + Sync + 'static> OwnerQuery for ServiceOwnerQuery<C> {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            plan(admitted, &self.holding, &self.company)?;
            let holding = self.holding.clone();
            let company = self.company.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let authority = self.authority.clone();
            let run_admitted = admitted.clone();
            let rows = PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let authority = authority.clone();
                        let admitted = run_admitted.clone();
                        Box::pin(async move {
                            lock_commercial_authority_sources(&mut *connection).await?;
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding,
                                company.clone(),
                                &mut *connection,
                                &catalogue,
                            );
                            reader
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["support.tickets".to_string()],
                                        purpose: CapabilityPurpose::History,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    clock.now(),
                                )
                                .await?
                                .require_allowed()?;
                            drop(reader);
                            let scope = authority.scope(&admitted, &mut *connection).await?;
                            if !scope_ok(&scope, &admitted) {
                                return Err(PgTransactionError::Business(record_denied()));
                            }
                            let read = read_ticket_workspace(&mut *connection, &scope).await?;
                            let mut visible = Vec::with_capacity(read.len());
                            for row in read {
                                if authority
                                    .source_visible(
                                        &mut *connection,
                                        &scope,
                                        row.source_record_json.as_deref(),
                                    )
                                    .await?
                                {
                                    visible.push(row);
                                }
                            }
                            Ok(visible)
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            let mut out = Vec::new();
            for row in rows.iter().take(admitted.limit as usize) {
                out.push(row_values(row, &admitted.fields)?);
            }
            Ok(OwnerReply::Rows(out))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(admitted: &Admitted) -> Result<(), BusinessError> {
        plan(
            admitted,
            &HoldingId::new("h1").unwrap(),
            &CompanyId::new("c1").unwrap(),
        )
    }

    fn admitted() -> Admitted {
        Admitted {
            target: ticket_target(),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["r1".to_owned()],
            identity_version: 1,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: ["id", "title", "version", "updated_at"]
                .into_iter()
                .map(|field| FieldPlan {
                    field: field.to_owned(),
                    masked: false,
                })
                .collect(),
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    fn scope() -> SupportReadScope {
        SupportReadScope {
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: None,
            department_id: None,
            user_id: "u1".to_owned(),
            assignment_id: "a1".to_owned(),
            role: "r1".to_owned(),
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: false,
            support_manage: false,
            commerce_read: false,
        }
    }

    fn row() -> SupportTicketWorkspaceRow {
        SupportTicketWorkspaceRow {
            id: "t1".to_owned(),
            title: "Desk".to_owned(),
            status: "open".to_owned(),
            due_date: None,
            owner_id: Some("u2".to_owned()),
            version: 3,
            updated_at: 42,
            source_kind: "manual".to_owned(),
            source_record_json: None,
            issue: Some("Broken".to_owned()),
            resolution: None,
            owner_name: Some("Ann".to_owned()),
            customer_name: None,
            order_number: None,
        }
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn valid_plan_and_updated_at_desc_sort_pass() {
        assert!(check(&admitted()).is_ok());
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "updated_at".to_owned(),
            descending: true,
        }];
        assert!(check(&sorted).is_ok());
    }

    #[test]
    fn wrong_target_holding_company_and_stale_revision_fail_closed() {
        let mut wrong_target = admitted();
        wrong_target.target.record_type = "incident".to_owned();
        assert_eq!(code(check(&wrong_target).unwrap_err()), "WORKSPACE_QUERY_INVALID");
        let mut wrong_holding = admitted();
        wrong_holding.holding_id = "h2".to_owned();
        assert_eq!(
            code(check(&wrong_holding).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_company = admitted();
        wrong_company.company_id = "c2".to_owned();
        assert_eq!(
            code(check(&wrong_company).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = admitted();
        stale.record_version = 0;
        assert_eq!(
            code(check(&stale).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn agg_filter_bad_sorts_offset_and_limit_fail_closed() {
        let mut agg = admitted();
        agg.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(
            code(check(&agg).unwrap_err()),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let mut filtered = admitted();
        filtered.filters = vec![Filter {
            field: "status".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("open".to_owned())],
        }];
        assert_eq!(code(check(&filtered).unwrap_err()), "WORKSPACE_QUERY_INVALID");
        for sorts in [
            vec![Sort {
                field: "updated_at".to_owned(),
                descending: false,
            }],
            vec![Sort {
                field: "title".to_owned(),
                descending: true,
            }],
            vec![
                Sort {
                    field: "updated_at".to_owned(),
                    descending: true,
                },
                Sort {
                    field: "title".to_owned(),
                    descending: true,
                },
            ],
        ] {
            let mut sorted = admitted();
            sorted.sorts = sorts;
            assert_eq!(code(check(&sorted).unwrap_err()), "WORKSPACE_QUERY_INVALID");
        }
        let mut unprojected_sort = admitted();
        unprojected_sort.fields = vec![FieldPlan {
            field: "id".to_owned(),
            masked: false,
        }];
        unprojected_sort.sorts = vec![Sort {
            field: "updated_at".to_owned(),
            descending: true,
        }];
        assert_eq!(
            code(check(&unprojected_sort).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut offset = admitted();
        offset.offset = 1;
        assert_eq!(code(check(&offset).unwrap_err()), "WORKSPACE_QUERY_INVALID");
        let mut no_limit = admitted();
        no_limit.limit = 0;
        assert_eq!(code(check(&no_limit).unwrap_err()), "WORKSPACE_QUERY_INVALID");
    }

    #[test]
    fn unknown_and_source_json_fields_fail_closed() {
        for field in ["salary", "source_record_json"] {
            let mut unknown = admitted();
            unknown.fields = vec![FieldPlan {
                field: field.to_owned(),
                masked: false,
            }];
            assert_eq!(
                code(check(&unknown).unwrap_err()),
                "WORKSPACE_QUERY_FIELD_DENIED"
            );
        }
        assert_eq!(
            code(row_val(&row(), "source_record_json").unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn scope_must_match_admitted_user_company_role_and_nodes() {
        let base = admitted();
        assert!(scope_ok(&scope(), &base));
        let mut wrong_user = scope();
        wrong_user.user_id = "u2".to_owned();
        assert!(!scope_ok(&wrong_user, &base));
        let mut wrong_company = scope();
        wrong_company.company_id = CompanyId::new("c2").unwrap();
        assert!(!scope_ok(&wrong_company, &base));
        let mut wrong_role = scope();
        wrong_role.role = "r2".to_owned();
        assert!(!scope_ok(&wrong_role, &base));
        let mut blank_assignment = scope();
        blank_assignment.assignment_id = String::new();
        assert!(!scope_ok(&blank_assignment, &base));
        let mut branched = admitted();
        branched.org_wide = false;
        branched.branch_id = Some("b1".to_owned());
        assert!(!scope_ok(&scope(), &branched));
        let mut narrowed = scope();
        narrowed.branch_id = Some("b1".to_owned());
        assert!(scope_ok(&narrowed, &branched));
        let mut narrowed_org = scope();
        narrowed_org.branch_id = Some("b9".to_owned());
        assert!(!scope_ok(&narrowed_org, &base));
        let mut narrowed_dept = scope();
        narrowed_dept.department_id = Some("d9".to_owned());
        assert!(!scope_ok(&narrowed_dept, &base));
    }

    #[test]
    fn scope_without_support_or_records_read_is_denied() {
        let admitted = admitted();
        let mut denied = scope();
        denied.support_read = false;
        denied.records_read = false;
        assert!(!scope_ok(&denied, &admitted));
        let mut records_only = scope();
        records_only.support_read = false;
        records_only.records_read = true;
        assert!(scope_ok(&records_only, &admitted));
    }

    fn fresh() -> FreshScopeFacts {
        FreshScopeFacts {
            role: "r1".to_owned(),
            version: 1,
            scope_kind: WorkScopeKind::Holding,
            scope_node_id: None,
            active: true,
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: false,
            support_manage: false,
            commerce_read: false,
        }
    }

    #[test]
    fn fresh_scope_enforces_assignment_kind_node_version_role_and_active() {
        let base = admitted();
        assert!(checked_scope(&base, &fresh()).is_some());
        let mut stale = fresh();
        stale.version = 2;
        assert!(checked_scope(&base, &stale).is_none());
        let mut inactive = fresh();
        inactive.active = false;
        assert!(checked_scope(&base, &inactive).is_none());
        let mut wrong_kind = fresh();
        wrong_kind.scope_kind = WorkScopeKind::Branch;
        wrong_kind.scope_node_id = Some("b1".to_owned());
        assert!(checked_scope(&base, &wrong_kind).is_none());
        let mut wrong_role = fresh();
        wrong_role.role = "r2".to_owned();
        assert!(checked_scope(&base, &wrong_role).is_none());
        assert!(scope_kind_of("holding") == Some(WorkScopeKind::Holding));
        assert!(scope_kind_of("branch") == Some(WorkScopeKind::Branch));
        assert!(scope_kind_of("department") == Some(WorkScopeKind::Department));
        assert!(scope_kind_of("org").is_none());
        let mut branched = admitted();
        branched.org_wide = false;
        branched.branch_id = Some("b1".to_owned());
        branched.assignment_scope = WorkScopeKind::Branch;
        branched.assignment_scope_node_id = Some("b1".to_owned());
        let mut branch_fresh = fresh();
        branch_fresh.scope_kind = WorkScopeKind::Branch;
        branch_fresh.scope_node_id = Some("b1".to_owned());
        let scope = checked_scope(&branched, &branch_fresh).unwrap();
        assert_eq!(scope.branch_id.as_deref(), Some("b1"));
        branch_fresh.scope_node_id = Some("b2".to_owned());
        assert!(checked_scope(&branched, &branch_fresh).is_none());
    }

    #[test]
    fn wrong_assignment_and_scope_node_fail_closed() {
        let base = admitted();
        let mut wrong_assignment = scope();
        wrong_assignment.assignment_id = "a2".to_owned();
        assert!(!scope_ok(&wrong_assignment, &base));
        let mut blank_assignment = admitted();
        blank_assignment.assignment_id = String::new();
        assert_eq!(
            code(check(&blank_assignment).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale_assignment = admitted();
        stale_assignment.assignment_version = -1;
        assert_eq!(
            code(check(&stale_assignment).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut scoped = admitted();
        scoped.org_wide = false;
        scoped.branch_id = Some("b1".to_owned());
        scoped.assignment_scope = WorkScopeKind::Branch;
        scoped.assignment_scope_node_id = Some("b1".to_owned());
        assert!(check(&scoped).is_ok());
        scoped.assignment_scope_node_id = Some("b2".to_owned());
        assert_eq!(
            code(check(&scoped).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = admitted();
        holding.org_wide = false;
        assert_eq!(
            code(check(&holding).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(check(&holding_node).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_branch = admitted();
        holding_branch.branch_id = Some("b1".to_owned());
        assert_eq!(
            code(check(&holding_branch).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_department = admitted();
        holding_department.department_id = Some("d1".to_owned());
        assert_eq!(
            code(check(&holding_department).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut invalid_node = admitted();
        invalid_node.assignment_scope_node_id = Some("b 1".to_owned());
        assert_eq!(
            code(check(&invalid_node).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        scoped.assignment_scope_node_id = None;
        assert_eq!(
            code(check(&scoped).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department = admitted();
        department.org_wide = false;
        department.department_id = Some("d1".to_owned());
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d1".to_owned());
        assert!(check(&department).is_ok());
        department.assignment_scope_node_id = Some("d2".to_owned());
        assert_eq!(
            code(check(&department).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
    }

    #[test]
    fn row_values_map_every_projectable_field() {
        let fields: Vec<FieldPlan> = FIELDS
            .iter()
            .map(|field| FieldPlan {
                field: (*field).to_string(),
                masked: false,
            })
            .collect();
        let values = row_values(&row(), &fields).unwrap();
        assert_eq!(values.len(), FIELDS.len());
        assert_eq!(values["id"], Val::Text("t1".to_owned()));
        assert_eq!(values["title"], Val::Text("Desk".to_owned()));
        assert_eq!(values["issue"], Val::Text("Broken".to_owned()));
        assert_eq!(values["status"], Val::Text("open".to_owned()));
        assert_eq!(values["due_date"], Val::Null);
        assert_eq!(values["owner_id"], Val::Text("u2".to_owned()));
        assert_eq!(values["version"], Val::Int(3));
        assert_eq!(values["updated_at"], Val::Int(42));
        assert_eq!(values["source_kind"], Val::Text("manual".to_owned()));
        assert_eq!(values["resolution"], Val::Null);
        assert_eq!(values["owner_name"], Val::Text("Ann".to_owned()));
        assert_eq!(values["customer_name"], Val::Null);
        assert_eq!(values["order_number"], Val::Null);
        assert!(!values.contains_key("source_record_json"));
    }

    #[test]
    fn oversized_unmasked_text_fails_closed_masked_passes() {
        let mut long = row();
        long.title = "x".repeat(MAX_TEXT_LEN + 1);
        let unmasked = vec![FieldPlan {
            field: "title".to_owned(),
            masked: false,
        }];
        assert_eq!(
            code(row_values(&long, &unmasked).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        let masked = vec![FieldPlan {
            field: "title".to_owned(),
            masked: true,
        }];
        assert!(row_values(&long, &masked).is_ok());
    }
}
