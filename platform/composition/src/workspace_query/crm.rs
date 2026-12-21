use super::*;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_crm_server::public::pipeline::{
    CrmPipelineActor, CrmPipelineCustomerDirectory, CrmPipelineEntitlement,
    CrmPipelineEntitlementPort, CrmPipelineFuture, CrmPipelinePeopleDirectory, CrmPipelineQuery,
    CrmPipelineRepository, CrmPipelineRow, PgCrmPipelineRead, crm_pipeline,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseInspection,
    PurchaseRequest, current_package_catalogue,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, TimestampMillis};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

pub const SEARCH_FIELD: &str = "search";
pub const STAGE_FIELD: &str = "stage";
pub const STATUS_FIELD: &str = "status";

const FIELDS: [&str; 20] = [
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "title",
    "contact_name",
    "status",
    "stage",
    "opportunity_id",
    "expected_minor",
    "currency",
    "close_date",
    "due_date",
    "owner_id",
    "owner_name",
    "customer_id",
    "customer_name",
    "version",
    "opportunity_version",
    "updated_at",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrmAuthority {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
    pub identity_version: i64,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
}

pub trait CrmPorts: Send + Sync {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, CrmAuthority>;
    fn people<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Fut<'a, BTreeMap<String, String>>;
    fn customers<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Fut<'a, BTreeMap<String, String>>;
    fn entitlement<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, CrmPipelineEntitlement>;
}

pub struct PgCrmPorts {
    authority: Option<CrmAuthority>,
}

fn crm_authority(
    trusted: &TrustedActor,
    modules: &[String],
) -> Result<CrmAuthority, BusinessError> {
    if !trusted.permissions.contains("commerce.read") {
        return Err(record_denied());
    }
    Ok(CrmAuthority {
        user_id: trusted.user_id.clone(),
        holding_id: trusted.holding_id.clone(),
        company_id: trusted.company_id.clone(),
        branch_id: trusted.branch_id.clone(),
        department_id: trusted.department_id.clone(),
        permissions: trusted.permissions.iter().cloned().collect(),
        modules: modules.to_vec(),
        expires_at: trusted.expires_at,
        identity_version: trusted.identity_version,
        assignment_id: trusted.assignment_id.clone(),
        assignment_version: trusted.assignment_version,
        assignment_scope: trusted.assignment_scope,
        assignment_scope_node_id: trusted.assignment_scope_node_id.clone(),
    })
}

impl PgCrmPorts {
    pub fn new() -> Self {
        Self { authority: None }
    }

    pub fn from_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let trusted = TrustedActor::from_context(current)?;
        Ok(Self {
            authority: Some(crm_authority(&trusted, current.modules())?),
        })
    }
}

impl CrmPorts for PgCrmPorts {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, CrmAuthority> {
        let authority = self.authority.clone();
        Box::pin(async move { authority.ok_or_else(|| owner_down()) })
    }

    fn people<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Fut<'a, BTreeMap<String, String>> {
        Box::pin(async move {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT user_id,legal_name FROM public.hr_people WHERE company_id=$1 \
                 AND user_id IS NOT NULL AND legal_name IS NOT NULL AND btrim(legal_name)<>'' \
                 AND status='active' AND merged_into_id IS NULL ORDER BY user_id LIMIT 2000",
            )
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| owner_down())?;
            Ok(rows.into_iter().collect())
        })
    }

    fn customers<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Fut<'a, BTreeMap<String, String>> {
        Box::pin(async move {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT id,name FROM public.finance_parties WHERE company_id=$1 \
                 AND name IS NOT NULL AND btrim(name)<>'' ORDER BY id LIMIT 2000",
            )
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| owner_down())?;
            Ok(rows.into_iter().collect())
        })
    }

    fn entitlement<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding_id: &'a str,
        company_id: &'a str,
        now: TimestampMillis,
    ) -> Fut<'a, CrmPipelineEntitlement> {
        Box::pin(async move {
            let catalogue = current_package_catalogue()?;
            let holding = HoldingId::new(holding_id).map_err(|_| owner_down())?;
            let company = CompanyId::new(company_id).map_err(|_| owner_down())?;
            let mut reader =
                PgCompanyPurchaseReader::new(holding, company, &mut *connection, &catalogue);
            let request = |purpose| PurchaseRequest {
                capabilities: vec!["sales.crm".into()],
                purpose,
                mode: PackageEnforcementMode::Enforced,
            };
            let history = reader
                .inspect(&request(CapabilityPurpose::History), now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            let new_work = reader
                .inspect(&request(CapabilityPurpose::NewWork), now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            let settle = reader
                .inspect(&request(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })?;
            let allowed = |inspection: &PurchaseInspection| {
                inspection
                    .access
                    .iter()
                    .find(|access| access.capability == "sales.crm")
                    .is_some_and(|access| access.allowed_by_mode)
            };
            Ok(CrmPipelineEntitlement {
                enforced: true,
                history_allowed: allowed(&history),
                new_work: allowed(&new_work),
                settle_existing: allowed(&settle),
                revision: history.revision.clone(),
            })
        })
    }
}

#[derive(Debug)]
struct Plan {
    actor: CrmPipelineActor,
    search: String,
    stage: Option<String>,
    fields: Vec<FieldPlan>,
}

fn plan(admitted: &Admitted, authority: &CrmAuthority) -> Result<Plan, BusinessError> {
    super::assignment::validate_assignment(admitted)?;
    if admitted.target != CrmOwnerQuery::target() {
        return Err(record_denied());
    }
    if admitted.prepared_at <= 0
        || admitted.limit == 0
        || admitted.offset != 0
        || !admitted.sorts.is_empty()
        || admitted.agg.is_some()
        || admitted.fields.is_empty()
        || admitted
            .fields
            .iter()
            .any(|field| !FIELDS.contains(&field.field.as_str()))
    {
        return Err(owner_down());
    }
    if authority.user_id != admitted.user_id
        || authority.holding_id != admitted.holding_id
        || authority.company_id != admitted.company_id
        || authority.branch_id != admitted.branch_id
        || authority.department_id != admitted.department_id
        || authority.identity_version != admitted.identity_version
        || authority.assignment_id != admitted.assignment_id
        || authority.assignment_version != admitted.assignment_version
        || authority.assignment_scope != admitted.assignment_scope
        || authority.assignment_scope_node_id != admitted.assignment_scope_node_id
    {
        return Err(record_denied());
    }
    if authority.expires_at <= admitted.prepared_at {
        return Err(expired());
    }
    if !authority
        .permissions
        .iter()
        .any(|permission| permission == "commerce.read")
        || !authority.modules.iter().any(|module| module == "crm")
    {
        return Err(record_denied());
    }
    if admitted.org_wide
        && (admitted.branch_id.is_some() || admitted.department_id.is_some())
    {
        return Err(record_denied());
    }
    let company_id = CompanyId::new(&admitted.company_id).map_err(|_| owner_down())?;
    let branch_id = admitted
        .branch_id
        .as_deref()
        .map(RecordId::new)
        .transpose()
        .map_err(|_| owner_down())?;
    let department_id = admitted
        .department_id
        .as_deref()
        .map(RecordId::new)
        .transpose()
        .map_err(|_| owner_down())?;
    let mut search = String::new();
    let mut stage: Option<String> = None;
    for filter in &admitted.filters {
        if filter.op != Op::Eq || filter.values.len() != 1 {
            return Err(owner_down());
        }
        let Val::Text(value) = &filter.values[0] else {
            return Err(owner_down());
        };
        match filter.field.as_str() {
            "search" => {
                if !search.is_empty() {
                    return Err(owner_down());
                }
                search = value.clone();
            }
            "stage" | "status" => {
                if stage.is_some() {
                    return Err(owner_down());
                }
                stage = Some(value.clone());
            }
            _ => return Err(owner_down()),
        }
    }
    let probe = CrmPipelineQuery {
        search: search.clone(),
        stage: stage.clone(),
        cursor: None,
    };
    if stage.is_some()
        && probe
            .normalized_stage()
            .map_err(|_| owner_down())?
            .is_none()
    {
        return Err(owner_down());
    }
    probe.validate().map_err(|_| owner_down())?;
    Ok(Plan {
        actor: CrmPipelineActor {
            user_id: admitted.user_id.clone(),
            company_id,
            branch_id,
            department_id,
            permissions: authority.permissions.clone(),
            modules: authority.modules.clone(),
            expires_at: authority.expires_at,
        },
        search,
        stage,
        fields: admitted.fields.clone(),
    })
}

fn opt_text(value: &Option<String>) -> Val {
    value.as_ref().map_or(Val::Null, |inner| Val::Text(inner.clone()))
}

fn project(row: &CrmPipelineRow, fields: &[FieldPlan]) -> Result<BTreeMap<String, Val>, BusinessError> {
    let mut out: BTreeMap<String, Val> = BTreeMap::new();
    for plan in fields {
        let value = match plan.field.as_str() {
            "id" => Val::Text(row.id.clone()),
            "company_id" => Val::Text(row.company_id.clone()),
            "branch_id" => opt_text(&row.branch_id),
            "department_id" => opt_text(&row.department_id),
            "title" => Val::Text(row.title.clone()),
            "contact_name" => Val::Text(row.contact_name.clone()),
            "status" => Val::Text(row.status.clone()),
            "stage" => opt_text(&row.stage),
            "opportunity_id" => opt_text(&row.opportunity_id),
            "expected_minor" => row.expected_minor.map_or(Val::Null, Val::Int),
            "currency" => opt_text(&row.currency),
            "close_date" => opt_text(&row.close_date),
            "due_date" => Val::Text(row.due_date.clone()),
            "owner_id" => Val::Text(row.owner_id.clone()),
            "owner_name" => opt_text(&row.owner_name),
            "customer_id" => opt_text(&row.customer_id),
            "customer_name" => opt_text(&row.customer_name),
            "version" => Val::Int(row.version),
            "opportunity_version" => row.opportunity_version.map_or(Val::Null, Val::Int),
            "updated_at" => Val::Int(row.updated_at),
            _ => return Err(owner_down()),
        };
        out.insert(plan.field.clone(), value);
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
async fn collect<R, P, C, E>(
    actor: &CrmPipelineActor,
    search: &str,
    stage: Option<&str>,
    fields: &[FieldPlan],
    limit: u32,
    repository: &mut R,
    people: &mut P,
    customers: &mut C,
    entitlement: &mut E,
    now: TimestampMillis,
) -> Result<Vec<BTreeMap<String, Val>>, R::Error>
where
    R: CrmPipelineRepository,
    P: CrmPipelinePeopleDirectory,
    C: CrmPipelineCustomerDirectory,
    E: CrmPipelineEntitlementPort,
    R::Error: From<P::Error> + From<C::Error> + From<E::Error>,
{
    let mut rows: Vec<BTreeMap<String, Val>> = Vec::new();
    let mut cursor: Option<String> = None;
    while (rows.len() as u32) < limit {
        let query = CrmPipelineQuery {
            search: search.to_owned(),
            stage: stage.map(str::to_owned),
            cursor: cursor.clone(),
        };
        let page = crm_pipeline(
            actor,
            &query,
            repository,
            people,
            customers,
            entitlement,
            now,
        )
        .await?;
        for row in &page.items {
            if row.company_id != actor.company_id.as_str() {
                return Err(owner_down().into());
            }
            if actor
                .branch_id
                .as_ref()
                .is_some_and(|branch| row.branch_id.as_deref() != Some(branch.as_str()))
                || actor.department_id.as_ref().is_some_and(|department| {
                    row.department_id.as_deref() != Some(department.as_str())
                })
            {
                return Err(record_denied().into());
            }
            rows.push(project(row, fields)?);
        }
        if !page.has_more {
            break;
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Err(owner_down().into());
        }
    }
    rows.truncate(limit as usize);
    Ok(rows)
}

struct PeopleDir(BTreeMap<String, String>);

impl CrmPipelinePeopleDirectory for PeopleDir {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        user_ids: &'a [String],
    ) -> CrmPipelineFuture<'a, BTreeMap<String, String>, Self::Error> {
        let names = self.0.clone();
        Box::pin(async move {
            Ok(user_ids
                .iter()
                .filter_map(|id| names.get(id).map(|name| (id.clone(), name.clone())))
                .collect())
        })
    }
}

struct CustomersDir(BTreeMap<String, String>);

impl CrmPipelineCustomerDirectory for CustomersDir {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        customer_ids: &'a [String],
    ) -> CrmPipelineFuture<'a, BTreeMap<String, String>, Self::Error> {
        let names = self.0.clone();
        Box::pin(async move {
            Ok(customer_ids
                .iter()
                .filter_map(|id| names.get(id).map(|name| (id.clone(), name.clone())))
                .collect())
        })
    }
}

struct EntitlementDir(CrmPipelineEntitlement);

impl CrmPipelineEntitlementPort for EntitlementDir {
    type Error = BusinessError;

    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> CrmPipelineFuture<'a, CrmPipelineEntitlement, Self::Error> {
        let entitlement = self.0.clone();
        Box::pin(async move { Ok(entitlement) })
    }
}

pub struct CrmOwnerQuery {
    pool: DatabasePool,
    ports: Arc<dyn CrmPorts>,
}

impl CrmOwnerQuery {
    pub fn new(pool: DatabasePool, ports: Arc<dyn CrmPorts>) -> Self {
        Self { pool, ports }
    }

    pub fn for_pool(pool: DatabasePool) -> Self {
        Self::new(pool, Arc::new(PgCrmPorts::new()))
    }

    pub fn registered(
        pool: DatabasePool,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let ports = PgCrmPorts::from_context(current)?;
        Ok((
            Self::target(),
            Arc::new(Self::new(pool, Arc::new(ports))),
        ))
    }

    pub fn target() -> Target {
        Target {
            app: "crm".to_owned(),
            module: "crm".to_owned(),
            record_type: "lead".to_owned(),
        }
    }
}

impl OwnerQuery for CrmOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            super::assignment::validate_assignment(admitted)?;
            let authority = self.ports.authority(admitted).await?;
            let plan = plan(admitted, &authority)?;
            let now = TimestampMillis::new(admitted.prepared_at);
            let limit = admitted.limit;
            let holding_id = admitted.holding_id.clone();
            let company_id = plan.actor.company_id.as_str().to_owned();
            let ports = self.ports.clone();
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let ports = ports.clone();
                        let plan = Plan {
                            actor: plan.actor.clone(),
                            search: plan.search.clone(),
                            stage: plan.stage.clone(),
                            fields: plan.fields.clone(),
                        };
                        let holding_id = holding_id.clone();
                        let company_id = company_id.clone();
                        Box::pin(async move {
                            let people_names =
                                ports.people(&mut *connection, &company_id).await?;
                            let customer_names =
                                ports.customers(&mut *connection, &company_id).await?;
                            let entitlement = ports
                                .entitlement(
                                    &mut *connection,
                                    &holding_id,
                                    &company_id,
                                    now,
                                )
                                .await?;
                            let mut repository = PgCrmPipelineRead::new(&mut *connection);
                            let mut people = PeopleDir(people_names);
                            let mut customers = CustomersDir(customer_names);
                            let mut entitlement = EntitlementDir(entitlement);
                            let rows = collect(
                                &plan.actor,
                                &plan.search,
                                plan.stage.as_deref(),
                                &plan.fields,
                                limit,
                                &mut repository,
                                &mut people,
                                &mut customers,
                                &mut entitlement,
                                now,
                            )
                            .await
                            .map_err(|error| match error {
                                PgTransactionError::Business(error) => error,
                                PgTransactionError::Persistence(_) => owner_down(),
                            })?;
                            Ok(OwnerReply::Rows(rows))
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_crm_server::public::pipeline::{CrmForecastSourceRow, CrmPipelineCursor};
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
    use std::task::{Context, Poll, Waker};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    fn text(value: &str) -> Val {
        Val::Text(value.to_string())
    }

    fn field_plan(name: &str) -> FieldPlan {
        FieldPlan {
            field: name.to_string(),
            masked: false,
        }
    }

    fn admitted() -> Admitted {
        Admitted {
            target: Target {
                app: "crm".into(),
                module: "crm".into(),
                record_type: "lead".into(),
            },
            user_id: "u1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            record_version: 3,
            session_id: "s1".into(),
            roles: vec!["owner".into()],
            identity_version: 1,
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
            prepared_at: 100,
            fields: vec![field_plan("id"), field_plan("title"), field_plan("status")],
            filters: Vec::new(),
            sorts: Vec::new(),
            limit: 10,
            offset: 0,
            agg: None,
        }
    }

    fn authority() -> CrmAuthority {
        CrmAuthority {
            user_id: "u1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            permissions: vec!["commerce.read".into()],
            modules: vec!["crm".into()],
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn row(id: &str, updated_at: i64) -> CrmPipelineRow {
        CrmPipelineRow {
            id: id.to_string(),
            company_id: "c1".into(),
            branch_id: Some("b1".into()),
            department_id: None,
            title: "Office installation".into(),
            contact_name: "Contact".into(),
            status: "open".into(),
            stage: None,
            opportunity_id: None,
            expected_minor: None,
            currency: None,
            close_date: None,
            due_date: "2026-11-20".into(),
            owner_id: "u1".into(),
            owner_name: None,
            customer_id: None,
            customer_name: None,
            version: 1,
            opportunity_version: None,
            updated_at,
        }
    }

    fn down() -> &'static str {
        "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
    }

    #[test]
    fn plan_accepts_stage_status_and_search_filters() {
        let mut admitted = admitted();
        admitted.filters = vec![
            Filter {
                field: "status".into(),
                op: Op::Eq,
                values: vec![text("open")],
            },
            Filter {
                field: "search".into(),
                op: Op::Eq,
                values: vec![text("office")],
            },
        ];
        let plan = plan(&admitted, &authority()).unwrap();
        assert_eq!(plan.stage.as_deref(), Some("open"));
        assert_eq!(plan.search, "office");
        assert_eq!(plan.actor.permissions, vec!["commerce.read".to_string()]);
        assert_eq!(plan.actor.modules, vec!["crm".to_string()]);
        assert_eq!(plan.actor.company_id.as_str(), "c1");
    }

    #[test]
    fn plan_rejects_agg_sorts_offset_and_limit() {
        let mut agg = admitted();
        agg.agg = Some(Agg {
            kind: AggKind::Count,
            field: None,
            group_by: None,
        });
        assert_eq!(plan(&agg, &authority()).unwrap_err().code, down());
        let mut sorted = admitted();
        sorted.sorts = vec![Sort {
            field: "title".into(),
            descending: true,
        }];
        assert_eq!(plan(&sorted, &authority()).unwrap_err().code, down());
        let mut offset = admitted();
        offset.offset = 1;
        assert_eq!(plan(&offset, &authority()).unwrap_err().code, down());
        let mut limit = admitted();
        limit.limit = 0;
        assert_eq!(plan(&limit, &authority()).unwrap_err().code, down());
    }

    #[test]
    fn plan_rejects_unsupported_filters_and_fields() {
        for (op, values) in [
            (Op::Gt, vec![text("open")]),
            (Op::In, vec![text("open")]),
            (Op::Eq, vec![Val::Int(1)]),
        ] {
            let mut filtered = admitted();
            filtered.filters = vec![Filter {
                field: "status".into(),
                op,
                values,
            }];
            assert_eq!(plan(&filtered, &authority()).unwrap_err().code, down());
        }
        let mut unknown_filter = admitted();
        unknown_filter.filters = vec![Filter {
            field: "owner_id".into(),
            op: Op::Eq,
            values: vec![text("u1")],
        }];
        assert_eq!(plan(&unknown_filter, &authority()).unwrap_err().code, down());
        let mut conflict = admitted();
        conflict.filters = vec![
            Filter {
                field: "stage".into(),
                op: Op::Eq,
                values: vec![text("discovery")],
            },
            Filter {
                field: "status".into(),
                op: Op::Eq,
                values: vec![text("open")],
            },
        ];
        assert_eq!(plan(&conflict, &authority()).unwrap_err().code, down());
        let mut unknown_field = admitted();
        unknown_field.fields = vec![field_plan("salary")];
        assert_eq!(plan(&unknown_field, &authority()).unwrap_err().code, down());
    }

    #[test]
    fn plan_rejects_invalid_stage_and_search_before_lookup() {
        for (field, value) in [
            ("stage", ""),
            ("stage", "bogus"),
            ("status", "bogus"),
            ("search", "a\nb"),
        ] {
            let mut filtered = admitted();
            filtered.filters = vec![Filter {
                field: field.into(),
                op: Op::Eq,
                values: vec![text(value)],
            }];
            assert_eq!(plan(&filtered, &authority()).unwrap_err().code, down());
        }
        let mut long_search = admitted();
        long_search.filters = vec![Filter {
            field: "search".into(),
            op: Op::Eq,
            values: vec![text(&"x".repeat(201))],
        }];
        assert_eq!(plan(&long_search, &authority()).unwrap_err().code, down());
    }

    #[test]
    fn plan_rejects_org_wide_branch_and_department_scope() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let mut wide_branch = admitted();
        wide_branch.branch_id = Some("b1".into());
        let mut branch_authority = authority();
        branch_authority.branch_id = Some("b1".into());
        assert_eq!(
            plan(&wide_branch, &branch_authority).unwrap_err().code,
            denied
        );
        let mut wide_department = admitted();
        wide_department.department_id = Some("d1".into());
        let mut department_authority = authority();
        department_authority.department_id = Some("d1".into());
        assert_eq!(
            plan(&wide_department, &department_authority).unwrap_err().code,
            denied
        );
    }

    #[test]
    fn plan_rejects_wrong_company_stale_revision_and_expiry() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let mut wrong_company = authority();
        wrong_company.company_id = "c2".into();
        assert_eq!(plan(&admitted(), &wrong_company).unwrap_err().code, denied);
        let mut stale_identity = authority();
        stale_identity.identity_version = 2;
        assert_eq!(plan(&admitted(), &stale_identity).unwrap_err().code, denied);
        let mut wrong_branch = authority();
        wrong_branch.branch_id = Some("b1".into());
        assert_eq!(plan(&admitted(), &wrong_branch).unwrap_err().code, denied);
        let mut expired_authority = authority();
        expired_authority.expires_at = 100;
        assert_eq!(
            plan(&admitted(), &expired_authority).unwrap_err().code,
            "WORKSPACE_QUERY_CONTEXT_EXPIRED"
        );
    }

    #[test]
    fn plan_rejects_wrong_assignment_and_scope() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let mut wrong_assignment = authority();
        wrong_assignment.assignment_id = "a2".into();
        assert_eq!(plan(&admitted(), &wrong_assignment).unwrap_err().code, denied);
        let mut wrong_version = authority();
        wrong_version.assignment_version = 2;
        assert_eq!(plan(&admitted(), &wrong_version).unwrap_err().code, denied);
        let mut wrong_scope = authority();
        wrong_scope.assignment_scope = WorkScopeKind::Branch;
        wrong_scope.assignment_scope_node_id = Some("b1".into());
        assert_eq!(plan(&admitted(), &wrong_scope).unwrap_err().code, denied);
        let mut branch_admitted = admitted();
        branch_admitted.org_wide = false;
        branch_admitted.branch_id = Some("b1".into());
        branch_admitted.assignment_scope = WorkScopeKind::Branch;
        branch_admitted.assignment_scope_node_id = Some("b2".into());
        let mut branch_authority = authority();
        branch_authority.branch_id = Some("b1".into());
        branch_authority.assignment_scope = WorkScopeKind::Branch;
        branch_authority.assignment_scope_node_id = Some("b2".into());
        assert_eq!(
            plan(&branch_admitted, &branch_authority).unwrap_err().code,
            denied
        );
        let mut wide_branch = branch_admitted.clone();
        wide_branch.org_wide = true;
        wide_branch.assignment_scope_node_id = Some("b1".into());
        let mut wide_authority = branch_authority.clone();
        wide_authority.assignment_scope_node_id = Some("b1".into());
        assert_eq!(
            plan(&wide_branch, &wide_authority).unwrap_err().code,
            denied
        );
    }

    #[test]
    fn plan_rejects_shared_assignment_shape_defects() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let mut holding_node = admitted();
        holding_node.assignment_scope_node_id = Some("b1".into());
        let mut holding_authority = authority();
        holding_authority.assignment_scope_node_id = Some("b1".into());
        assert_eq!(
            plan(&holding_node, &holding_authority).unwrap_err().code,
            denied
        );
        let mut negative = admitted();
        negative.assignment_version = -1;
        let mut negative_authority = authority();
        negative_authority.assignment_version = -1;
        assert_eq!(
            plan(&negative, &negative_authority).unwrap_err().code,
            denied
        );
        let mut blank = admitted();
        blank.assignment_id = String::new();
        let mut blank_authority = authority();
        blank_authority.assignment_id = String::new();
        assert_eq!(plan(&blank, &blank_authority).unwrap_err().code, denied);
        let mut department = admitted();
        department.org_wide = false;
        department.department_id = Some("d1".into());
        department.assignment_scope = WorkScopeKind::Department;
        department.assignment_scope_node_id = Some("d2".into());
        let mut department_authority = authority();
        department_authority.department_id = Some("d1".into());
        department_authority.assignment_scope = WorkScopeKind::Department;
        department_authority.assignment_scope_node_id = Some("d2".into());
        assert_eq!(
            plan(&department, &department_authority).unwrap_err().code,
            denied
        );
    }

    #[test]
    fn project_maps_lead_and_opportunity_fields() {
        let lead = row("lead-1", 42);
        let projected = project(
            &lead,
            &[
                field_plan("id"),
                field_plan("stage"),
                field_plan("expected_minor"),
                field_plan("version"),
                field_plan("updated_at"),
            ],
        )
        .unwrap();
        assert_eq!(projected.get("id"), Some(&text("lead-1")));
        assert_eq!(projected.get("stage"), Some(&Val::Null));
        assert_eq!(projected.get("expected_minor"), Some(&Val::Null));
        assert_eq!(projected.get("version"), Some(&Val::Int(1)));
        assert_eq!(projected.get("updated_at"), Some(&Val::Int(42)));
        let mut opportunity = row("lead-2", 43);
        opportunity.status = "qualified".into();
        opportunity.stage = Some("discovery".into());
        opportunity.opportunity_id = Some("opp-1".into());
        opportunity.expected_minor = Some(10_000);
        opportunity.currency = Some("THB".into());
        opportunity.close_date = Some("2026-11-30".into());
        opportunity.customer_id = Some("cust-1".into());
        opportunity.opportunity_version = Some(2);
        let projected = project(
            &opportunity,
            &[
                field_plan("stage"),
                field_plan("expected_minor"),
                field_plan("currency"),
                field_plan("opportunity_version"),
            ],
        )
        .unwrap();
        assert_eq!(projected.get("stage"), Some(&text("discovery")));
        assert_eq!(projected.get("expected_minor"), Some(&Val::Int(10_000)));
        assert_eq!(projected.get("currency"), Some(&text("THB")));
        assert_eq!(projected.get("opportunity_version"), Some(&Val::Int(2)));
        assert_eq!(
            project(&lead, &[field_plan("salary")]).unwrap_err().code,
            down()
        );
    }

    struct FakeRepo {
        rows: Vec<CrmPipelineRow>,
    }

    impl CrmPipelineRepository for FakeRepo {
        type Error = BusinessError;

        fn page<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            _search: &'a str,
            _stage: Option<&'a str>,
            cursor: Option<&'a CrmPipelineCursor>,
            limit: usize,
        ) -> CrmPipelineFuture<'a, Vec<CrmPipelineRow>, Self::Error> {
            let mut rows: Vec<CrmPipelineRow> = self
                .rows
                .iter()
                .filter(|row| {
                    cursor.is_none_or(|cursor| {
                        (row.updated_at, row.id.as_str())
                            < (cursor.updated_at, cursor.id.as_str())
                    })
                })
                .cloned()
                .collect();
            rows.sort_by(|left, right| {
                (right.updated_at, right.id.as_str()).cmp(&(left.updated_at, left.id.as_str()))
            });
            rows.truncate(limit);
            Box::pin(async move { Ok(rows) })
        }

        fn forecast<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> CrmPipelineFuture<'a, Vec<CrmForecastSourceRow>, Self::Error> {
            Box::pin(async move { Ok(Vec::new()) })
        }
    }

    fn entitlement() -> CrmPipelineEntitlement {
        CrmPipelineEntitlement {
            enforced: true,
            history_allowed: true,
            new_work: true,
            settle_existing: true,
            revision: "r1".into(),
        }
    }

    fn run_collect(
        rows: Vec<CrmPipelineRow>,
        limit: u32,
    ) -> Result<Vec<BTreeMap<String, Val>>, BusinessError> {
        let planned = plan(&admitted(), &authority()).unwrap();
        let mut repository = FakeRepo { rows };
        let mut people = PeopleDir(BTreeMap::new());
        let mut customers = CustomersDir(BTreeMap::new());
        let mut entitlement = EntitlementDir(entitlement());
        block_on(collect(
            &planned.actor,
            &planned.search,
            planned.stage.as_deref(),
            &planned.fields,
            limit,
            &mut repository,
            &mut people,
            &mut customers,
            &mut entitlement,
            TimestampMillis::new(100),
        ))
    }

    #[test]
    fn collect_stitches_cursor_pages_up_to_limit() {
        let rows: Vec<CrmPipelineRow> = (0..65)
            .map(|index| row(&format!("row-{index:02}"), 1000 - index))
            .collect();
        let collected = run_collect(rows, 100).unwrap();
        assert_eq!(collected.len(), 65);
        assert_eq!(collected[0].get("id"), Some(&text("row-00")));
        assert_eq!(collected[64].get("id"), Some(&text("row-64")));
        let rows: Vec<CrmPipelineRow> = (0..65)
            .map(|index| row(&format!("row-{index:02}"), 1000 - index))
            .collect();
        let collected = run_collect(rows, 3).unwrap();
        assert_eq!(collected.len(), 3);
        assert_eq!(collected[2].get("id"), Some(&text("row-02")));
    }

    #[test]
    fn collect_rejects_wrong_company_row() {
        let mut foreign = row("row-00", 1000);
        foreign.company_id = "c2".into();
        assert!(run_collect(vec![foreign], 10).is_err());
    }

    #[test]
    fn plan_rejects_wrong_target_missing_read_and_missing_module() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let mut wrong_target = admitted();
        wrong_target.target = Target {
            app: "finance".into(),
            module: "invoices".into(),
            record_type: "invoice".into(),
        };
        assert_eq!(
            plan(&wrong_target, &authority()).unwrap_err().code,
            denied
        );
        let mut no_read = authority();
        no_read.permissions = vec!["commerce.sales".into()];
        assert_eq!(plan(&admitted(), &no_read).unwrap_err().code, denied);
        let mut empty_modules = authority();
        empty_modules.modules = Vec::new();
        assert_eq!(
            plan(&admitted(), &empty_modules).unwrap_err().code,
            denied
        );
        let mut wrong_module = authority();
        wrong_module.modules = vec!["sales".into()];
        assert_eq!(
            plan(&admitted(), &wrong_module).unwrap_err().code,
            denied
        );
        assert_eq!(
            CrmOwnerQuery::target(),
            Target {
                app: "crm".to_owned(),
                module: "crm".to_owned(),
                record_type: "lead".to_owned(),
            }
        );
    }

    #[test]
    fn collect_rejects_out_of_scope_branch_row() {
        let mut planned = plan(&admitted(), &authority()).unwrap();
        planned.actor.branch_id = Some(RecordId::new("b1").unwrap());
        let mut foreign = row("row-00", 1000);
        foreign.branch_id = Some("b2".into());
        let mut repository = FakeRepo { rows: vec![foreign] };
        let mut people = PeopleDir(BTreeMap::new());
        let mut customers = CustomersDir(BTreeMap::new());
        let mut entitlement = EntitlementDir(entitlement());
        let error = block_on(collect(
            &planned.actor,
            &planned.search,
            planned.stage.as_deref(),
            &planned.fields,
            10,
            &mut repository,
            &mut people,
            &mut customers,
            &mut entitlement,
            TimestampMillis::new(100),
        ))
        .unwrap_err();
        assert_eq!(error.code, "CRM_PIPELINE_SOURCE_INVALID");
    }

    struct CountingPorts {
        calls: Arc<AtomicUsize>,
    }

    impl CrmPorts for CountingPorts {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, CrmAuthority> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(authority()) })
        }

        fn people<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> Fut<'a, BTreeMap<String, String>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            panic!("people directory must not be read for a malformed assignment")
        }

        fn customers<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
        ) -> Fut<'a, BTreeMap<String, String>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            panic!("customer directory must not be read for a malformed assignment")
        }

        fn entitlement<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _holding_id: &'a str,
            _company_id: &'a str,
            _now: TimestampMillis,
        ) -> Fut<'a, CrmPipelineEntitlement> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            panic!("entitlement must not be read for a malformed assignment")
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

    #[tokio::test]
    async fn query_rejects_malformed_assignment_before_authority_read() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CrmOwnerQuery::new(
            lazy_pool(),
            Arc::new(CountingPorts {
                calls: calls.clone(),
            }),
        );
        let mut malformed = admitted();
        malformed.assignment_id = String::new();
        let error = match owner.query(&malformed).await {
            Err(error) => error,
            Ok(_) => panic!("malformed assignment must be denied"),
        };
        assert_eq!(error.code, "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn query_rejects_invalid_stage_and_wide_branch_before_directory_reads() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CrmOwnerQuery::new(
            lazy_pool(),
            Arc::new(CountingPorts {
                calls: calls.clone(),
            }),
        );
        let mut bad_stage = admitted();
        bad_stage.filters = vec![Filter {
            field: "stage".into(),
            op: Op::Eq,
            values: vec![text("bogus")],
        }];
        let error = match owner.query(&bad_stage).await {
            Err(error) => error,
            Ok(_) => panic!("invalid stage must be denied before directory reads"),
        };
        assert_eq!(error.code, down());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CrmOwnerQuery::new(
            lazy_pool(),
            Arc::new(CountingPorts {
                calls: calls.clone(),
            }),
        );
        let mut wide_branch = admitted();
        wide_branch.branch_id = Some("b1".into());
        let error = match owner.query(&wide_branch).await {
            Err(error) => error,
            Ok(_) => panic!("org-wide branch scope must be denied before directory reads"),
        };
        assert_eq!(error.code, "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn pg_ports_authority_fails_closed() {
        let error = block_on(PgCrmPorts::new().authority(&admitted())).unwrap_err();
        assert_eq!(error.code, down());
    }

    fn trusted() -> TrustedActor {
        TrustedActor {
            user_id: "u1".into(),
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".into(),
            roles: std::collections::BTreeSet::from(["owner".to_string()]),
            permissions: std::collections::BTreeSet::from(["commerce.read".to_string()]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".into(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    #[test]
    fn context_authority_plans_and_denies_wrong_scope() {
        let denied = "WORKSPACE_QUERY_RECORD_DENIED";
        let modules = vec!["crm".to_string()];
        let derived = crm_authority(&trusted(), &modules).unwrap();
        let planned = plan(&admitted(), &derived).unwrap();
        assert_eq!(planned.actor.user_id, "u1");
        assert_eq!(planned.actor.company_id.as_str(), "c1");
        assert_eq!(planned.actor.permissions, vec!["commerce.read".to_string()]);
        let ports = PgCrmPorts {
            authority: Some(derived),
        };
        assert_eq!(
            block_on(ports.authority(&admitted())).unwrap(),
            authority()
        );
        let mut no_read = trusted();
        no_read.permissions.clear();
        assert_eq!(
            crm_authority(&no_read, &modules).unwrap_err().code,
            denied
        );
        let mut wrong_company = trusted();
        wrong_company.company_id = "c2".into();
        let derived = crm_authority(&wrong_company, &modules).unwrap();
        assert_eq!(plan(&admitted(), &derived).unwrap_err().code, denied);
        let mut stale_assignment = trusted();
        stale_assignment.assignment_version = 2;
        let derived = crm_authority(&stale_assignment, &modules).unwrap();
        assert_eq!(plan(&admitted(), &derived).unwrap_err().code, denied);
    }
}
