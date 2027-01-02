use super::*;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, lock_commercial_authority_sources,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_assets_server::public::record_source::read_record_source as read_asset_source;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_pms_server::public::record_source::read_record_source as read_pms_source;
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_pos_server::public::record_source::read_record_source as read_pos_source;
use erpx_support_server::public::support_ticket_read::{
    SupportReadScope, SupportTicketWorkspaceRow, parse_source_link, read_ticket_workspace,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};

pub trait SupportScopePort: Send + Sync {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<SupportReadScope>>;
}

pub trait SupportAuthorityPort: Send + Sync {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, SupportAuthority>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportAuthority {
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
    pub identity_version: i64,
    pub expires_at: i64,
    pub role: String,
    pub support_read: bool,
    pub records_read: bool,
    pub support_create: bool,
    pub support_work: bool,
    pub support_manage: bool,
    pub commerce_read: bool,
}

pub struct PgSupportAuthority {
    authority: SupportAuthority,
}

impl PgSupportAuthority {
    pub fn from_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let trusted = TrustedActor::from_context(current)?;
        let role = trusted
            .roles
            .iter()
            .next()
            .cloned()
            .ok_or_else(|| invalid())?;
        let support_read = trusted.permissions.contains("support.read");
        let records_read = trusted.permissions.contains("records.read");
        let support_create = trusted.permissions.contains("support.create");
        let support_work = trusted.permissions.contains("support.work");
        let support_manage = trusted.permissions.contains("support.manage");
        let commerce_read = trusted.permissions.contains("commerce.read");
        Ok(Self {
            authority: SupportAuthority {
                user_id: trusted.user_id,
                holding_id: trusted.holding_id,
                company_id: trusted.company_id,
                branch_id: trusted.branch_id,
                department_id: trusted.department_id,
                org_wide: trusted.org_wide,
                assignment_id: trusted.assignment_id,
                assignment_version: trusted.assignment_version,
                assignment_scope: trusted.assignment_scope,
                assignment_scope_node_id: trusted.assignment_scope_node_id,
                identity_version: trusted.identity_version,
                expires_at: trusted.expires_at,
                role,
                support_read,
                records_read,
                support_create,
                support_work,
                support_manage,
                commerce_read,
            },
        })
    }
}

impl SupportAuthorityPort for PgSupportAuthority {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, SupportAuthority> {
        let authority = self.authority.clone();
        Box::pin(async move { Ok(authority) })
    }
}

pub struct TicketPage {
    pub rows: Vec<SupportTicketWorkspaceRow>,
    pub fetched: usize,
}

pub trait SupportTicketRead: Send + Sync {
    fn workspace<'a>(&'a self, scope: SupportReadScope) -> Fut<'a, TicketPage>;
}

pub trait SupportSourceVisibility: Send + Sync {
    fn source_visible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        scope: &'a SupportReadScope,
        raw: Option<&'a str>,
    ) -> Fut<'a, bool>;
}

pub struct SupportOwnerQuery {
    read: Arc<dyn SupportTicketRead>,
    scopes: Arc<dyn SupportScopePort>,
    authority: Option<Arc<dyn SupportAuthorityPort>>,
    holding_id: Option<String>,
}

pub struct PgSupportTicketRead<C: Clock + Send + Sync + 'static> {
    pool: DatabasePool,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<C>,
    visibility: Arc<dyn SupportSourceVisibility>,
}

const OWNER_ROW_CAP: usize = 200;

const FIELDS: &[&str] = &[
    "id",
    "title",
    "status",
    "due_date",
    "owner_id",
    "version",
    "updated_at",
    "source_kind",
    "issue",
    "resolution",
    "owner_name",
    "customer_name",
    "order_number",
];

const OWN_RESTRICTED_FIELDS: &[&str] = &[
    "issue",
    "resolution",
    "owner_id",
    "owner_name",
    "customer_name",
    "order_number",
];

fn text(value: &Option<String>) -> Val {
    value.clone().map_or(Val::Null, Val::Text)
}

fn ticket_val(row: &SupportTicketWorkspaceRow, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(row.id.clone()),
        "title" => Val::Text(row.title.clone()),
        "status" => Val::Text(row.status.clone()),
        "due_date" => text(&row.due_date),
        "owner_id" => text(&row.owner_id),
        "version" => Val::Int(row.version),
        "updated_at" => Val::Int(row.updated_at),
        "source_kind" => Val::Text(row.source_kind.clone()),
        "issue" => text(&row.issue),
        "resolution" => text(&row.resolution),
        "owner_name" => text(&row.owner_name),
        "customer_name" => text(&row.customer_name),
        "order_number" => text(&row.order_number),
        _ => return Err(field_denied()),
    })
}

fn same_scope(left: &SupportReadScope, right: &SupportReadScope) -> bool {
    left.company_id.as_str() == right.company_id.as_str()
        && left.branch_id == right.branch_id
        && left.department_id == right.department_id
        && left.user_id == right.user_id
        && left.assignment_id == right.assignment_id
        && left.role == right.role
        && left.support_read == right.support_read
        && left.records_read == right.records_read
        && left.support_create == right.support_create
        && left.support_work == right.support_work
        && left.support_manage == right.support_manage
        && left.commerce_read == right.commerce_read
}

fn scope_ok(scope: &SupportReadScope, admitted: &Admitted) -> bool {
    valid_id(&scope.assignment_id)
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

impl SupportOwnerQuery {
    pub fn new(read: Arc<dyn SupportTicketRead>, scopes: Arc<dyn SupportScopePort>) -> Self {
        Self {
            read,
            scopes,
            authority: None,
            holding_id: None,
        }
    }

    pub fn for_pool<C: Clock + Send + Sync + 'static>(
        pool: DatabasePool,
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        scopes: Arc<dyn SupportScopePort>,
        visibility: Arc<dyn SupportSourceVisibility>,
    ) -> Self {
        let holding_id = holding.as_str().to_owned();
        let mut owner = Self::new(
            Arc::new(PgSupportTicketRead::new(
                pool,
                holding,
                catalogue,
                clock,
                visibility,
            )),
            scopes,
        );
        owner.holding_id = Some(holding_id);
        owner
    }

    pub fn production<C: Clock + Send + Sync + 'static>(
        pool: DatabasePool,
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
    ) -> (Target, Self) {
        let mut owner = Self::for_pool(
            pool.clone(),
            holding.clone(),
            catalogue.clone(),
            clock.clone(),
            Arc::new(PgSupportScopePort::new(pool)),
            Arc::new(PgSupportSourceVisibility::new(
                holding.clone(),
                catalogue,
                clock,
            )),
        );
        owner.holding_id = Some(holding.as_str().to_owned());
        (Self::target(), owner)
    }

    pub fn registered<C: Clock + Send + Sync + 'static>(
        pool: DatabasePool,
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        current: &AuthorizedWorkContext,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let authority = PgSupportAuthority::from_context(current)?;
        if authority.authority.holding_id != holding.as_str() {
            return Err(record_denied());
        }
        let mut owner = Self::for_pool(
            pool.clone(),
            holding.clone(),
            catalogue.clone(),
            clock.clone(),
            Arc::new(PgSupportScopePort::new(pool)),
            Arc::new(PgSupportSourceVisibility::new(
                holding.clone(),
                catalogue,
                clock,
            )),
        );
        owner.authority = Some(Arc::new(authority));
        owner.holding_id = Some(holding.as_str().to_owned());
        Ok((Self::target(), Arc::new(owner)))
    }

    pub fn target() -> Target {
        Target {
            app: "support".to_owned(),
            module: "support".to_owned(),
            record_type: "ticket".to_owned(),
        }
    }
}

impl<C: Clock + Send + Sync + 'static> PgSupportTicketRead<C> {
    pub fn new(
        pool: DatabasePool,
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
        visibility: Arc<dyn SupportSourceVisibility>,
    ) -> Self {
        Self {
            pool,
            holding,
            catalogue,
            clock,
            visibility,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> SupportTicketRead for PgSupportTicketRead<C> {
    fn workspace<'a>(&'a self, scope: SupportReadScope) -> Fut<'a, TicketPage> {
        Box::pin(async move {
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let visibility = self.visibility.clone();
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let holding = holding.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let visibility = visibility.clone();
                        let scope = scope.clone();
                        Box::pin(async move {
                            lock_commercial_authority_sources(&mut *connection).await?;
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding,
                                scope.company_id.clone(),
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
                            let rows =
                                read_ticket_workspace(&mut *connection, &scope).await?;
                            let fetched = rows.len();
                            let mut visible = Vec::with_capacity(rows.len());
                            for row in rows {
                                if visibility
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
                            Ok(TicketPage {
                                rows: visible,
                                fetched,
                            })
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

fn tx_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => owner_down(),
    }
}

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

#[derive(Clone, Debug)]
struct FreshVisibilityFacts {
    scope_kind: WorkScopeKind,
    scope_node_id: Option<String>,
    active: bool,
    modules: Vec<String>,
    records_read: bool,
    pos_read: bool,
    pms_read: bool,
    pms_housekeeping: bool,
    pms_inspect: bool,
    pms_maintenance: bool,
    pms_frontdesk: bool,
    pms_reservations: bool,
    pms_cashier: bool,
    pms_reports: bool,
    pms_approve: bool,
    pms_audit: bool,
    finance_approve: bool,
}

impl FreshVisibilityFacts {
    fn pms_reader(&self, permission: &str) -> bool {
        match permission {
            "pms.read" => self.pms_read,
            "pms.housekeeping" => self.pms_housekeeping,
            "pms.inspect" => self.pms_inspect,
            "pms.maintenance" => self.pms_maintenance,
            "pms.frontdesk" => self.pms_frontdesk,
            "pms.reservations" => self.pms_reservations,
            "pms.cashier" => self.pms_cashier,
            "pms.reports" => self.pms_reports,
            "pms.approve" => self.pms_approve,
            "pms.audit" => self.pms_audit,
            "finance.approve" => self.finance_approve,
            _ => false,
        }
    }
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

fn record_visible(
    scope: &SupportReadScope,
    fresh: &FreshVisibilityFacts,
    branch: Option<&str>,
    department: Option<&str>,
) -> bool {
    if scope
        .branch_id
        .as_deref()
        .is_some_and(|selected| Some(selected) != branch)
    {
        return false;
    }
    if scope
        .department_id
        .as_deref()
        .is_some_and(|selected| Some(selected) != department)
    {
        return false;
    }
    match fresh.scope_kind {
        WorkScopeKind::Holding => true,
        WorkScopeKind::Branch => fresh.scope_node_id.as_deref() == branch,
        WorkScopeKind::Department => fresh.scope_node_id.as_deref() == department,
    }
}

fn modules_of(raw: &str) -> Vec<String> {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

async fn fresh_visibility(
    connection: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Option<FreshVisibilityFacts>, BusinessError> {
    let row = sqlx::query(
        "SELECT scope_kind,scope_node_id,modules_json,iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AS active,iam_role_allows(role,company_id,'records.read') AS records_read,iam_role_allows(role,company_id,'pos.read') AS pos_read,iam_role_allows(role,company_id,'pms.read') AS pms_read,iam_role_allows(role,company_id,'pms.housekeeping') AS pms_housekeeping,iam_role_allows(role,company_id,'pms.inspect') AS pms_inspect,iam_role_allows(role,company_id,'pms.maintenance') AS pms_maintenance,iam_role_allows(role,company_id,'pms.frontdesk') AS pms_frontdesk,iam_role_allows(role,company_id,'pms.reservations') AS pms_reservations,iam_role_allows(role,company_id,'pms.cashier') AS pms_cashier,iam_role_allows(role,company_id,'pms.reports') AS pms_reports,iam_role_allows(role,company_id,'pms.approve') AS pms_approve,iam_role_allows(role,company_id,'pms.audit') AS pms_audit,iam_role_allows(role,company_id,'finance.approve') AS finance_approve FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3",
    )
    .bind(&scope.assignment_id)
    .bind(&scope.user_id)
    .bind(scope.company_id.as_str())
    .fetch_optional(connection)
    .await
    .map_err(|_| owner_down())?;
    let Some(row) = row else {
        return Ok(None);
    };
    let Some(scope_kind) = row
        .try_get::<String, _>("scope_kind")
        .ok()
        .and_then(|raw| scope_kind_of(&raw))
    else {
        return Ok(None);
    };
    let modules_raw: String = row.try_get("modules_json").map_err(|_| owner_down())?;
    let flag = |name: &'static str| row.try_get::<bool, _>(name).map_err(|_| owner_down());
    Ok(Some(FreshVisibilityFacts {
        scope_kind,
        scope_node_id: row.try_get("scope_node_id").map_err(|_| owner_down())?,
        active: flag("active")?,
        modules: modules_of(&modules_raw),
        records_read: flag("records_read")?,
        pos_read: flag("pos_read")?,
        pms_read: flag("pms_read")?,
        pms_housekeeping: flag("pms_housekeeping")?,
        pms_inspect: flag("pms_inspect")?,
        pms_maintenance: flag("pms_maintenance")?,
        pms_frontdesk: flag("pms_frontdesk")?,
        pms_reservations: flag("pms_reservations")?,
        pms_cashier: flag("pms_cashier")?,
        pms_reports: flag("pms_reports")?,
        pms_approve: flag("pms_approve")?,
        pms_audit: flag("pms_audit")?,
        finance_approve: flag("finance_approve")?,
    }))
}

pub struct PgSupportScopePort {
    pool: DatabasePool,
}

impl PgSupportScopePort {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SupportScopePort for PgSupportScopePort {
    fn scope<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, Option<SupportReadScope>> {
        let admitted = admitted.clone();
        Box::pin(async move {
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let admitted = admitted.clone();
                        Box::pin(async move {
                            let down = || PgTransactionError::Business(owner_down());
                            let row = sqlx::query(
                                "SELECT role,version,scope_kind,scope_node_id,iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AS active,iam_role_allows(role,company_id,'support.read') AS support_read,iam_role_allows(role,company_id,'records.read') AS records_read,iam_role_allows(role,company_id,'support.create') AS support_create,iam_role_allows(role,company_id,'support.work') AS support_work,iam_role_allows(role,company_id,'support.manage') AS support_manage,iam_role_allows(role,company_id,'commerce.read') AS commerce_read FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3",
                            )
                            .bind(&admitted.assignment_id)
                            .bind(&admitted.user_id)
                            .bind(&admitted.company_id)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| down())?;
                            let Some(row) = row else {
                                return Ok(None);
                            };
                            let Some(scope_kind) = row
                                .try_get::<String, _>("scope_kind")
                                .ok()
                                .and_then(|raw| scope_kind_of(&raw))
                            else {
                                return Ok(None);
                            };
                            let flag = |name: &'static str| {
                                row.try_get::<bool, _>(name).map_err(|_| down())
                            };
                            let fresh = FreshScopeFacts {
                                role: row.try_get("role").map_err(|_| down())?,
                                version: row.try_get("version").map_err(|_| down())?,
                                scope_kind,
                                scope_node_id: row
                                    .try_get("scope_node_id")
                                    .map_err(|_| down())?,
                                active: flag("active")?,
                                support_read: flag("support_read")?,
                                records_read: flag("records_read")?,
                                support_create: flag("support_create")?,
                                support_work: flag("support_work")?,
                                support_manage: flag("support_manage")?,
                                commerce_read: flag("commerce_read")?,
                            };
                            Ok(checked_scope(&admitted, &fresh))
                        })
                    },
                )
                .await
                .map_err(tx_err)
        })
    }
}

pub struct PgSupportSourceVisibility<C: Clock + Send + Sync + 'static> {
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PgSupportSourceVisibility<C> {
    pub fn new(
        holding: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        clock: Arc<C>,
    ) -> Self {
        Self {
            holding,
            catalogue,
            clock,
        }
    }

    async fn purchase_allowed(
        &self,
        connection: &mut PgConnection,
        company: &CompanyId,
        capability: &str,
    ) -> Result<bool, BusinessError> {
        let mut reader = PgCompanyPurchaseReader::new(
            self.holding.clone(),
            company.clone(),
            connection,
            &self.catalogue,
        );
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability.to_owned()],
                    purpose: CapabilityPurpose::History,
                    mode: PackageEnforcementMode::Enforced,
                },
                self.clock.now(),
            )
            .await
            .map_err(tx_err)?;
        Ok(inspection.require_allowed().is_ok())
    }
}

impl<C: Clock + Send + Sync + 'static> SupportSourceVisibility
    for PgSupportSourceVisibility<C>
{
    fn source_visible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        scope: &'a SupportReadScope,
        raw: Option<&'a str>,
    ) -> Fut<'a, bool> {
        Box::pin(async move {
            let Some(raw) = raw else {
                return Ok(true);
            };
            let Some(reference) = parse_source_link(raw) else {
                return Ok(false);
            };
            if !matches!(
                reference.kind.as_str(),
                "pos_sale" | "asset" | "pms_record"
            ) {
                return Ok(false);
            }
            let Some(fresh) = fresh_visibility(connection, scope).await? else {
                return Ok(false);
            };
            if !fresh.active {
                return Ok(false);
            }
            match reference.kind.as_str() {
                "pos_sale" => {
                    if !fresh.pos_read
                        || scope.department_id.is_some()
                        || !self
                            .purchase_allowed(connection, &scope.company_id, "pos.sales")
                            .await?
                    {
                        return Ok(false);
                    }
                    let Some(source) = read_pos_source(
                        connection,
                        &scope.company_id,
                        &reference.id,
                    )
                    .await
                    .map_err(tx_err)?
                    else {
                        return Ok(false);
                    };
                    let record = source.data();
                    Ok(record_visible(
                        scope,
                        &fresh,
                        record.branch_id.as_deref(),
                        record.department_id.as_deref(),
                    ))
                }
                "asset" => {
                    if !fresh.records_read
                        || !fresh
                            .modules
                            .iter()
                            .any(|module| module == "assets")
                        || !self
                            .purchase_allowed(connection, &scope.company_id, "assets.register")
                            .await?
                    {
                        return Ok(false);
                    }
                    let Some(source) = read_asset_source(
                        connection,
                        &scope.company_id,
                        &reference.id,
                    )
                    .await
                    .map_err(tx_err)?
                    else {
                        return Ok(false);
                    };
                    let record = source.data();
                    Ok(record_visible(
                        scope,
                        &fresh,
                        record.branch_id.as_deref(),
                        record.department_id.as_deref(),
                    ))
                }
                "pms_record" => {
                    if !fresh.pms_read
                        || scope.department_id.is_some()
                        || !self
                            .purchase_allowed(connection, &scope.company_id, "pms.front-desk")
                            .await?
                    {
                        return Ok(false);
                    }
                    let Some(source) = read_pms_source(
                        connection,
                        &scope.company_id,
                        &reference.id,
                    )
                    .await
                    .map_err(tx_err)?
                    else {
                        return Ok(false);
                    };
                    let record = source.data();
                    if !record_visible(
                        scope,
                        &fresh,
                        record.branch_id.as_deref(),
                        record.department_id.as_deref(),
                    ) {
                        return Ok(false);
                    }
                    Ok(source
                        .require_reader(&scope.user_id, |permission| {
                            fresh.pms_reader(permission)
                        })
                        .is_ok())
                }
                _ => Ok(false),
            }
        })
    }
}

impl OwnerQuery for SupportOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            if admitted.target != Self::target()
                || admitted.record_version < 1
                || admitted.identity_version < 0
                || admitted.prepared_at <= 0
                || admitted.limit == 0
                || admitted.limit > MAX_LIMIT
                || admitted.offset > MAX_OFFSET
                || admitted.fields.is_empty()
                || admitted.fields.iter().any(|plan| !valid_field(&plan.field))
            {
                return Err(invalid());
            }
            super::assignment::validate_assignment(admitted)?;
            if matches!(admitted.assignment_scope, WorkScopeKind::Holding)
                && (admitted.branch_id.is_some() || admitted.department_id.is_some())
            {
                return Err(record_denied());
            }
            if admitted.agg.is_some() {
                return Err(agg_denied());
            }
            if !admitted.filters.is_empty() {
                return Err(invalid());
            }
            let sort_ok = admitted.sorts.is_empty()
                || (admitted.sorts.len() == 1
                    && admitted.sorts[0].field == "updated_at"
                    && admitted.sorts[0].descending
                    && admitted
                        .fields
                        .iter()
                        .any(|plan| plan.field == "updated_at"));
            if !sort_ok {
                return Err(invalid());
            }
            if admitted.fields.len() > MAX_FIELDS {
                return Err(invalid());
            }
            let mut seen = std::collections::BTreeSet::new();
            if admitted
                .fields
                .iter()
                .any(|plan| !seen.insert(plan.field.as_str()))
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
            if self
                .holding_id
                .as_deref()
                .is_some_and(|holding| holding != admitted.holding_id)
            {
                return Err(record_denied());
            }
            let authority = match &self.authority {
                Some(port) => Some(port.authority(admitted).await?),
                None => None,
            };
            if let Some(authority) = &authority {
                if authority.user_id != admitted.user_id
                    || authority.holding_id != admitted.holding_id
                    || authority.company_id != admitted.company_id
                    || authority.branch_id != admitted.branch_id
                    || authority.department_id != admitted.department_id
                    || authority.org_wide != admitted.org_wide
                    || authority.assignment_id != admitted.assignment_id
                    || authority.assignment_version != admitted.assignment_version
                    || authority.assignment_scope != admitted.assignment_scope
                    || authority.assignment_scope_node_id
                        != admitted.assignment_scope_node_id
                    || authority.identity_version != admitted.identity_version
                    || !admitted.roles.iter().any(|role| role == &authority.role)
                {
                    return Err(record_denied());
                }
                if authority.expires_at <= admitted.prepared_at {
                    return Err(expired());
                }
            }
            let scope = match self.scopes.scope(admitted).await {
                Ok(Some(scope)) => scope,
                Ok(None) => return Err(record_denied()),
                Err(_) => return Err(owner_down()),
            };
            if !scope_ok(&scope, admitted) || (!scope.support_read && !scope.records_read) {
                return Err(record_denied());
            }
            if !scope.support_read
                && admitted
                    .fields
                    .iter()
                    .any(|plan| OWN_RESTRICTED_FIELDS.contains(&plan.field.as_str()))
            {
                return Err(field_denied());
            }
            if let Some(authority) = &authority {
                if scope.role != authority.role
                    || scope.support_read != authority.support_read
                    || scope.records_read != authority.records_read
                    || scope.support_create != authority.support_create
                    || scope.support_work != authority.support_work
                    || scope.support_manage != authority.support_manage
                    || scope.commerce_read != authority.commerce_read
                {
                    return Err(record_denied());
                }
            }
            let mut page = self.read.workspace(scope.clone()).await?;
            let fresh = match self.scopes.scope(admitted).await {
                Ok(Some(fresh)) => fresh,
                Ok(None) => return Err(record_denied()),
                Err(_) => return Err(owner_down()),
            };
            if !scope_ok(&fresh, admitted) || !same_scope(&scope, &fresh) {
                return Err(record_denied());
            }
            page.rows.sort_by(|left, right| {
                right
                    .updated_at
                    .cmp(&left.updated_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            let end = (admitted.offset as usize)
                .checked_add(admitted.limit as usize)
                .ok_or_else(|| invalid())?;
            if page.fetched >= OWNER_ROW_CAP && page.rows.len() < end {
                return Err(invalid());
            }
            let mut out = Vec::new();
            for row in page.rows
                .iter()
                .skip(admitted.offset as usize)
                .take(admitted.limit as usize)
            {
                let mut values = BTreeMap::new();
                for plan in &admitted.fields {
                    let value = ticket_val(row, &plan.field)?;
                    if !plan.masked && !value.valid() {
                        return Err(owner_down());
                    }
                    values.insert(plan.field.clone(), value);
                }
                out.push(values);
            }
            Ok(OwnerReply::Rows(out))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use std::collections::VecDeque;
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

    fn scope() -> SupportReadScope {
        SupportReadScope {
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            user_id: "u1".to_owned(),
            assignment_id: "a1".to_owned(),
            role: "support_agent".to_owned(),
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: true,
            support_manage: false,
            commerce_read: false,
        }
    }

    fn ticket(id: &str, title: &str) -> SupportTicketWorkspaceRow {
        SupportTicketWorkspaceRow {
            id: id.to_owned(),
            title: title.to_owned(),
            status: "open".to_owned(),
            due_date: None,
            owner_id: Some("u9".to_owned()),
            version: 2,
            updated_at: 20,
            source_kind: "report".to_owned(),
            source_record_json: None,
            issue: Some("Broken".to_owned()),
            resolution: None,
            owner_name: Some("Owner Nine".to_owned()),
            customer_name: None,
            order_number: None,
        }
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: SupportOwnerQuery::target(),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["support_agent".to_owned()],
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
        rows: Vec<SupportTicketWorkspaceRow>,
        calls: Arc<AtomicUsize>,
    }

    impl SupportTicketRead for FakeRead {
        fn workspace<'a>(&'a self, _scope: SupportReadScope) -> Fut<'a, TicketPage> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let fetched = self.rows.len();
            let rows = self.rows.clone();
            Box::pin(async move { Ok(TicketPage { rows, fetched }) })
        }
    }

    struct FakePort {
        scope: Option<SupportReadScope>,
    }

    impl SupportScopePort for FakePort {
        fn scope<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, Option<SupportReadScope>> {
            let scope = self.scope.clone();
            Box::pin(async move { Ok(scope) })
        }
    }

    struct SeqPort {
        scopes: Mutex<VecDeque<Option<SupportReadScope>>>,
    }

    impl SupportScopePort for SeqPort {
        fn scope<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, Option<SupportReadScope>> {
            let scope = self.scopes.lock().unwrap().pop_front().unwrap_or(None);
            Box::pin(async move { Ok(scope) })
        }
    }

    fn owner_seq(
        scopes: Vec<Option<SupportReadScope>>,
        rows: Vec<SupportTicketWorkspaceRow>,
    ) -> (SupportOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            SupportOwnerQuery::new(
                Arc::new(FakeRead {
                    rows,
                    calls: calls.clone(),
                }),
                Arc::new(SeqPort {
                    scopes: Mutex::new(scopes.into()),
                }),
            ),
            calls,
        )
    }

    fn owner(
        rows: Vec<SupportTicketWorkspaceRow>,
        scope: Option<SupportReadScope>,
    ) -> (SupportOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            SupportOwnerQuery::new(
                Arc::new(FakeRead {
                    rows,
                    calls: calls.clone(),
                }),
                Arc::new(FakePort { scope }),
            ),
            calls,
        )
    }

    fn authority() -> SupportAuthority {
        SupportAuthority {
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            assignment_id: "a1".to_owned(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Branch,
            assignment_scope_node_id: Some("b1".to_owned()),
            identity_version: 1,
            expires_at: 1000,
            role: "support_agent".to_owned(),
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: true,
            support_manage: false,
            commerce_read: false,
        }
    }

    struct FakeAuthority {
        authority: SupportAuthority,
    }

    impl SupportAuthorityPort for FakeAuthority {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, SupportAuthority> {
            let authority = self.authority.clone();
            Box::pin(async move { Ok(authority) })
        }
    }

    fn owner_with_authority(
        rows: Vec<SupportTicketWorkspaceRow>,
        scope: Option<SupportReadScope>,
        authority: SupportAuthority,
    ) -> (SupportOwnerQuery, Arc<AtomicUsize>) {
        let (mut owner, calls) = owner(rows, scope);
        owner.authority = Some(Arc::new(FakeAuthority { authority }));
        (owner, calls)
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    #[test]
    fn projects_fields_and_slices_rows() {
        let (owner, calls) = owner(
            vec![ticket("t1", "First"), ticket("t2", "Second")],
            Some(scope()),
        );
        let mut admitted = admitted(vec![
            ("id", false),
            ("title", false),
            ("version", true),
            ("owner_name", false),
            ("due_date", false),
        ]);
        admitted.limit = 1;
        let reply = block_on(owner.query(&admitted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("t1".to_owned()));
        assert_eq!(rows[0]["title"], Val::Text("First".to_owned()));
        assert_eq!(rows[0]["version"], Val::Int(2));
        assert_eq!(rows[0]["owner_name"], Val::Text("Owner Nine".to_owned()));
        assert_eq!(rows[0]["due_date"], Val::Null);
    }

    #[test]
    fn wrong_company_scope_fails_before_reader() {
        let mut wrong = scope();
        wrong.company_id = CompanyId::new("c2").unwrap();
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(wrong));
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_permissions_and_missing_scope_fail_before_reader() {
        let mut limited = scope();
        limited.support_read = false;
        limited.records_read = false;
        let (limited_owner, calls) = owner(vec![ticket("t1", "First")], Some(limited));
        let error = block_on(limited_owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let (missing, _) = owner(vec![ticket("t1", "First")], None);
        let error = block_on(missing.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn records_only_scope_denies_identity_and_case_fields_before_reader() {
        let mut own = scope();
        own.support_read = false;
        own.records_read = true;
        let (denied_owner, calls) = owner(vec![ticket("t1", "First")], Some(own.clone()));
        for field in ["owner_id", "owner_name", "customer_name", "issue", "resolution", "order_number"] {
            let error = block_on(denied_owner.query(&admitted(vec![(field, false)]))).unwrap_err();
            assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (allowed_owner, allowed_calls) = owner(vec![ticket("t1", "First")], Some(own));
        let reply = block_on(
            allowed_owner.query(&admitted(vec![
                ("id", false),
                ("title", false),
                ("status", false),
            ])),
        )
        .unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["title"], Val::Text("First".to_owned()));
        assert_eq!(allowed_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn foreign_role_and_branch_mismatch_fail_closed() {
        let mut foreign_role = scope();
        foreign_role.role = "holding_owner".to_owned();
        let (role_owner, calls) = owner(vec![ticket("t1", "First")], Some(foreign_role));
        let error = block_on(role_owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut wrong_branch = scope();
        wrong_branch.branch_id = Some("b2".to_owned());
        let (owner, _) = owner(vec![ticket("t1", "First")], Some(wrong_branch));
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn scope_narrower_than_admitted_selection_fails_before_reader() {
        let mut branch_scope = scope();
        branch_scope.department_id = Some("d1".to_owned());
        let (branch_owner, calls) = owner(vec![ticket("t1", "First")], Some(branch_scope));
        let error =
            block_on(branch_owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut holding_scope = scope();
        let (holding_owner, calls) = owner(vec![ticket("t1", "First")], Some(holding_scope.clone()));
        let mut holding = admitted(vec![("id", false)]);
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.org_wide = true;
        holding.branch_id = None;
        holding.assignment_scope_node_id = None;
        let error = block_on(holding_owner.query(&holding)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        holding_scope.branch_id = None;
        let (valid_owner, valid_calls) = owner(vec![ticket("t1", "First")], Some(holding_scope));
        let reply = block_on(valid_owner.query(&holding)).unwrap();
        let OwnerReply::Rows(_) = reply else {
            panic!("rows expected");
        };
        assert_eq!(valid_calls.load(Ordering::SeqCst), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_or_scope_fails_before_reader() {
        let mut wrong_assignment = scope();
        wrong_assignment.assignment_id = "a2".to_owned();
        let (assignment_owner, calls) =
            owner(vec![ticket("t1", "First")], Some(wrong_assignment));
        let error =
            block_on(assignment_owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let mut wrong_node = admitted(vec![("id", false)]);
        wrong_node.assignment_scope_node_id = Some("b2".to_owned());
        let error = block_on(owner.query(&wrong_node)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut wrong_kind = admitted(vec![("id", false)]);
        wrong_kind.assignment_scope = WorkScopeKind::Holding;
        let error = block_on(owner.query(&wrong_kind)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn shared_assignment_shape_and_holding_node_fail_before_reader() {
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let mut blank = admitted(vec![("id", false)]);
        blank.assignment_id = String::new();
        assert_eq!(
            code(block_on(owner.query(&blank)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut negative = admitted(vec![("id", false)]);
        negative.assignment_version = -1;
        assert_eq!(
            code(block_on(owner.query(&negative)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted(vec![("id", false)]);
        holding_node.assignment_scope = WorkScopeKind::Holding;
        holding_node.org_wide = true;
        holding_node.branch_id = None;
        holding_node.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&holding_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut branch_wide = admitted(vec![("id", false)]);
        branch_wide.org_wide = true;
        assert_eq!(
            code(block_on(owner.query(&branch_wide)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department_mismatch = admitted(vec![("id", false)]);
        department_mismatch.assignment_scope = WorkScopeKind::Department;
        department_mismatch.branch_id = None;
        department_mismatch.department_id = Some("d1".to_owned());
        department_mismatch.assignment_scope_node_id = Some("d2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&department_mismatch)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn holding_and_department_assignments_project_rows() {
        let mut holding_scope = scope();
        holding_scope.branch_id = None;
        let (holding_owner, calls) =
            owner(vec![ticket("t1", "First")], Some(holding_scope));
        let mut holding = admitted(vec![("id", false)]);
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.org_wide = true;
        holding.branch_id = None;
        holding.assignment_scope_node_id = None;
        let reply = block_on(holding_owner.query(&holding)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut department_scope = scope();
        department_scope.branch_id = None;
        department_scope.department_id = Some("d1".to_owned());
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(department_scope));
        let mut department = admitted(vec![("id", false)]);
        department.assignment_scope = WorkScopeKind::Department;
        department.branch_id = None;
        department.department_id = Some("d1".to_owned());
        department.assignment_scope_node_id = Some("d1".to_owned());
        let reply = block_on(owner.query(&department)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("t1".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unsupported_field_filter_sort_and_agg_fail_closed() {
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let error = block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        let error =
            block_on(owner.query(&admitted(vec![("source_record_json", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_FIELD_DENIED");
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "id".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("t1".to_owned())],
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
    fn permission_or_role_change_after_read_fails_before_projection() {
        let mut revoked = scope();
        revoked.support_read = false;
        revoked.records_read = true;
        let (owner, _) = owner_seq(
            vec![Some(scope()), Some(revoked)],
            vec![ticket("t1", "First")],
        );
        let error = block_on(owner.query(&admitted(vec![("issue", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let mut role_changed = scope();
        role_changed.role = "support_manager".to_owned();
        let (owner, _) = owner_seq(
            vec![Some(scope()), Some(role_changed)],
            vec![ticket("t1", "First")],
        );
        let mut both_roles = admitted(vec![("id", false)]);
        both_roles.roles = vec!["support_agent".to_owned(), "support_manager".to_owned()];
        let error = block_on(owner.query(&both_roles)).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let (owner, _) = owner_seq(
            vec![Some(scope()), None],
            vec![ticket("t1", "First")],
        );
        let error = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err();
        assert_eq!(code(error), "WORKSPACE_QUERY_RECORD_DENIED");
        let (owner, calls) = owner_seq(
            vec![Some(scope()), Some(scope())],
            vec![ticket("t1", "First")],
        );
        let reply = block_on(owner.query(&admitted(vec![("issue", false)]))).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["issue"], Val::Text("Broken".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn paginated_requery_projects_page_and_denies_after_scope_change() {
        let (page_owner, calls) = owner(
            vec![ticket("t1", "First"), ticket("t2", "Second")],
            Some(scope()),
        );
        let mut second_page = admitted(vec![("id", false), ("title", false)]);
        second_page.limit = 1;
        second_page.offset = 1;
        let reply = block_on(page_owner.query(&second_page)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("t2".to_owned()));
        assert_eq!(rows[0]["title"], Val::Text("Second".to_owned()));
        let mut beyond = admitted(vec![("id", false)]);
        beyond.offset = 2;
        let reply = block_on(page_owner.query(&beyond)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert!(rows.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let mut oversized = admitted(vec![("id", false)]);
        oversized.offset = MAX_OFFSET + 1;
        assert_eq!(
            code(block_on(owner.query(&oversized)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (owner, calls) = owner_seq(
            vec![Some(scope()), Some(scope()), None],
            vec![ticket("t1", "First"), ticket("t2", "Second")],
        );
        let mut first_page = admitted(vec![("id", false)]);
        first_page.limit = 1;
        let reply = block_on(owner.query(&first_page)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        let mut next_page = admitted(vec![("id", false)]);
        next_page.limit = 1;
        next_page.offset = 1;
        assert_eq!(
            code(block_on(owner.query(&next_page)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut role_changed = scope();
        role_changed.role = "support_manager".to_owned();
        let (owner, calls) = owner_seq(
            vec![
                Some(scope()),
                Some(scope()),
                Some(scope()),
                Some(role_changed),
            ],
            vec![ticket("t1", "First"), ticket("t2", "Second")],
        );
        let mut both_roles = admitted(vec![("id", false)]);
        both_roles.roles = vec!["support_agent".to_owned(), "support_manager".to_owned()];
        both_roles.limit = 1;
        let reply = block_on(owner.query(&both_roles)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        both_roles.offset = 1;
        assert_eq!(
            code(block_on(owner.query(&both_roles)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn page_order_is_updated_at_desc_then_id_asc_regardless_of_owner_order() {
        let mut newest = ticket("t2", "Second");
        newest.updated_at = 30;
        let mut tied_b = ticket("t3", "Third");
        tied_b.updated_at = 20;
        let mut tied_a = ticket("t1", "First");
        tied_a.updated_at = 20;
        let (owner, calls) = owner(vec![tied_b, tied_a, newest], Some(scope()));
        let mut first = admitted(vec![("id", false), ("updated_at", false)]);
        first.limit = 2;
        first.sorts = vec![Sort {
            field: "updated_at".to_owned(),
            descending: true,
        }];
        let reply = block_on(owner.query(&first)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["id"], Val::Text("t2".to_owned()));
        assert_eq!(rows[1]["id"], Val::Text("t1".to_owned()));
        let mut second = admitted(vec![("id", false)]);
        second.limit = 1;
        second.offset = 2;
        let reply = block_on(owner.query(&second)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows[0]["id"], Val::Text("t3".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn window_beyond_bounded_owner_rows_fails_closed() {
        let items: Vec<SupportTicketWorkspaceRow> = (0..OWNER_ROW_CAP)
            .map(|index| ticket(&format!("t{index}"), "T"))
            .collect();
        let (owner, calls) = owner(items, Some(scope()));
        let mut within = admitted(vec![("id", false)]);
        within.limit = 10;
        let reply = block_on(owner.query(&within)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 10);
        let mut beyond = admitted(vec![("id", false)]);
        beyond.offset = OWNER_ROW_CAP as u32;
        beyond.limit = 1;
        assert_eq!(
            code(block_on(owner.query(&beyond)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut partial = admitted(vec![("id", false)]);
        partial.offset = (OWNER_ROW_CAP - 10) as u32;
        partial.limit = 20;
        assert_eq!(
            code(block_on(owner.query(&partial)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn updated_at_desc_sort_and_duplicate_fields_project_or_fail_closed() {
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let mut sorted = admitted(vec![("id", false), ("updated_at", false)]);
        sorted.sorts = vec![Sort {
            field: "updated_at".to_owned(),
            descending: true,
        }];
        let reply = block_on(owner.query(&sorted)).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["updated_at"], Val::Int(20));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        sorted.sorts[0].descending = false;
        assert_eq!(
            code(block_on(owner.query(&sorted)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let duplicated = admitted(vec![("id", false), ("id", false)]);
        assert_eq!(
            code(block_on(owner.query(&duplicated)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_revision_and_wrong_target_fail_closed() {
        let (owner, calls) = owner(vec![ticket("t1", "First")], Some(scope()));
        let mut stale = admitted(vec![("id", false)]);
        stale.record_version = 0;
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

    fn fresh_scope() -> FreshScopeFacts {
        FreshScopeFacts {
            role: "support_agent".to_owned(),
            version: 1,
            scope_kind: WorkScopeKind::Branch,
            scope_node_id: Some("b1".to_owned()),
            active: true,
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: true,
            support_manage: false,
            commerce_read: false,
        }
    }

    fn fresh_visibility() -> FreshVisibilityFacts {
        FreshVisibilityFacts {
            scope_kind: WorkScopeKind::Branch,
            scope_node_id: Some("b1".to_owned()),
            active: true,
            modules: vec!["support".to_owned()],
            records_read: false,
            pos_read: false,
            pms_read: false,
            pms_housekeeping: false,
            pms_inspect: false,
            pms_maintenance: false,
            pms_frontdesk: false,
            pms_reservations: false,
            pms_cashier: false,
            pms_reports: false,
            pms_approve: false,
            pms_audit: false,
            finance_approve: false,
        }
    }

    #[test]
    fn fresh_scope_denies_stale_version_kind_role_and_inactive() {
        let admitted = admitted(vec![("id", false)]);
        let scope = checked_scope(&admitted, &fresh_scope()).expect("current assignment");
        assert!(scope.support_read && scope.support_work && !scope.records_read);
        let mut stale = fresh_scope();
        stale.version = 2;
        assert!(checked_scope(&admitted, &stale).is_none());
        let mut inactive = fresh_scope();
        inactive.active = false;
        assert!(checked_scope(&admitted, &inactive).is_none());
        let mut kind = fresh_scope();
        kind.scope_kind = WorkScopeKind::Department;
        kind.scope_node_id = Some("d1".to_owned());
        assert!(checked_scope(&admitted, &kind).is_none());
        let mut role = fresh_scope();
        role.role = "holding_owner".to_owned();
        assert!(checked_scope(&admitted, &role).is_none());
        let mut no_read = fresh_scope();
        no_read.support_read = false;
        let scope = checked_scope(&admitted, &no_read).expect("assignment itself current");
        assert!(!scope.support_read && !scope.records_read);
    }

    #[test]
    fn record_visible_denies_node_and_selection_mismatch() {
        let selected = scope();
        let fresh = fresh_visibility();
        assert!(record_visible(&selected, &fresh, Some("b1"), None));
        assert!(!record_visible(&selected, &fresh, Some("b2"), None));
        assert!(!record_visible(&selected, &fresh, None, None));
        let mut holding = fresh_visibility();
        holding.scope_kind = WorkScopeKind::Holding;
        holding.scope_node_id = None;
        let mut unselected = scope();
        unselected.branch_id = None;
        assert!(record_visible(&unselected, &holding, Some("b9"), Some("d9")));
        assert!(!record_visible(&unselected, &fresh, Some("b2"), None));
        assert!(!fresh.pms_reader("pms.read"));
        assert!(!fresh.pms_reader("generated.permission"));
    }

    #[test]
    fn context_authority_stale_wrong_scope_and_expired_fail_before_reader() {
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            authority(),
        );
        let reply = block_on(owner.query(&admitted(vec![("id", false)]))).unwrap();
        let OwnerReply::Rows(rows) = reply else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut stale = authority();
        stale.assignment_version = 2;
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            stale,
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut wrong_company = authority();
        wrong_company.company_id = "c2".to_owned();
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            wrong_company,
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut wrong_role = authority();
        wrong_role.role = "holding_owner".to_owned();
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            wrong_role,
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut flag_mismatch = authority();
        flag_mismatch.support_work = false;
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            flag_mismatch,
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut expired_authority = authority();
        expired_authority.expires_at = 100;
        let (owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            expired_authority,
        );
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_CONTEXT_EXPIRED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (mut owner, calls) = owner_with_authority(
            vec![ticket("t1", "First")],
            Some(scope()),
            authority(),
        );
        owner.holding_id = Some("h1".to_owned());
        let mut wrong_holding = admitted(vec![("id", false)]);
        wrong_holding.holding_id = "h2".to_owned();
        assert_eq!(
            code(block_on(owner.query(&wrong_holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
