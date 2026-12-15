//! Native owner slice for `GET .../people/explorer-detail`.
//!
//! Selection, Holding authorize, pay-group options and staff-level
//! history execute with sqlx here, using the retained owner statements
//! byte-for-byte (binds rewritten `?` to `$n`). The remaining detail
//! branches (organization overview, private person, directory options,
//! staff settings, lifecycle, branding, administration, appointment
//! authority) are cross-owner reads behind `PeopleExplorerPorts` for
//! composition; the Pg implementation fails them closed with
//! `unavailable` instead of inventing SQL. No TypeScript SQL or fallback
//! is added, and the retained Next route is left in place for the lead.

use crate::adapters::native_pay_group_options::{
    PayGroupOptionsRead, PgPayGroupOptionsRead,
};
use crate::application::native_r3_people_explorer_detail::{
    PeopleExplorerFacts, PeopleExplorerFuture, PeopleExplorerPorts, PeopleExplorerSearch,
    people_explorer_detail,
};
use crate::domain::native_r3_people_explorer_detail::{
    PeopleExplorerActor, PeopleExplorerKind, PeopleExplorerTarget, assignment_forbidden,
    configuration_invalid, invalid_selection, not_found, scoped, scope_required, unavailable,
    valid_change, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Row;
use std::{collections::BTreeMap, sync::Arc, time::SystemTime};

/// Retained `people_payroll_rd_directory_selected_current` plan verbatim
/// (`adapters/native_read_sql.rs`); binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_PERSON: &str = "SELECT p.id AS person_id,e.id AS engagement_id,e.company_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) c ON c.id=e.company_id AND c.kind='company' AND c.status='active' WHERE p.status='active' AND p.merged_into_id IS NULL AND e.worker_type='employee' AND e.status IN ('active','suspended') AND e.start_date<=CURRENT_DATE::text AND (e.end_date IS NULL OR e.end_date>=CURRENT_DATE::text) AND e.id=$1";
/// Retained `people_payroll_rd_directory_selected_archived` plan verbatim;
/// binds: company, branch, branch, department, department, engagement id
/// (`archivedScope(actor)` then the selection id).
pub const SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED: &str = "SELECT p.id AS person_id,e.id AS engagement_id,p.company_id FROM hr_people p LEFT JOIN LATERAL(SELECT x.id,x.company_id,x.branch_id,x.department_id,x.position_id,x.job_title,x.status FROM hr_engagements x WHERE x.person_id=p.id AND x.company_id=p.company_id AND x.worker_type='employee' ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) e ON true LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions) op ON op.id=e.position_id AND op.company_id=p.company_id AND op.active=1 WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND (EXISTS(SELECT 1 FROM hr_engagements employee WHERE employee.person_id=p.id AND employee.company_id=p.company_id AND employee.worker_type='employee') OR NOT EXISTS(SELECT 1 FROM hr_engagements any_engagement WHERE any_engagement.person_id=p.id AND any_engagement.company_id=p.company_id)) AND (p.status='archived' OR e.status='ended') AND NOT EXISTS(SELECT 1 FROM hr_engagements current WHERE current.person_id=p.id AND current.company_id=p.company_id AND current.status IN ('active','onboarding','suspended')) AND ($2::text IS NULL OR e.branch_id=$3) AND ($4::text IS NULL OR e.department_id=$5) AND e.id=$6";
/// Retained `org_read_system_directory_company_node` (company/unassigned).
pub const SQL_PEOPLE_EXPLORER_COMPANY_NODE: &str =
    "SELECT id AS \"companyId\" FROM organization_nodes WHERE id=$1 AND kind='company' AND status='active'";
/// Retained `org_read_system_directory_position_company`.
pub const SQL_PEOPLE_EXPLORER_POSITION_COMPANY: &str = "SELECT p.company_id AS \"companyId\" FROM organization_positions p JOIN organization_nodes c ON c.id=p.company_id AND c.kind='company' AND c.status='active' WHERE p.id=$1 AND p.active=1";
/// Retained `org_read_system_directory_level_company`.
pub const SQL_PEOPLE_EXPLORER_LEVEL_COMPANY: &str = "SELECT l.company_id AS \"companyId\" FROM staff_levels l JOIN organization_nodes c ON c.id=l.company_id AND c.kind='company' AND c.status='active' WHERE l.id=$1 AND l.active=1";
/// Retained `org_read_system_directory_node_company` (branch/department/
/// team; a branch selection also resolves a `headquarters` node). Binds:
/// id, kind, kind.
pub const SQL_PEOPLE_EXPLORER_NODE_COMPANY: &str = "SELECT n.company_id AS \"companyId\" FROM organization_nodes n JOIN organization_nodes c ON c.id=n.company_id AND c.kind='company' AND c.status='active' WHERE n.id=$1 AND n.status='active' AND (n.kind=$2 OR ($3='branch' AND n.kind='headquarters'))";
/// Retained `pc_directory_assignment_facts` verbatim
/// (identity-access `control_read_plan.rs`); binds: assignment, user,
/// role, company, scope kind, now ms, now ms.
pub const SQL_PEOPLE_EXPLORER_ASSIGNMENT: &str = "SELECT 1 FROM assignments a JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active' WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 AND a.company_id=$4 AND a.scope_kind=$5 AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$6 AND a.valid_until>$7";
/// Retained lane-28 `LEVEL_HISTORY_SQL` verbatim (operations
/// `native_lane_28/domain.rs`); binds: engagement id.
pub const SQL_PEOPLE_EXPLORER_LEVEL_HISTORY: &str = "SELECT h.created_at,h.reason,l.name AS level_name,old.name AS previous_level_name FROM (SELECT \"id\",\"engagement_id\",\"previous_level_id\",\"level_id\",\"actor_id\",\"reason\",\"command_id\",\"created_at\",\"insertion_order\" FROM staff_level_history) h JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=h.level_id LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) old ON old.id=h.previous_level_id WHERE h.engagement_id=$1 ORDER BY h.created_at DESC";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Pg ports for the branches this owner executes itself (selection,
/// authorize, pay groups, level history). Cross-owner branches fail
/// closed until composition binds them; use `router_with_ports` with a
/// composing implementation to serve the full aggregate.
pub struct PgPeopleExplorerPorts {
    pool: DatabasePool,
    pay_groups: PgPayGroupOptionsRead,
}

impl PgPeopleExplorerPorts {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pay_groups: PgPayGroupOptionsRead::new(pool.clone()),
            pool,
        }
    }
}

fn person_facts(row: &sqlx::postgres::PgRow) -> Result<PeopleExplorerFacts, BusinessError> {
    Ok(PeopleExplorerFacts {
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        person_id: Some(row.try_get("person_id").map_err(|_| unavailable())?),
        engagement_id: Some(row.try_get("engagement_id").map_err(|_| unavailable())?),
    })
}

fn company_facts(row: &sqlx::postgres::PgRow) -> Result<PeopleExplorerFacts, BusinessError> {
    Ok(PeopleExplorerFacts {
        company_id: row.try_get("companyId").map_err(|_| unavailable())?,
        person_id: None,
        engagement_id: None,
    })
}

impl PeopleExplorerPorts for PgPeopleExplorerPorts {
    fn selection<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
        binding_id: &'a str,
        kind: PeopleExplorerKind,
        id: &'a str,
        archived: bool,
    ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
        if !scoped(actor, binding_id) {
            return Box::pin(async move { Err(scope_required()) });
        }
        let bad = !valid_id(id)
            || actor.role.as_deref().is_none_or(|v| !valid_id(v))
            || actor.assignment_scope.as_deref().is_none_or(|v| !valid_id(v));
        if bad {
            return Box::pin(async move { Ok(None) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, branch, department, user, assignment, role, scope_kind, id, now) = (
            actor.company_id.clone(),
            actor.branch_id.clone(),
            actor.department_id.clone(),
            actor.user_id.clone(),
            actor.assignment_id.clone(),
            actor.role.clone().unwrap_or_default(),
            actor.assignment_scope.clone().unwrap_or_default(),
            id.to_owned(),
            now_ms(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, branch, department, id) = (
                    company.clone(),
                    branch.clone(),
                    department.clone(),
                    id.clone(),
                );
                Box::pin(async move {
                    let active = sqlx::query(SQL_PEOPLE_EXPLORER_ASSIGNMENT)
                        .bind(&assignment)
                        .bind(&user)
                        .bind(&role)
                        .bind(&company)
                        .bind(&scope_kind)
                        .bind(now)
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?
                        .is_some();
                    if !active {
                        return Err(assignment_forbidden().into());
                    }
                    if kind == PeopleExplorerKind::Person {
                        let current = sqlx::query(SQL_PEOPLE_EXPLORER_PERSON)
                            .bind(id.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if let Some(row) = current {
                            return Ok(Some(person_facts(&row)?));
                        }
                        if !archived {
                            return Ok(None);
                        }
                        let archived_row = sqlx::query(SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED)
                            .bind(company.as_str())
                            .bind(branch.as_deref())
                            .bind(branch.as_deref())
                            .bind(department.as_deref())
                            .bind(department.as_deref())
                            .bind(id.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        return Ok(match archived_row {
                            Some(row) => Some(person_facts(&row)?),
                            None => None,
                        });
                    }
                    let row = match kind {
                        PeopleExplorerKind::Company | PeopleExplorerKind::Unassigned => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_COMPANY_NODE)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Position => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_POSITION_COMPANY)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Level => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY)
                                .bind(id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                        PeopleExplorerKind::Branch
                        | PeopleExplorerKind::Department
                        | PeopleExplorerKind::Team
                        | PeopleExplorerKind::Person => {
                            sqlx::query(SQL_PEOPLE_EXPLORER_NODE_COMPANY)
                                .bind(id.as_str())
                                .bind(kind.as_str())
                                .bind(kind.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                        }
                    }
                    .map_err(|_| unavailable())?;
                    Ok(row.as_ref().map(company_facts).transpose()?)
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn organization<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
        _: &'a PeopleExplorerSearch,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn person<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
        _: &'a str,
        _: &'a str,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn directory_options<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn staff<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn payroll<'a>(
        &'a self,
        actor: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        let company = actor.company_id.clone();
        Box::pin(async move {
            let groups = self.pay_groups.options(&company).await?;
            Ok(Value::Array(
                groups
                    .iter()
                    .map(|group| {
                        json!({
                            "id": group.id,
                            "name": group.name,
                            "currency": group.currency,
                            "frequency": group.frequency,
                        })
                    })
                    .collect(),
            ))
        })
    }
    fn lifecycle<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn branding<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn administration<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn authority<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
    ) -> PeopleExplorerFuture<'a, Value> {
        Box::pin(async move { Err(unavailable()) })
    }
    fn history<'a>(
        &'a self,
        _: &'a PeopleExplorerActor,
        engagement_id: Option<&'a str>,
    ) -> PeopleExplorerFuture<'a, Value> {
        let Some(engagement_id) = engagement_id else {
            return Box::pin(async move { Ok(json!([])) });
        };
        if !valid_id(engagement_id) {
            return Box::pin(async move { Err(unavailable()) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let engagement_id = engagement_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let engagement_id = engagement_id.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY)
                        .bind(engagement_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let mut out = Vec::with_capacity(rows.len());
                    for row in &rows {
                        out.push(json!({
                            "created_at": row.try_get::<i64, _>("created_at").map_err(|_| unavailable())?,
                            "reason": row.try_get::<String, _>("reason").map_err(|_| unavailable())?,
                            "level_name": row.try_get::<Option<String>, _>("level_name").map_err(|_| unavailable())?,
                            "previous_level_name": row.try_get::<Option<String>, _>("previous_level_name").map_err(|_| unavailable())?,
                        }));
                    }
                    Ok(Value::Array(out))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_ASSIGNMENT_SCOPE: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-scope");
const CONTEXT_SCOPE_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-scope-holding");
const CONTEXT_SCOPE_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-scope-company");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

struct AppState {
    targets: BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_selection());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_selection()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid_selection)?;
    Ok(value.to_owned())
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    Ok(unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned))
}

fn actor(
    headers: &HeaderMap,
    binding_id: &str,
) -> Result<PeopleExplorerActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(PeopleExplorerActor {
        holding_id: binding_id.to_owned(),
        scope_holding_id: optional_id(headers, CONTEXT_SCOPE_HOLDING)?,
        scope_company_id: optional_id(headers, CONTEXT_SCOPE_COMPANY)?,
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: optional_id(headers, CONTEXT_ROLE)?,
        assignment_scope: optional_id(headers, CONTEXT_ASSIGNMENT_SCOPE)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_id(&target.binding_id)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(
    targets: BTreeMap<(String, String), (PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/explorer-detail",
            get(detail),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its exact Holding binding and ports.
pub fn router(
    targets: Vec<(PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(PeopleExplorerTarget, Arc<dyn PeopleExplorerPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> Option<u8> {
                    let digit = |byte: u8| -> Option<u8> {
                        match byte {
                            b'0'..=b'9' => Some(byte - b'0'),
                            b'a'..=b'f' => Some(byte - b'a' + 10),
                            b'A'..=b'F' => Some(byte - b'A' + 10),
                            _ => None,
                        }
                    };
                    Some(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                match hex(index + 1) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained `Object.fromEntries(searchParams)`: percent-decoded, a bare
/// key yields `""`, and the last occurrence of a repeated key wins.
fn params(query: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            out.insert(percent_decode(key), percent_decode(value));
        }
    }
    out
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let host = unique(&headers, header::HOST)?
            .filter(|host| !host.is_empty() && host.len() <= 253)
            .ok_or_else(not_found)?;
        let (target, ports) = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(not_found)?;
        let who = actor(&headers, &target.binding_id)?;
        let query = params(query.as_deref());
        let get = |name: &str| query.get(name).map(String::as_str);
        // Retained route zod bounds, in retained failure order.
        let kind = get("kind")
            .and_then(PeopleExplorerKind::parse)
            .ok_or_else(invalid_selection)?;
        let id = get("id")
            .filter(|v| !v.is_empty() && v.len() <= 180)
            .ok_or_else(invalid_selection)?;
        let tab = get("tab")
            .filter(|v| !v.is_empty() && v.len() <= 40)
            .ok_or_else(invalid_selection)?;
        let archived = match get("archived") {
            None | Some("false") => false,
            Some("true") => true,
            _ => return Err(invalid_selection()),
        };
        if !valid_change(get("changeId"), 200, 1)
            || !valid_change(get("changeState"), 20, 0)
            || !valid_change(get("changeQuery"), 120, 0)
            || !valid_change(get("changePage"), 12, 0)
        {
            return Err(invalid_selection());
        }
        let changes: Vec<(String, String)> = ["changeId", "changeState", "changeQuery", "changePage"]
            .iter()
            .filter_map(|name| get(name).map(|value| ((*name).to_owned(), value.to_owned())))
            .collect();
        people_explorer_detail(
            ports.as_ref(),
            &who,
            &target.binding_id,
            &slug,
            kind,
            id,
            tab,
            archived,
            &changes,
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePorts {
        facts: Option<PeopleExplorerFacts>,
    }

    impl PeopleExplorerPorts for FakePorts {
        fn selection<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: PeopleExplorerKind,
            _: &'a str,
            _: bool,
        ) -> PeopleExplorerFuture<'a, Option<PeopleExplorerFacts>> {
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
        fn organization<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a PeopleExplorerSearch,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"id": "org-1"})) })
        }
        fn person<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: &'a str,
            _: &'a str,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
        fn directory_options<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
        fn staff<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn payroll<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
        fn lifecycle<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn branding<'a>(&'a self, _: &'a PeopleExplorerActor) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn administration<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({})) })
        }
        fn authority<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(Value::Null) })
        }
        fn history<'a>(
            &'a self,
            _: &'a PeopleExplorerActor,
            _: Option<&'a str>,
        ) -> PeopleExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!([])) })
        }
    }

    fn target() -> PeopleExplorerTarget {
        PeopleExplorerTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            binding_id: "h-1".into(),
        }
    }

    fn ports() -> Arc<dyn PeopleExplorerPorts> {
        Arc::new(FakePorts {
            facts: Some(PeopleExplorerFacts {
                company_id: "acme-co".into(),
                person_id: None,
                engagement_id: None,
            }),
        })
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn request(query: &str, permissions: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/people/explorer-detail?{query} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_PEOPLE_EXPLORER_PERSON.contains("e.status IN ('active','suspended')"));
        assert!(SQL_PEOPLE_EXPLORER_PERSON.contains("e.id=$1"));
        assert!(SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED.contains("p.status='archived' OR e.status='ended'"));
        assert!(SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED.contains("e.id=$6"));
        assert!(SQL_PEOPLE_EXPLORER_COMPANY_NODE.contains("kind='company'"));
        assert!(SQL_PEOPLE_EXPLORER_POSITION_COMPANY.contains("p.active=1"));
        assert!(SQL_PEOPLE_EXPLORER_POSITION_COMPANY.contains("organization_positions"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY.contains("l.active=1"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_COMPANY.contains("staff_levels"));
        assert!(SQL_PEOPLE_EXPLORER_NODE_COMPANY.contains("n.kind='headquarters'"));
        assert!(SQL_PEOPLE_EXPLORER_ASSIGNMENT.contains("iam_assignment_active"));
        assert!(SQL_PEOPLE_EXPLORER_ASSIGNMENT.contains("a.valid_from<=$6"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY.contains("h.engagement_id=$1"));
        assert!(SQL_PEOPLE_EXPLORER_LEVEL_HISTORY.contains("ORDER BY h.created_at DESC"));
        for sql in [
            SQL_PEOPLE_EXPLORER_PERSON,
            SQL_PEOPLE_EXPLORER_PERSON_ARCHIVED,
            SQL_PEOPLE_EXPLORER_COMPANY_NODE,
            SQL_PEOPLE_EXPLORER_POSITION_COMPANY,
            SQL_PEOPLE_EXPLORER_LEVEL_COMPANY,
            SQL_PEOPLE_EXPLORER_NODE_COMPANY,
            SQL_PEOPLE_EXPLORER_ASSIGNMENT,
            SQL_PEOPLE_EXPLORER_LEVEL_HISTORY,
        ] {
            assert!(!sql.contains('?'), "retained ? bind leaked: {sql}");
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
    }

    #[tokio::test]
    async fn route_bounds_and_decoding_match_the_retained_route() {
        let (code, body) = serve(request(
            "kind=company&id=acme-co&tab=overview",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("Overview"));
        assert_eq!(body["data"]["selection"]["kind"], json!("company"));

        let (code, body) = serve(request(
            "kind=robot&id=acme-co&tab=overview",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_EXPLORER_SELECTION"));

        // Repeated keys: last wins; percent-decoding reaches the tab gate.
        let (code, body) = serve(request(
            "kind=robot&kind=company&id=acme-co&tab=over%76iew",
            "people.manage",
        ))
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("Overview"));
    }
}
