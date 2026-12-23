use super::*;
use crate::workspace_query_http::WorkspaceQuerySources;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, TimestampMillis};
use erpx_pos_server::public::read::{
    MAX_SALES, PERMISSION_POS_READ, PgPosWorkspaceRead, PosReadActor, PosSaleRow,
    PosWorkspaceEntitlements, PosWorkspaceQuery, PosWorkspaceTab, SALES_PAGE_SIZE, SEARCH_MAX_CHARS,
    pos_workspace,
};
use sqlx::{PgConnection, Row};

pub trait PosActorPort: Send + Sync {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, PosAuthority>;
}

#[derive(Clone, Debug)]
pub struct PosAuthority {
    pub actor: PosReadActor,
    pub entitlements: PosWorkspaceEntitlements,
}

pub struct DenyPosActorPort;

impl PosActorPort for DenyPosActorPort {
    fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
        Box::pin(async move { Err(record_denied()) })
    }
}

pub fn pos_actor_from_context(
    current: &AuthorizedWorkContext,
) -> Result<PosReadActor, BusinessError> {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    if assignment.revoked || assignment.company_id != workspace.company_id {
        return Err(record_denied());
    }
    match assignment.scope_kind {
        WorkScopeKind::Holding => {}
        WorkScopeKind::Branch => {
            if assignment.scope_node_id.is_none()
                || assignment.scope_node_id != workspace.branch_id
            {
                return Err(invalid());
            }
        }
        WorkScopeKind::Department => {
            if assignment.scope_node_id.is_none()
                || assignment.scope_node_id != workspace.department_id
            {
                return Err(invalid());
            }
        }
    }
    current.require_permission(PERMISSION_POS_READ)?;
    if current.expires_at() <= 0 || !valid_id(current.user_id().as_str()) {
        return Err(invalid());
    }
    let org_wide = assignment.scope_kind == WorkScopeKind::Holding;
    Ok(PosReadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: if org_wide {
            None
        } else {
            workspace.branch_id.clone()
        },
        department_id: if org_wide {
            None
        } else {
            workspace.department_id.clone()
        },
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

pub trait PosContextPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        current: &'a AuthorizedWorkContext,
    ) -> Fut<'a, PosReadActor>;
}

pub struct PosWorkContextActorPort;

impl PosContextPort for PosWorkContextActorPort {
    fn actor<'a>(
        &'a self,
        current: &'a AuthorizedWorkContext,
    ) -> Fut<'a, PosReadActor> {
        Box::pin(async move { pos_actor_from_context(current) })
    }
}

pub trait PosEntitlementsPort: Send + Sync {
    fn entitlements<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        holding: &'a HoldingId,
        company: &'a CompanyId,
        now: TimestampMillis,
    ) -> Fut<'a, PosWorkspaceEntitlements>;
}

pub struct PgPosActorPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    host: String,
    proof: DeviceProof,
    workspace: HoldingWorkspaceRequest,
    entitlements: Arc<dyn PosEntitlementsPort>,
}

impl PgPosActorPort {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        host: String,
        proof: DeviceProof,
        mut workspace: HoldingWorkspaceRequest,
        entitlements: Arc<dyn PosEntitlementsPort>,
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
            entitlements,
        })
    }
}

impl PosActorPort for PgPosActorPort {
    fn authority<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
        let authorizer = self.authorizer.clone();
        let holding = self.holding.clone();
        let host = self.host.clone();
        let proof = self.proof.clone();
        let workspace = self.workspace.clone();
        let entitlements = self.entitlements.clone();
        let expected_company = workspace.company_id.clone();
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
        let prepared_at = admitted.prepared_at;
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
                        permission: WorkPermissionRequirement::Exact(
                            PERMISSION_POS_READ.to_owned(),
                        ),
                        module: Some("pos".to_owned()),
                        destination: "pos".to_owned(),
                        api: true,
                    },
                    WorkspaceQuerySources,
                    move |connection, current| {
                        let holding = holding.clone();
                        let admitted_holding = admitted_holding.clone();
                        let admitted_company = admitted_company.clone();
                        let admitted_user = admitted_user.clone();
                        let admitted_session = admitted_session.clone();
                        let admitted_assignment = admitted_assignment.clone();
                        let admitted_scope_node = admitted_scope_node.clone();
                        let admitted_branch = admitted_branch.clone();
                        let admitted_department = admitted_department.clone();
                        let entitlements = entitlements.clone();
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
                            let actor = pos_actor_from_context(current)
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
                            {
                                return Err(PgTransactionError::Business(record_denied()));
                            }
                            let now = TimestampMillis::new(prepared_at);
                            let entitlements = entitlements
                                .entitlements(connection, &holding, &workspace.company_id, now)
                                .await
                                .map_err(PgTransactionError::Business)?;
                            Ok(PosAuthority { actor, entitlements })
                        })
                    },
                )
                .await;
            match fresh {
                Ok(authority) => Ok(authority),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(owner_down()),
            }
        })
    }
}

#[derive(Clone, Debug)]
pub struct SaleFetch {
    pub search: String,
    pub selected: Option<String>,
    pub states: Option<BTreeSet<String>>,
    pub numbers: Option<BTreeSet<String>>,
    pub ids: Option<BTreeSet<String>>,
    pub parties: Option<BTreeSet<String>>,
    pub offset: usize,
    pub limit: usize,
}

const MAX_SCAN_PAGES: usize =
    (MAX_OFFSET as usize + MAX_LIMIT as usize + SALES_PAGE_SIZE - 1) / SALES_PAGE_SIZE + 1;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub trait PosSaleRead: Send + Sync {
    fn sales<'a>(
        &'a self,
        actor: &'a PosReadActor,
        entitlements: &'a PosWorkspaceEntitlements,
        fetch: &'a SaleFetch,
        now: TimestampMillis,
    ) -> Fut<'a, Vec<PosSaleRow>>;
}

struct Collector {
    states: Option<BTreeSet<String>>,
    numbers: Option<BTreeSet<String>>,
    ids: Option<BTreeSet<String>>,
    parties: Option<BTreeSet<String>>,
    selected: Option<String>,
    offset: usize,
    limit: usize,
    matched: usize,
    pages: usize,
    rows: Vec<PosSaleRow>,
}

impl Collector {
    fn new(fetch: &SaleFetch) -> Self {
        Self {
            states: fetch.states.clone(),
            numbers: fetch.numbers.clone(),
            ids: fetch.ids.clone(),
            parties: fetch.parties.clone(),
            selected: fetch.selected.clone(),
            offset: fetch.offset,
            limit: fetch.limit,
            matched: 0,
            pages: 0,
            rows: Vec::new(),
        }
    }

    fn push(&mut self, actor: &PosReadActor, page: &[PosSaleRow]) -> Result<bool, BusinessError> {
        self.pages += 1;
        if self.pages > MAX_SCAN_PAGES {
            return Err(owner_down());
        }
        if page
            .iter()
            .any(|sale| !actor.in_scope(&sale.company_id, Some(&sale.branch_id)))
        {
            return Err(record_denied());
        }
        for sale in page {
            if self
                .states
                .as_ref()
                .is_some_and(|states| !states.contains(&sale.state))
            {
                continue;
            }
            if self
                .numbers
                .as_ref()
                .is_some_and(|numbers| !numbers.contains(&sale.number))
            {
                continue;
            }
            if let Some(ids) = &self.ids {
                if !ids.contains(&sale.id) {
                    if self.selected.is_some() {
                        return Err(owner_down());
                    }
                    continue;
                }
            }
            if let Some(parties) = &self.parties {
                let matched = sale
                    .party_id
                    .as_ref()
                    .is_some_and(|party| parties.contains(party));
                if !matched {
                    continue;
                }
            }
            if self.rows.len() >= self.limit {
                return Ok(true);
            }
            verify_selected(sale, self.selected.as_deref())?;
            self.matched += 1;
            if self.matched <= self.offset {
                continue;
            }
            self.rows.push(sale.clone());
        }
        Ok(self.rows.len() >= self.limit)
    }
}

fn text_ok(value: &str, maximum: usize) -> bool {
    !value.is_empty() && value.chars().count() <= maximum && !value.chars().any(char::is_control)
}

fn date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.chars().count() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

fn currency_ok(value: &str) -> bool {
    value.chars().count() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase())
}

fn amount_ok(value: i64) -> bool {
    (0..=MAX_SAFE_INTEGER).contains(&value)
}

fn header_valid(sale: &PosSaleRow, actor: &PosReadActor, register: bool) -> bool {
    RecordId::new(&sale.id).is_ok()
        && actor.in_scope(&sale.company_id, Some(&sale.branch_id))
        && RecordId::new(&sale.branch_id).is_ok()
        && RecordId::new(&sale.register_id).is_ok()
        && register
        && RecordId::new(&sale.shift_id).is_ok()
        && text_ok(&sale.number, 200)
        && date_ok(&sale.business_date)
        && SALE_STATES.contains(&sale.state.as_str())
        && currency_ok(&sale.currency)
        && sale
            .party_id
            .as_deref()
            .is_none_or(|party| RecordId::new(party).is_ok())
        && amount_ok(sale.subtotal_minor)
        && amount_ok(sale.tax_minor)
        && amount_ok(sale.discount_minor)
        && amount_ok(sale.total_minor)
        && RecordId::new(&sale.created_by).is_ok()
        && amount_ok(sale.created_at)
        && amount_ok(sale.version)
        && sale.version >= 1
}

async fn register_ok(
    connection: &mut PgConnection,
    actor: &PosReadActor,
    sale: &PosSaleRow,
) -> Result<bool, PgTransactionError<BusinessError>> {
    let rows = sqlx::query(
        "SELECT r.id,r.company_id,r.branch_id,r.warehouse_id,r.name,r.mode,r.version,\
         w.name warehouse_name \
         FROM pos_registers r JOIN commerce_warehouses w ON w.id=r.warehouse_id \
         WHERE r.id=$1 AND r.company_id=$2 AND ($3::text IS NULL OR r.branch_id=$3) LIMIT 2",
    )
    .bind(&sale.register_id)
    .bind(actor.company_id().as_str())
    .bind(actor.branch_id().map(|value| value.as_str()))
    .fetch_all(&mut *connection)
    .await?;
    if rows.len() > 1 {
        return Err(owner_down().into());
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(false);
    };
    let id: String = row.try_get("id")?;
    let company_id: String = row.try_get("company_id")?;
    let branch_id: String = row.try_get("branch_id")?;
    let warehouse_id: String = row.try_get("warehouse_id")?;
    let name: String = row.try_get("name")?;
    let mode: String = row.try_get("mode")?;
    let version: i64 = row.try_get("version")?;
    let warehouse_name: String = row.try_get("warehouse_name")?;
    Ok(RecordId::new(&id).is_ok()
        && actor.in_scope(&company_id, Some(&branch_id))
        && RecordId::new(&branch_id).is_ok()
        && RecordId::new(&warehouse_id).is_ok()
        && text_ok(&name, 200)
        && matches!(mode.as_str(), "retail" | "restaurant")
        && amount_ok(version)
        && version >= 1
        && text_ok(&warehouse_name, 200))
}

async fn selected_sale(
    connection: &mut PgConnection,
    actor: &PosReadActor,
    sale_id: &str,
) -> Result<Option<PosSaleRow>, PgTransactionError<BusinessError>> {
    let rows = sqlx::query(
        "SELECT id,company_id,branch_id,register_id,shift_id,number,business_date,state,\
         currency,party_id,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,\
         created_at,version \
         FROM pos_sales \
         WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3) LIMIT 2",
    )
    .bind(sale_id)
    .bind(actor.company_id().as_str())
    .bind(actor.branch_id().map(|value| value.as_str()))
    .fetch_all(&mut *connection)
    .await?;
    if rows.len() > 1 {
        return Err(owner_down().into());
    }
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    let sale = PosSaleRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        register_id: row.try_get("register_id")?,
        shift_id: row.try_get("shift_id")?,
        number: row.try_get("number")?,
        business_date: row.try_get("business_date")?,
        state: row.try_get("state")?,
        currency: row.try_get("currency")?,
        party_id: row.try_get("party_id")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        discount_minor: row.try_get("discount_minor")?,
        total_minor: row.try_get("total_minor")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
        version: row.try_get("version")?,
    };
    if sale.id != sale_id {
        return Ok(None);
    }
    let register = register_ok(connection, actor, &sale).await?;
    Ok(header_valid(&sale, actor, register).then_some(sale))
}

fn selected_matches(fetch: &SaleFetch, sale: &PosSaleRow) -> bool {
    fetch
        .states
        .as_ref()
        .is_none_or(|states| states.contains(&sale.state))
        && fetch
            .numbers
            .as_ref()
            .is_none_or(|numbers| numbers.contains(&sale.number))
        && fetch.parties.as_ref().is_none_or(|parties| {
            sale.party_id
                .as_ref()
                .is_some_and(|party| parties.contains(party))
        })
}

pub struct PgPosSaleRead {
    pool: DatabasePool,
}

impl PgPosSaleRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PosSaleRead for PgPosSaleRead {
    fn sales<'a>(
        &'a self,
        actor: &'a PosReadActor,
        entitlements: &'a PosWorkspaceEntitlements,
        fetch: &'a SaleFetch,
        now: TimestampMillis,
    ) -> Fut<'a, Vec<PosSaleRow>> {
        let pool = self.pool.clone();
        let actor = actor.clone();
        let entitlements = entitlements.clone();
        let fetch = fetch.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let actor = actor.clone();
                        let entitlements = entitlements.clone();
                        let fetch = fetch.clone();
                        Box::pin(async move {
                            if let Some(sale_id) = &fetch.selected {
                                entitlements
                                    .require_capability(Some(PosWorkspaceTab::Sale))?;
                                let sale =
                                    selected_sale(&mut *connection, &actor, sale_id).await?;
                                return Ok(sale
                                    .into_iter()
                                    .filter(|sale| {
                                        fetch.offset == 0 && selected_matches(&fetch, sale)
                                    })
                                    .collect());
                            }
                            let mut repository = PgPosWorkspaceRead::new(&mut *connection);
                            let mut collector = Collector::new(&fetch);
                            let mut cursor: Option<String> = None;
                            loop {
                                let query = PosWorkspaceQuery {
                                    tab: Some(PosWorkspaceTab::History),
                                    sale_id: None,
                                    shift_id: None,
                                    search: fetch.search.clone(),
                                    limit: MAX_SALES,
                                    cursor: cursor.clone(),
                                    finance_mode: false,
                                };
                                let workspace = pos_workspace(
                                    &actor,
                                    &query,
                                    &entitlements,
                                    &mut repository,
                                    now,
                                )
                                .await?;
                                let next_cursor = match &workspace.sales_page {
                                    Some(page) if page.has_more => match &page.next_cursor {
                                        Some(cursor) => Some(cursor.clone()),
                                        None => return Err(owner_down().into()),
                                    },
                                    _ => None,
                                };
                                if collector.push(&actor, &workspace.sales)? {
                                    break;
                                }
                                let Some(next_cursor) = next_cursor else {
                                    break;
                                };
                                if cursor.as_deref() == Some(next_cursor.as_str()) {
                                    return Err(owner_down().into());
                                }
                                cursor = Some(next_cursor);
                            }
                            Ok(collector.rows)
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

pub struct PosOwnerQuery {
    read: Arc<dyn PosSaleRead>,
    authority: Arc<dyn PosActorPort>,
}

const FIELDS: [&str; 17] = [
    "id",
    "company_id",
    "branch_id",
    "register_id",
    "shift_id",
    "number",
    "business_date",
    "state",
    "currency",
    "party_id",
    "subtotal_minor",
    "tax_minor",
    "discount_minor",
    "total_minor",
    "created_by",
    "created_at",
    "version",
];

const SALE_STATES: [&str; 6] = [
    "open",
    "held",
    "payment_pending",
    "completed",
    "cancelled",
    "merged",
];

struct Plan {
    search: String,
    numbers: Option<BTreeSet<String>>,
    states: Option<BTreeSet<String>>,
    ids: Option<BTreeSet<String>>,
    parties: Option<BTreeSet<String>>,
    selected: Option<String>,
}

fn filter_values(filter: &Filter) -> Result<BTreeSet<String>, BusinessError> {
    if filter.values.is_empty() || filter.values.len() > MAX_IN {
        return Err(invalid());
    }
    let mut values = BTreeSet::new();
    for value in &filter.values {
        let Val::Text(text) = value else {
            return Err(invalid());
        };
        if text.is_empty()
            || text.chars().count() > SEARCH_MAX_CHARS
            || text.chars().any(char::is_control)
        {
            return Err(invalid());
        }
        values.insert(text.clone());
    }
    match filter.op {
        Op::Eq if values.len() == 1 => Ok(values),
        Op::In => Ok(values),
        _ => Err(invalid()),
    }
}

fn plan(admitted: &Admitted) -> Result<Plan, BusinessError> {
    if admitted.target != PosOwnerQuery::target()
        || admitted.record_version < 1
        || admitted.identity_version < 0
        || admitted.prepared_at <= 0
        || admitted.limit == 0
        || admitted.limit > MAX_LIMIT
        || admitted.offset > MAX_OFFSET
        || !valid_id(&admitted.user_id)
        || !valid_id(&admitted.holding_id)
        || !valid_id(&admitted.company_id)
        || !valid_id(&admitted.session_id)
        || admitted
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
        || admitted.roles.len() > MAX_ROLES
        || admitted.roles.iter().any(|role| !valid_id(role))
    {
        return Err(invalid());
    }
    super::assignment::validate_assignment(admitted)?;
    if admitted.assignment_scope == WorkScopeKind::Holding
        && (admitted.branch_id.is_some() || admitted.department_id.is_some())
    {
        return Err(record_denied());
    }
    if admitted.agg.is_some() {
        return Err(agg_denied());
    }
    if admitted.department_id.is_some() {
        return Err(record_denied());
    }
    if !admitted.sorts.is_empty() {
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
    let mut numbers: Option<BTreeSet<String>> = None;
    let mut states: Option<BTreeSet<String>> = None;
    let mut ids: Option<BTreeSet<String>> = None;
    let mut parties: Option<BTreeSet<String>> = None;
    let mut selected: Option<String> = None;
    let mut search = String::new();
    for filter in &admitted.filters {
        let values = filter_values(filter)?;
        match filter.field.as_str() {
            "number" if numbers.is_none() => {
                if filter.op == Op::Eq {
                    search = values.iter().next().cloned().unwrap_or_default();
                }
                numbers = Some(values);
            }
            "state" if states.is_none() => {
                if !values.iter().all(|value| SALE_STATES.contains(&value.as_str())) {
                    return Err(invalid());
                }
                states = Some(values);
            }
            "id" if ids.is_none() => {
                if !values.iter().all(|value| valid_id(value)) {
                    return Err(invalid());
                }
                if filter.op == Op::Eq {
                    selected = values.iter().next().cloned();
                }
                ids = Some(values);
            }
            "party_id" if parties.is_none() => {
                if !values.iter().all(|value| valid_id(value)) {
                    return Err(invalid());
                }
                parties = Some(values);
            }
            _ => return Err(invalid()),
        }
    }
    Ok(Plan {
        search,
        numbers,
        states,
        ids,
        parties,
        selected,
    })
}

fn verify_selected(sale: &PosSaleRow, selected: Option<&str>) -> Result<(), BusinessError> {
    if selected.is_some_and(|id| sale.id != id) {
        return Err(owner_down());
    }
    if sale
        .party_id
        .as_deref()
        .is_some_and(|party| RecordId::new(party).is_err())
    {
        return Err(owner_down());
    }
    let exact = sale.subtotal_minor.checked_add(sale.tax_minor);
    if sale.subtotal_minor < 0
        || sale.tax_minor < 0
        || sale.discount_minor < 0
        || sale.total_minor < 0
        || exact != Some(sale.total_minor)
        || sale.version < 1
        || sale.created_at < 0
    {
        return Err(owner_down());
    }
    Ok(())
}

fn sale_val(sale: &PosSaleRow, field: &str) -> Result<Val, BusinessError> {
    Ok(match field {
        "id" => Val::Text(sale.id.clone()),
        "company_id" => Val::Text(sale.company_id.clone()),
        "branch_id" => Val::Text(sale.branch_id.clone()),
        "register_id" => Val::Text(sale.register_id.clone()),
        "shift_id" => Val::Text(sale.shift_id.clone()),
        "number" => Val::Text(sale.number.clone()),
        "business_date" => Val::Text(sale.business_date.clone()),
        "state" => Val::Text(sale.state.clone()),
        "currency" => Val::Text(sale.currency.clone()),
        "party_id" => sale
            .party_id
            .clone()
            .map_or(Val::Null, Val::Text),
        "subtotal_minor" => Val::Int(sale.subtotal_minor),
        "tax_minor" => Val::Int(sale.tax_minor),
        "discount_minor" => Val::Int(sale.discount_minor),
        "total_minor" => Val::Int(sale.total_minor),
        "created_by" => Val::Text(sale.created_by.clone()),
        "created_at" => Val::Int(sale.created_at),
        "version" => Val::Int(sale.version),
        _ => return Err(field_denied()),
    })
}

impl PosOwnerQuery {
    pub fn new(read: Arc<dyn PosSaleRead>, authority: Arc<dyn PosActorPort>) -> Self {
        Self { read, authority }
    }

    pub fn for_pool(pool: DatabasePool, authority: Arc<dyn PosActorPort>) -> Self {
        Self::new(Arc::new(PgPosSaleRead::new(pool)), authority)
    }

    pub fn target_owner(
        read: Arc<dyn PosSaleRead>,
        authority: Arc<dyn PosActorPort>,
    ) -> (Target, Arc<dyn OwnerQuery>) {
        let owner: Arc<dyn OwnerQuery> = Arc::new(Self::new(read, authority));
        (Self::target(), owner)
    }

    pub fn registration(
        pool: DatabasePool,
        authority: Arc<dyn PosActorPort>,
    ) -> Result<(Target, Arc<dyn OwnerQuery>), BusinessError> {
        let target = Self::target();
        if !target.valid() {
            return Err(invalid());
        }
        Ok(Self::target_owner(Arc::new(PgPosSaleRead::new(pool)), authority))
    }

    pub fn target() -> Target {
        Target {
            app: "pos".to_owned(),
            module: "pos".to_owned(),
            record_type: "sale".to_owned(),
        }
    }
}

impl OwnerQuery for PosOwnerQuery {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
        Box::pin(async move {
            let plan = plan(admitted)?;
            let authority = self.authority.authority(admitted).await?;
            let actor = &authority.actor;
            if actor.user_id != admitted.user_id
                || actor.company_id.as_str() != admitted.company_id
                || actor.branch_id.as_ref().map(|branch| branch.as_str())
                    != admitted.branch_id.as_deref()
                || actor.department_id.as_ref().map(|dept| dept.as_str())
                    != admitted.department_id.as_deref()
            {
                return Err(record_denied());
            }
            let now = TimestampMillis::new(admitted.prepared_at);
            actor.require_read(now)?;
            let fetch = SaleFetch {
                search: plan.search.clone(),
                selected: plan.selected.clone(),
                states: plan.states.clone(),
                numbers: plan.numbers.clone(),
                ids: plan.ids.clone(),
                parties: plan.parties.clone(),
                offset: admitted.offset as usize,
                limit: admitted.limit as usize,
            };
            let sales = self
                .read
                .sales(actor, &authority.entitlements, &fetch, now)
                .await?;
            let mut rows = Vec::new();
            for sale in &sales {
                if !actor.in_scope(&sale.company_id, Some(&sale.branch_id)) {
                    return Err(record_denied());
                }
                verify_selected(sale, plan.selected.as_deref())?;
                let mut row = BTreeMap::new();
                for field in &admitted.fields {
                    let value = sale_val(sale, &field.field)?;
                    if !field.masked && !value.valid() {
                        return Err(owner_down());
                    }
                    row.insert(field.field.clone(), value);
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
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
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

    fn actor() -> PosReadActor {
        PosReadActor {
            user_id: "u1".to_owned(),
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: Some(RecordId::new("b1").unwrap()),
            department_id: None,
            permissions: vec!["pos.read".to_owned()],
            modules: vec!["pos".to_owned()],
            expires_at: 200,
        }
    }

    fn sale(id: &str, company: &str, branch: &str, number: &str, state: &str) -> PosSaleRow {
        PosSaleRow {
            id: id.to_owned(),
            company_id: company.to_owned(),
            branch_id: branch.to_owned(),
            register_id: "r1".to_owned(),
            shift_id: "sh1".to_owned(),
            number: number.to_owned(),
            business_date: "2026-12-21".to_owned(),
            state: state.to_owned(),
            currency: "USD".to_owned(),
            party_id: None,
            subtotal_minor: 1000,
            tax_minor: 70,
            discount_minor: 0,
            total_minor: 1070,
            created_by: "u1".to_owned(),
            created_at: 50,
            version: 2,
        }
    }

    fn admitted(fields: Vec<(&str, bool)>) -> Admitted {
        Admitted {
            target: PosOwnerQuery::target(),
            user_id: "u1".to_owned(),
            holding_id: "h1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            org_wide: false,
            record_version: 1,
            session_id: "s1".to_owned(),
            roles: vec!["cashier".to_owned()],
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
        sales: Vec<PosSaleRow>,
        calls: Arc<AtomicUsize>,
        seen: Arc<Mutex<(String, usize, bool, Option<String>)>>,
    }

    impl PosSaleRead for FakeRead {
        fn sales<'a>(
            &'a self,
            actor: &'a PosReadActor,
            _entitlements: &'a PosWorkspaceEntitlements,
            fetch: &'a SaleFetch,
            _now: TimestampMillis,
        ) -> Fut<'a, Vec<PosSaleRow>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            *self.seen.lock().unwrap() = (
                fetch.search.clone(),
                if fetch.selected.is_some() { 1 } else { MAX_SALES },
                true,
                fetch.selected.clone(),
            );
            let sales = self.sales.clone();
            let actor = actor.clone();
            let fetch = fetch.clone();
            Box::pin(async move {
                let mut collector = Collector::new(&fetch);
                collector.push(&actor, &sales)?;
                Ok(collector.rows)
            })
        }
    }

    struct FakePort {
        authority: PosAuthority,
        calls: Arc<AtomicUsize>,
    }

    impl PosActorPort for FakePort {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let authority = self.authority.clone();
            Box::pin(async move { Ok(authority) })
        }
    }

    fn make_owner(
        sales: Vec<PosSaleRow>,
        actor: PosReadActor,
    ) -> (
        PosOwnerQuery,
        Arc<AtomicUsize>,
        Arc<AtomicUsize>,
        Arc<Mutex<(String, usize, bool, Option<String>)>>,
    ) {
        let calls = Arc::new(AtomicUsize::new(0));
        let port_calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new((String::new(), 0, false, None)));
        (
            PosOwnerQuery::new(
                Arc::new(FakeRead {
                    sales,
                    calls: calls.clone(),
                    seen: seen.clone(),
                }),
                Arc::new(FakePort {
                    authority: PosAuthority {
                        actor,
                        entitlements: PosWorkspaceEntitlements::default(),
                    },
                    calls: port_calls.clone(),
                }),
            ),
            calls,
            port_calls,
            seen,
        )
    }

    fn code(error: BusinessError) -> &'static str {
        error.code
    }

    fn rows(reply: OwnerReply) -> Vec<BTreeMap<String, Val>> {
        match reply {
            OwnerReply::Rows(rows) => rows,
            OwnerReply::Cells(_) => panic!("rows expected"),
        }
    }

    #[test]
    fn projects_fields_and_filters_state_exactly() {
        let (owner, calls, _, seen) = make_owner(
            vec![
                sale("s1", "c1", "b1", "POS-1", "completed"),
                sale("s2", "c1", "b1", "POS-2", "open"),
            ],
            actor(),
        );
        let mut admitted = admitted(vec![
            ("id", false),
            ("number", false),
            ("state", false),
            ("total_minor", false),
            ("version", true),
            ("party_id", false),
        ]);
        admitted.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("completed".to_owned())],
        }];
        let rows = rows(block_on(owner.query(&admitted)).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            (String::new(), MAX_SALES, true, None)
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
        assert_eq!(rows[0]["number"], Val::Text("POS-1".to_owned()));
        assert_eq!(rows[0]["state"], Val::Text("completed".to_owned()));
        assert_eq!(rows[0]["total_minor"], Val::Int(1070));
        assert_eq!(rows[0]["version"], Val::Int(2));
        assert_eq!(rows[0]["party_id"], Val::Null);
    }

    #[test]
    fn number_eq_uses_owner_search_and_exact_post_filter() {
        let (owner, _, _, seen) = make_owner(
            vec![
                sale("s1", "c1", "b1", "POS-1", "open"),
                sale("s2", "c1", "b1", "POS-10", "open"),
            ],
            actor(),
        );
        let mut admitted = admitted(vec![("number", false)]);
        admitted.filters = vec![Filter {
            field: "number".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("POS-1".to_owned())],
        }];
        let rows = rows(block_on(owner.query(&admitted)).unwrap());
        assert_eq!(seen.lock().unwrap().0, "POS-1");
        assert_eq!(seen.lock().unwrap().1, MAX_SALES);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["number"], Val::Text("POS-1".to_owned()));
    }

    #[test]
    fn wrong_company_and_branch_actor_fail_before_reader() {
        let mut wrong_company = actor();
        wrong_company.company_id = CompanyId::new("c2").unwrap();
        let (owner, calls, _, _) = make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], wrong_company);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut wrong_branch = actor();
        wrong_branch.branch_id = Some(RecordId::new("b2").unwrap());
        let (owner, calls, _, _) = make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], wrong_branch);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_assignment_or_scope_fails_before_reader() {
        let (owner, calls, port_calls, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], actor());
        let mut blank = admitted(vec![("id", false)]);
        blank.assignment_id = String::new();
        assert_eq!(
            code(block_on(owner.query(&blank)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = admitted(vec![("id", false)]);
        stale.assignment_version = -1;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut wrong_node = admitted(vec![("id", false)]);
        wrong_node.assignment_scope_node_id = Some("b2".to_owned());
        assert_eq!(
            code(block_on(owner.query(&wrong_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding = admitted(vec![("id", false)]);
        holding.assignment_scope = WorkScopeKind::Holding;
        assert_eq!(
            code(block_on(owner.query(&holding)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut department = admitted(vec![("id", false)]);
        department.assignment_scope = WorkScopeKind::Department;
        assert_eq!(
            code(block_on(owner.query(&department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut holding_node = admitted(vec![("id", false)]);
        holding_node.org_wide = true;
        holding_node.branch_id = None;
        holding_node.assignment_scope = WorkScopeKind::Holding;
        holding_node.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&holding_node)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(port_calls.load(Ordering::SeqCst), 0);
        let mut wide = admitted(vec![("id", false)]);
        wide.org_wide = true;
        wide.branch_id = None;
        wide.assignment_scope = WorkScopeKind::Holding;
        wide.assignment_scope_node_id = None;
        let (wide_owner, wide_calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], actor());
        assert_eq!(
            code(block_on(wide_owner.query(&wide)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(wide_calls.load(Ordering::SeqCst), 0);
        let mut holding_none_actor = actor();
        holding_none_actor.branch_id = None;
        let (holding_owner, holding_calls, holding_port_calls, _) = make_owner(
            vec![sale("s1", "c1", "b1", "POS-1", "open")],
            holding_none_actor,
        );
        let mut holding_node_none_actor = admitted(vec![("id", false)]);
        holding_node_none_actor.org_wide = true;
        holding_node_none_actor.branch_id = None;
        holding_node_none_actor.assignment_scope = WorkScopeKind::Holding;
        holding_node_none_actor.assignment_scope_node_id = Some("b1".to_owned());
        assert_eq!(
            code(block_on(holding_owner.query(&holding_node_none_actor)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(holding_calls.load(Ordering::SeqCst), 0);
        assert_eq!(holding_port_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_permission_and_expired_actor_fail_before_reader() {
        let mut limited = actor();
        limited.permissions.clear();
        let (owner, calls, _, _) = make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], limited);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "PERMISSION_REQUIRED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut expired_actor = actor();
        expired_actor.expires_at = 100;
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], expired_actor);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORK_CONTEXT_CHANGED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn foreign_company_row_fails_closed() {
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c2", "b1", "POS-1", "open")], actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn foreign_branch_row_fails_closed() {
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b2", "POS-1", "open")], actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unsupported_field_filter_sort_offset_agg_and_scope_fail_closed() {
        let (owner, calls, port_calls, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("secret", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "total_minor".to_owned(),
            op: Op::Eq,
            values: vec![Val::Int(1070)],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_state = admitted(vec![("id", false)]);
        bad_state.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("bogus".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&bad_state)).unwrap_err()),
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
        offset.offset = MAX_OFFSET + 1;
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
        let mut department = admitted(vec![("id", false)]);
        department.department_id = Some("d1".to_owned());
        assert_eq!(
            code(block_on(owner.query(&department)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut stale = admitted(vec![("id", false)]);
        stale.record_version = 0;
        assert_eq!(
            code(block_on(owner.query(&stale)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut wrong_target = admitted(vec![("id", false)]);
        wrong_target.target.record_type = "other".to_owned();
        assert_eq!(
            code(block_on(owner.query(&wrong_target)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(port_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn holding_scope_actor_without_branch_matches_holding_admitted() {
        let mut holding_actor = actor();
        holding_actor.branch_id = None;
        let (owner, calls, _, _) = make_owner(
            vec![sale("s1", "c1", "b1", "POS-1", "open")],
            holding_actor,
        );
        let mut holding = admitted(vec![("id", false)]);
        holding.org_wide = true;
        holding.branch_id = None;
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.assignment_scope_node_id = None;
        let rows = rows(block_on(owner.query(&holding)).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
    }

    #[test]
    fn wrong_user_actor_fails_before_reader() {
        let mut wrong_user = actor();
        wrong_user.user_id = "u2".to_owned();
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], wrong_user);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn deny_authority_fails_closed_via_target_factory() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (target, owner) = PosOwnerQuery::target_owner(
            Arc::new(FakeRead {
                sales: vec![sale("s1", "c1", "b1", "POS-1", "open")],
                calls: calls.clone(),
                seen: Arc::new(Mutex::new((String::new(), 0, false, None))),
            }),
            Arc::new(DenyPosActorPort),
        );
        assert_eq!(target, PosOwnerQuery::target());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn missing_module_and_department_drift_fail_before_reader() {
        let mut no_module = actor();
        no_module.modules = vec!["sales".to_owned()];
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], no_module);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "POS_MODULE_FORBIDDEN"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut dept_actor = actor();
        dept_actor.department_id = Some(RecordId::new("d1").unwrap());
        let (owner, calls, _, _) =
            make_owner(vec![sale("s1", "c1", "b1", "POS-1", "open")], dept_actor);
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn holding_actor_reads_other_branch_and_in_filters_post_filter_exactly() {
        let mut holding_actor = actor();
        holding_actor.branch_id = None;
        let (owner, calls, _, _) = make_owner(
            vec![
                sale("s1", "c1", "b2", "POS-1", "open"),
                sale("s2", "c1", "b2", "POS-2", "completed"),
                sale("s3", "c1", "b1", "POS-10", "open"),
            ],
            holding_actor,
        );
        let mut holding = admitted(vec![
            ("id", false),
            ("branch_id", false),
            ("number", false),
            ("state", false),
        ]);
        holding.org_wide = true;
        holding.branch_id = None;
        holding.assignment_scope = WorkScopeKind::Holding;
        holding.assignment_scope_node_id = None;
        holding.filters = vec![
            Filter {
                field: "number".to_owned(),
                op: Op::In,
                values: vec![
                    Val::Text("POS-1".to_owned()),
                    Val::Text("POS-2".to_owned()),
                ],
            },
            Filter {
                field: "state".to_owned(),
                op: Op::In,
                values: vec![Val::Text("open".to_owned())],
            },
        ];
        let rows = rows(block_on(owner.query(&holding)).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
        assert_eq!(rows[0]["branch_id"], Val::Text("b2".to_owned()));
    }

    fn vip_sale() -> PosSaleRow {
        let mut row = sale("s1", "c1", "b1", "POS-1", "completed");
        row.party_id = Some("party-1".to_owned());
        row
    }

    fn selected_admitted() -> Admitted {
        let mut admitted = admitted(vec![
            ("id", false),
            ("company_id", false),
            ("branch_id", false),
            ("party_id", false),
            ("state", false),
            ("subtotal_minor", false),
            ("tax_minor", false),
            ("discount_minor", false),
            ("total_minor", false),
            ("version", false),
        ]);
        admitted.filters = vec![
            Filter {
                field: "id".to_owned(),
                op: Op::Eq,
                values: vec![Val::Text("s1".to_owned())],
            },
            Filter {
                field: "party_id".to_owned(),
                op: Op::Eq,
                values: vec![Val::Text("party-1".to_owned())],
            },
        ];
        admitted
    }

    #[test]
    fn id_eq_selects_completed_sale_and_verifies_identity_and_amounts() {
        let (owner, calls, _, seen) = make_owner(vec![vip_sale()], actor());
        let rows = rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            (String::new(), 1, true, Some("s1".to_owned()))
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
        assert_eq!(rows[0]["company_id"], Val::Text("c1".to_owned()));
        assert_eq!(rows[0]["branch_id"], Val::Text("b1".to_owned()));
        assert_eq!(rows[0]["party_id"], Val::Text("party-1".to_owned()));
        assert_eq!(rows[0]["state"], Val::Text("completed".to_owned()));
        assert_eq!(rows[0]["subtotal_minor"], Val::Int(1000));
        assert_eq!(rows[0]["tax_minor"], Val::Int(70));
        assert_eq!(rows[0]["discount_minor"], Val::Int(0));
        assert_eq!(rows[0]["total_minor"], Val::Int(1070));
        assert_eq!(rows[0]["version"], Val::Int(2));
    }

    #[test]
    fn id_selects_any_state_and_party_filter_post_filters() {
        let mut open = vip_sale();
        open.state = "open".to_owned();
        let (owner, calls, _, _) = make_owner(vec![open], actor());
        let rows = rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["state"], Val::Text("open".to_owned()));
        let mut partyless = vip_sale();
        partyless.party_id = None;
        let (owner, calls, _, _) = make_owner(vec![partyless], actor());
        let rows = self::rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(rows.is_empty());
        let mut foreign_party = vip_sale();
        foreign_party.party_id = Some("party-2".to_owned());
        let (owner, calls, _, _) = make_owner(vec![foreign_party], actor());
        let rows = self::rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(rows.is_empty());
    }

    #[test]
    fn selected_sale_with_inexact_amounts_or_wrong_id_fails_closed() {
        let mut inexact = vip_sale();
        inexact.total_minor = 1071;
        let (owner, calls, _, _) = make_owner(vec![inexact], actor());
        assert_eq!(
            code(block_on(owner.query(&selected_admitted())).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut wrong_id = vip_sale();
        wrong_id.id = "s2".to_owned();
        let (owner, calls, _, _) = make_owner(vec![wrong_id], actor());
        assert_eq!(
            code(block_on(owner.query(&selected_admitted())).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn id_eq_selects_discounted_and_zero_total_sales() {
        let mut discounted = vip_sale();
        discounted.subtotal_minor = 900;
        discounted.tax_minor = 63;
        discounted.discount_minor = 100;
        discounted.total_minor = 963;
        let (owner, calls, _, _) = make_owner(vec![discounted], actor());
        let rows = rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["subtotal_minor"], Val::Int(900));
        assert_eq!(rows[0]["discount_minor"], Val::Int(100));
        assert_eq!(rows[0]["tax_minor"], Val::Int(63));
        assert_eq!(rows[0]["total_minor"], Val::Int(963));
        let mut zero = vip_sale();
        zero.subtotal_minor = 0;
        zero.tax_minor = 0;
        zero.discount_minor = 0;
        zero.total_minor = 0;
        let (owner, calls, _, _) = make_owner(vec![zero], actor());
        let rows = self::rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["total_minor"], Val::Int(0));
    }

    #[test]
    fn invalid_selected_id_or_party_fails_before_reader() {
        let (owner, calls, port_calls, _) = make_owner(vec![vip_sale()], actor());
        let mut bad_id = selected_admitted();
        bad_id.filters[0].values = vec![Val::Text("bad id".to_owned())];
        assert_eq!(
            code(block_on(owner.query(&bad_id)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        let mut bad_party = selected_admitted();
        bad_party.filters[1].values = vec![Val::Text(String::new())];
        assert_eq!(
            code(block_on(owner.query(&bad_party)).unwrap_err()),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(port_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn id_in_post_filters_without_aborting_on_unsettled_rows() {
        let mut other_party = vip_sale();
        other_party.id = "s2".to_owned();
        other_party.party_id = Some("party-2".to_owned());
        let mut open = vip_sale();
        open.id = "s3".to_owned();
        open.state = "open".to_owned();
        let (owner, calls, _, seen) =
            make_owner(vec![vip_sale(), other_party, open], actor());
        let mut admitted = admitted(vec![("id", false), ("party_id", false)]);
        admitted.filters = vec![
            Filter {
                field: "id".to_owned(),
                op: Op::In,
                values: vec![
                    Val::Text("s1".to_owned()),
                    Val::Text("s2".to_owned()),
                    Val::Text("s3".to_owned()),
                ],
            },
            Filter {
                field: "party_id".to_owned(),
                op: Op::In,
                values: vec![Val::Text("party-1".to_owned())],
            },
        ];
        let rows = rows(block_on(owner.query(&admitted)).unwrap());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(seen.lock().unwrap().3, None);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
        assert_eq!(rows[0]["party_id"], Val::Text("party-1".to_owned()));
        assert_eq!(rows[1]["id"], Val::Text("s3".to_owned()));
        assert_eq!(rows[1]["party_id"], Val::Text("party-1".to_owned()));
    }

    struct SwitchPort {
        authority: Mutex<PosAuthority>,
    }

    impl PosActorPort for SwitchPort {
        fn authority<'a>(&'a self, _admitted: &'a Admitted) -> Fut<'a, PosAuthority> {
            let authority = self.authority.lock().unwrap().clone();
            Box::pin(async move { Ok(authority) })
        }
    }

    #[test]
    fn offset_page_skips_rows_and_reauthorizes_after_scope_change() {
        let calls = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new((String::new(), 0, false, None)));
        let port = Arc::new(SwitchPort {
            authority: Mutex::new(PosAuthority {
                actor: actor(),
                entitlements: PosWorkspaceEntitlements::default(),
            }),
        });
        let owner = PosOwnerQuery::new(
            Arc::new(FakeRead {
                sales: vec![
                    sale("s1", "c1", "b1", "POS-1", "open"),
                    sale("s2", "c1", "b1", "POS-2", "open"),
                    sale("s3", "c1", "b1", "POS-3", "open"),
                ],
                calls: calls.clone(),
                seen: seen.clone(),
            }),
            port.clone(),
        );
        let mut page = admitted(vec![("id", false)]);
        page.limit = 1;
        page.offset = 1;
        let rows = rows(block_on(owner.query(&page)).unwrap());
        assert_eq!(seen.lock().unwrap().1, MAX_SALES);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s2".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        port.authority.lock().unwrap().actor.branch_id = Some(RecordId::new("b2").unwrap());
        assert_eq!(
            code(block_on(owner.query(&page)).unwrap_err()),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    struct PagedRead {
        sales: Vec<PosSaleRow>,
        page_size: usize,
        calls: Arc<AtomicUsize>,
    }

    impl PosSaleRead for PagedRead {
        fn sales<'a>(
            &'a self,
            actor: &'a PosReadActor,
            _entitlements: &'a PosWorkspaceEntitlements,
            fetch: &'a SaleFetch,
            _now: TimestampMillis,
        ) -> Fut<'a, Vec<PosSaleRow>> {
            let sales = self.sales.clone();
            let page_size = self.page_size;
            let calls = self.calls.clone();
            let actor = actor.clone();
            let fetch = fetch.clone();
            Box::pin(async move {
                let mut collector = Collector::new(&fetch);
                let mut start = 0usize;
                loop {
                    calls.fetch_add(1, Ordering::SeqCst);
                    let end = (start + page_size).min(sales.len());
                    if collector.push(&actor, &sales[start..end])? {
                        break;
                    }
                    if end >= sales.len() {
                        break;
                    }
                    start = end;
                }
                Ok(collector.rows)
            })
        }
    }

    struct CycleRead {
        sale: PosSaleRow,
        calls: Arc<AtomicUsize>,
    }

    impl PosSaleRead for CycleRead {
        fn sales<'a>(
            &'a self,
            actor: &'a PosReadActor,
            _entitlements: &'a PosWorkspaceEntitlements,
            fetch: &'a SaleFetch,
            _now: TimestampMillis,
        ) -> Fut<'a, Vec<PosSaleRow>> {
            let sale = self.sale.clone();
            let calls = self.calls.clone();
            let actor = actor.clone();
            let fetch = fetch.clone();
            Box::pin(async move {
                let mut collector = Collector::new(&fetch);
                loop {
                    calls.fetch_add(1, Ordering::SeqCst);
                    collector.push(&actor, std::slice::from_ref(&sale))?;
                }
            })
        }
    }

    fn paged_owner(
        sales: Vec<PosSaleRow>,
    ) -> (PosOwnerQuery, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (
            PosOwnerQuery::new(
                Arc::new(PagedRead {
                    sales,
                    page_size: 30,
                    calls: calls.clone(),
                }),
                Arc::new(FakePort {
                    authority: PosAuthority {
                        actor: actor(),
                        entitlements: PosWorkspaceEntitlements::default(),
                    },
                    calls: Arc::new(AtomicUsize::new(0)),
                }),
            ),
            calls,
        )
    }

    fn many_sales(count: usize) -> Vec<PosSaleRow> {
        (0..count)
            .map(|index| {
                sale(
                    &format!("s{index}"),
                    "c1",
                    "b1",
                    &format!("POS-{index}"),
                    "open",
                )
            })
            .collect()
    }

    #[test]
    fn pages_beyond_owner_window_for_offset_and_filters() {
        let (owner, calls) = paged_owner(many_sales(200));
        let mut page = admitted(vec![("id", false)]);
        page.offset = 141;
        page.limit = 10;
        let rows = rows(block_on(owner.query(&page)).unwrap());
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0]["id"], Val::Text("s141".to_owned()));
        assert_eq!(rows[9]["id"], Val::Text("s150".to_owned()));
        assert!(calls.load(Ordering::SeqCst) > 1);
        let (owner, calls) = paged_owner(many_sales(200));
        let mut page = admitted(vec![("id", false)]);
        page.offset = 150;
        page.limit = 10;
        let rows = self::rows(block_on(owner.query(&page)).unwrap());
        assert_eq!(rows.len(), 10);
        assert_eq!(rows[0]["id"], Val::Text("s150".to_owned()));
        assert_eq!(rows[9]["id"], Val::Text("s159".to_owned()));
        assert!(calls.load(Ordering::SeqCst) > 1);
        let mut sales = many_sales(200);
        sales[199].state = "completed".to_owned();
        let (owner, calls) = paged_owner(sales);
        let mut filtered = admitted(vec![("id", false), ("state", false)]);
        filtered.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("completed".to_owned())],
        }];
        let rows = self::rows(block_on(owner.query(&filtered)).unwrap());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s199".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 7);
    }

    #[test]
    fn sentinel_beyond_page_is_not_verified() {
        let mut bad = sale("s2", "c1", "b1", "POS-2", "open");
        bad.total_minor = 1071;
        let (owner, calls, _, _) = make_owner(
            vec![sale("s1", "c1", "b1", "POS-1", "open"), bad],
            actor(),
        );
        let mut page = admitted(vec![("id", false)]);
        page.limit = 1;
        let rows = rows(block_on(owner.query(&page)).unwrap());
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["id"], Val::Text("s1".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn selected_matches_applies_state_number_and_party_filters() {
        let fetch = |states: Option<&str>, numbers: Option<&str>, parties: Option<&str>| SaleFetch {
            search: String::new(),
            selected: Some("s1".to_owned()),
            states: states.map(|value| BTreeSet::from([value.to_owned()])),
            numbers: numbers.map(|value| BTreeSet::from([value.to_owned()])),
            ids: None,
            parties: parties.map(|value| BTreeSet::from([value.to_owned()])),
            offset: 0,
            limit: 10,
        };
        let sale = vip_sale();
        assert!(selected_matches(&fetch(None, None, None), &sale));
        assert!(selected_matches(
            &fetch(Some("completed"), Some("POS-1"), Some("party-1")),
            &sale
        ));
        assert!(!selected_matches(&fetch(Some("open"), None, None), &sale));
        assert!(!selected_matches(&fetch(None, Some("POS-2"), None), &sale));
        assert!(!selected_matches(&fetch(None, None, Some("party-2")), &sale));
        let mut partyless = vip_sale();
        partyless.party_id = None;
        assert!(!selected_matches(&fetch(None, None, Some("party-1")), &partyless));
        assert!(selected_matches(&fetch(None, None, None), &partyless));
    }

    #[test]
    fn missing_selected_sale_returns_empty_rows() {
        let (owner, calls, _, _) = make_owner(vec![], actor());
        let rows = rows(block_on(owner.query(&selected_admitted())).unwrap());
        assert!(rows.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn owner_valid_party_id_with_colon_passes_verification() {
        let mut row = sale("s1", "c1", "b1", "POS-1", "open");
        row.party_id = Some("party:1".to_owned());
        let (owner, calls, _, _) = make_owner(vec![row], actor());
        let rows = rows(
            block_on(
                owner.query(&admitted(vec![("id", false), ("party_id", false)])),
            )
            .unwrap(),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["party_id"], Val::Text("party:1".to_owned()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn inexact_amount_without_id_filter_fails_closed() {
        let mut bad = sale("s1", "c1", "b1", "POS-1", "open");
        bad.total_minor = 1071;
        let (owner, calls, _, _) = make_owner(vec![bad], actor());
        assert_eq!(
            code(block_on(owner.query(&admitted(vec![("id", false), ("total_minor", false)]))).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn scan_cap_fails_closed_without_partial_rows() {
        let (owner, calls) = paged_owner(many_sales((MAX_SCAN_PAGES + 1) * SALES_PAGE_SIZE));
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("completed".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), MAX_SCAN_PAGES + 1);
    }

    #[test]
    fn repeated_pages_fail_closed_at_scan_cap() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = PosOwnerQuery::new(
            Arc::new(CycleRead {
                sale: sale("s1", "c1", "b1", "POS-1", "open"),
                calls: calls.clone(),
            }),
            Arc::new(FakePort {
                authority: PosAuthority {
                    actor: actor(),
                    entitlements: PosWorkspaceEntitlements::default(),
                },
                calls: Arc::new(AtomicUsize::new(0)),
            }),
        );
        let mut filtered = admitted(vec![("id", false)]);
        filtered.filters = vec![Filter {
            field: "state".to_owned(),
            op: Op::Eq,
            values: vec![Val::Text("completed".to_owned())],
        }];
        assert_eq!(
            code(block_on(owner.query(&filtered)).unwrap_err()),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(calls.load(Ordering::SeqCst), MAX_SCAN_PAGES + 1);
    }

    #[test]
    fn header_valid_rejects_unsafe_amounts_bad_state_and_missing_register() {
        assert!(header_valid(
            &sale("s1", "c1", "b1", "POS-1", "open"),
            &actor(),
            true
        ));
        let mut unsafe_amount = sale("s1", "c1", "b1", "POS-1", "open");
        unsafe_amount.total_minor = MAX_SAFE_INTEGER + 1;
        assert!(!header_valid(&unsafe_amount, &actor(), true));
        let mut bad_state = sale("s1", "c1", "b1", "POS-1", "bogus");
        assert!(!header_valid(&bad_state, &actor(), true));
        assert!(!header_valid(
            &sale("s1", "c1", "b1", "POS-1", "open"),
            &actor(),
            false
        ));
    }
}

