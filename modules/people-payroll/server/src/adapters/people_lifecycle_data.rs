//! Native People lifecycle data port (register [5] explorer-detail leg).

use crate::adapters::native_read_sql::{
    read_statement, RD_IAM_LIFECYCLE_CASES_HR, RD_IAM_LIFECYCLE_CASES_RESTRICTED,
    RD_IAM_LIFECYCLE_CLEARANCE_OWNERS, RD_IAM_LIFECYCLE_PREPARATION,
    RD_LIFECYCLE_ACCESS_PACKAGES, RD_LIFECYCLE_ACTIVE_PEOPLE, RD_LIFECYCLE_GPO_JOBS,
    RD_LIFECYCLE_PREPARATION_TASKS, RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY,
    RD_LIFECYCLE_ROSTER, RD_LIFECYCLE_SETTINGS, RD_ORG_POSITION_PACKAGES_BY_POSITION,
};
use crate::adapters::native_r3_people_core::{PeopleCoreActor, PurchaseControlsPort};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type LifecycleDataFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Projection of slice-A `ExplorerActor`
/// (native_r3_explorer_detail/domain.rs:15-22) / people-core
/// `PeopleCoreActor` (native_r3_people_core/application.rs:105-115).
/// Composition projects; never synthesized.
#[derive(Clone, Debug)]
pub struct PeopleLifecycleDataActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    /// r64e03 delta: verified role (`x-erpx-context-role`). Only the
    /// purchases leg consumes it (`PeopleControlsActor.role`, bound as
    /// $3 in SQL_PEOPLE_CURRENT_ALLOWED_PG; NULL fails closed to a
    /// miss — people_purchase_controls.rs:67-82). Both projections
    /// pass the verified value through (people-core http and the
    /// widened slice-A explorer actor, W1); absent header stays None.
    pub role: Option<String>,
    pub holding_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl PeopleLifecycleDataActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
    /// Retained `hrView = hasPermission(actor, "people.manage")`
    /// (application/people-lifecycle.ts:183).
    pub fn hr_view(&self) -> bool {
        self.has("people.manage")
    }
    /// Retained readable gate (domain/people-lifecycle.ts:44-48):
    /// none of people.manage / iam.read / organization.manage fails
    /// PERMISSION_REQUIRED (403).
    pub fn require_readable(&self) -> Result<(), BusinessError> {
        if ["people.manage", "iam.read", "organization.manage"]
            .iter()
            .any(|p| self.has(p))
        {
            Ok(())
        } else {
            Err(permission_required())
        }
    }
    fn core_actor(&self) -> PeopleCoreActor {
        // Projection precedent: people_access_data.rs:48-64.
        PeopleCoreActor {
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            holding_id: self.holding_id.clone(),
            permissions: self.permissions.clone(),
            session_id: None,
        }
    }
}

fn unavailable() -> BusinessError {
    crate::adapters::native_r3_explorer_detail::unavailable()
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "People access is unavailable for this role.",
    )
}

/// THE port. TS `lifecycle(actor)` = `peopleLifecycleData(write, actor)`
/// (adapters/people-explorer-detail.ts:22); slice-A aggregate field
/// `lifecycle` (native_r3_explorer_detail/application.rs:39);
/// people-core `LifecyclePort` (application.rs:139) projects onto it.
pub trait PeopleLifecycleDataPort: Send + Sync {
    fn lifecycle_data<'a>(
        &'a self,
        actor: &'a PeopleLifecycleDataActor,
    ) -> LifecycleDataFuture<'a, Value>;
}

pub struct PgPeopleLifecycleData {
    pool: DatabasePool,
    purchases: Option<Arc<dyn PurchaseControlsPort>>,
}

impl PgPeopleLifecycleData {
    /// Mirrors `PeopleAccessData::bind(holding, control)`
    /// (platform/composition/src/people_access_data.rs:39): the owner
    /// owns shaping, composition owns pool/port wiring. `purchases`
    /// stays optional; unbound omits the key (people-core precedent,
    /// application.rs:158-163) — the explorer aggregate then carries
    /// no `purchases` member, matching the optional UI field
    /// (ui/src/lib/people-lifecycle.ts:14 in blob offsets).
    pub fn bind(
        pool: DatabasePool,
        purchases: Option<Arc<dyn PurchaseControlsPort>>,
    ) -> Self {
        Self { pool, purchases }
    }
}

/// Retained org-owned node list, verbatim from the organization
/// registry (organization_owner_write.rs:1464-1466,
/// PEOPLE_LIFECYCLE_DATA_NODES :268); slice-A postgres.rs already
/// reads `organization_nodes` directly on the holding pool (:28).
const SQL_LIFECYCLE_NODES: &str = "SELECT id,display_name name,kind \
    FROM organization_nodes WHERE company_id=$1 AND status='active' \
    ORDER BY display_name,id";

/// Retained identity control-plan GPO accounts, verbatim from
/// control_read_plan.rs:1635-1636 (PC_LIFECYCLE_GPO_ACCOUNTS :242,
/// bind Text :2695), `?` renumbered to $1. TS executes it on the
/// caller holding database (people-lifecycle-facts.ts:27-34).
const SQL_LIFECYCLE_GPO_ACCOUNTS: &str = "SELECT DISTINCT m.person_id, \
    i.connection_id,i.external_id FROM iam_members m \
    JOIN iam_identities i ON i.id=m.identity_id \
    AND i.company_id=m.company_id AND i.user_id=m.user_id \
    WHERE m.company_id=$1 AND m.status='active' \
    AND m.person_id IS NOT NULL AND i.enabled=true";

/// Effective GPO rules per position. Join mirrors the landed Rust
/// repository read (position_gpo_postgres.rs:1062-1068) plus the
/// `directory_config_status` column the TS shaping reads
/// (application/people-lifecycle.ts:192-194,234-242; column listed
/// at control_read_plan.rs:1654). TS feeds this from
/// `ports.effectiveGpoRules(actor)` (application:188, adapters:313);
/// no registered people-payroll RD kind exists for it at HEAD, and
/// the Rust `EffectiveRule` carrier drops status/position_id — this
/// holding-pool query is the evidence-based substitute (flagged for
/// lead: prefer promoting it to an identity-access public port if
/// the council rejects owner-local reads of organization_gpo_rules).
const SQL_LIFECYCLE_GPO_RULES: &str = "SELECT r.id,r.connection_id, \
    r.directory_config_status,p.id position_id \
    FROM organization_positions p JOIN organization_gpo_rules r \
    ON r.company_id=p.company_id AND r.active \
    AND r.target_kind='position' AND r.target_id=p.id \
    WHERE p.company_id=$1 AND p.active=1 ORDER BY p.id,r.id";

fn now_ms() -> i64 {
    // Precedent: people_access_data.rs:67-72 (TS clock: Date.now,
    // people-lifecycle.ts adapters:313).
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `?` -> `$n` renumbering (people_lifecycle_work.rs:567-580).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Resolve a registered RD kind and renumber it
/// (people_lifecycle_work.rs:582-588); bind-count mismatch fails
/// closed, never a partial read.
fn plan_sql(kind: &str, binds: usize) -> Result<String, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    if statement.bind_count != binds {
        return Err(unavailable());
    }
    Ok(numbered(statement.sql))
}

type Binds = Vec<Option<String>>;

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// Execute one registered RD kind on the caller connection
/// (people_lifecycle_work.rs:590-601).
async fn fetch_kind(
    connection: &mut PgConnection,
    kind: &str,
    binds: Binds,
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let sql = plan_sql(kind, binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for value in &binds {
        query = query.bind(value.as_deref());
    }
    query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

async fn fetch_sql(
    connection: &mut PgConnection,
    sql: &str,
    binds: Binds,
) -> Result<Vec<sqlx::postgres::PgRow>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()));
    for value in &binds {
        query = query.bind(value.as_deref());
    }
    query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, BusinessError> {
    row.try_get(key).map_err(|_| unavailable())
}

fn opt_text(
    row: &sqlx::postgres::PgRow,
    key: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get(key).map_err(|_| unavailable())
}

fn num(row: &sqlx::postgres::PgRow, key: &str) -> Result<i64, BusinessError> {
    // RD binds/columns mix INTEGER and BIGINT; sqlx decodes both to
    // i64 only when the column type matches, so callers read counts
    // via num_or_i32 below where the DDL says INTEGER.
    row.try_get(key).map_err(|_| unavailable())
}

fn int(row: &sqlx::postgres::PgRow, key: &str) -> Result<i64, BusinessError> {
    row.try_get::<i32, _>(key)
        .map(i64::from)
        .map_err(|_| unavailable())
}

fn jval(row: &sqlx::postgres::PgRow, key: &str) -> Result<Value, BusinessError> {
    // JSONB columns (packages/cases/settings definition,
    // review_snapshot): TS parses text forms field-by-field
    // (adapters/people-lifecycle.ts:41-44,98); sqlx decodes jsonb
    // natively, as people_lifecycle_work.rs:629 does for definition.
    row.try_get(key).map_err(|_| unavailable())
}

fn jval_opt(row: &sqlx::postgres::PgRow, key: &str) -> Value {
    row.try_get(key).unwrap_or(Value::Null)
}

/// people_access_packages row (migrations holding-write
/// 0026_people_lifecycle.sql:3-7; RD SELECT * at
/// native_read_sql.rs:2031). TS additionally parses `definition`
/// text (adapters:42,96).
fn package_row(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    Ok(json!({
        "company_id": text(row, "company_id")?,
        "id": text(row, "id")?,
        "version": int(row, "version")?,
        "published_revision": int(row, "published_revision")?,
        "definition": jval(row, "definition")?,
    }))
}

/// Case row. HR variant selects the 19-column list at
/// native_read_sql.rs:3102 (+ directoryStatus CASE); restricted
/// variant selects 12 columns + directoryStatus (:3110) and masks
/// last_error to 'Preparation needs attention'. TS parses
/// definition/review_snapshot (adapters:43,98); the SQL already
/// applies the restricted mask, so shaping only stamps
/// cutoffEffective (application:209-212).
fn case_row(
    row: &sqlx::postgres::PgRow,
    hr_view: bool,
) -> Result<Value, BusinessError> {
    let mut out = Map::new();
    out.insert("id".into(), json!(text(row, "id")?));
    out.insert("company_id".into(), json!(text(row, "company_id")?));
    out.insert("person_id".into(), json!(text(row, "person_id")?));
    out.insert("engagement_id".into(), json!(text(row, "engagement_id")?));
    out.insert("kind".into(), json!(text(row, "kind")?));
    out.insert("status".into(), json!(text(row, "status")?));
    out.insert("version".into(), json!(int(row, "version")?));
    out.insert("effective_at".into(), json!(num(row, "effective_at")?));
    out.insert("package_id".into(), json!(opt_text(row, "package_id")?));
    out.insert(
        "package_revision".into(),
        json!(row
            .try_get::<Option<i32>, _>("package_revision")
            .map_err(|_| unavailable())?
            .map(i64::from)),
    );
    out.insert("updated_at".into(), json!(num(row, "updated_at")?));
    out.insert("last_error".into(), json!(opt_text(row, "last_error")?));
    out.insert("directoryStatus".into(), json!(text(row, "directoryStatus")?));
    if hr_view {
        out.insert("attempts".into(), json!(int(row, "attempts")?));
        out.insert("next_attempt_at".into(), json!(num(row, "next_attempt_at")?));
        out.insert("definition".into(), jval(row, "definition")?);
        out.insert("review_snapshot".into(), jval(row, "review_snapshot")?);
        out.insert(
            "authorizing_assignment_id".into(),
            json!(opt_text(row, "authorizing_assignment_id")?),
        );
        out.insert("created_by".into(), json!(text(row, "created_by")?));
        out.insert(
            "departure_reason".into(),
            json!(opt_text(row, "departure_reason")?),
        );
        out.insert("workflow".into(), json!(text(row, "workflow")?));
    }
    Ok(Value::Object(out))
}

/// Preparation-task row. Directory variant selects the explicit
/// list at native_read_sql.rs:2718; HR variant is SELECT * over
/// people_preparation_tasks (0026:35-40 plus later columns listed
/// at native_read_sql.rs:3117). Core columns fail closed; HR-only
/// extras pass through when present (TS returns rows verbatim,
/// adapters:99-101). Shaping (document_references/completion_reason)
/// is applied by the caller per application:259.
fn task_row(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut out = Map::new();
    out.insert("id".into(), json!(text(row, "id")?));
    out.insert("position_id".into(), json!(opt_text(row, "position_id")?));
    out.insert("case_id".into(), json!(opt_text(row, "case_id")?));
    out.insert("kind".into(), json!(text(row, "kind")?));
    out.insert("title".into(), json!(text(row, "title")?));
    out.insert("status".into(), json!(text(row, "status")?));
    out.insert("assignee_id".into(), json!(opt_text(row, "assignee_id")?));
    out.insert("version".into(), json!(int(row, "version")?));
    out.insert("updated_at".into(), json!(num(row, "updated_at")?));
    out.insert("application_id".into(), json!(opt_text(row, "application_id")?));
    out.insert("clearance_type".into(), json!(opt_text(row, "clearance_type")?));
    // HR-only extras (absent as columns in the directory variant).
    if let Ok(v) = row.try_get::<String, _>("due_date") {
        out.insert("due_date".into(), json!(v));
    }
    if let Ok(v) = row.try_get::<String, _>("responsibility") {
        out.insert("responsibility".into(), json!(v));
    }
    if let Ok(v) = row.try_get::<bool, _>("privileged") {
        out.insert("privileged".into(), json!(v));
    }
    out.insert("completed_by".into(), json!(opt_text(row, "completed_by").ok().flatten()));
    out.insert("completed_at".into(), json!(jval_opt(row, "completed_at")));
    out.insert("completion_reason".into(), json!(opt_text(row, "completion_reason").ok().flatten()));
    // document_references is forced to [] by shaping; read for shape only.
    let _ = jval_opt(row, "document_references");
    Ok(Value::Object(out))
}

/// Retained `visible(actor, row)` (domain/people-lifecycle.ts:48-52).
fn visible(actor: &PeopleLifecycleDataActor, branch: Option<&str>, dept: Option<&str>) -> bool {
    (actor.branch_id.is_none() || branch == actor.branch_id.as_deref())
        && (actor.department_id.is_none() || dept == actor.department_id.as_deref())
}

fn map_unit_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    // Precedent: native_r3_explorer_detail/postgres.rs:34-39.
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl PeopleLifecycleDataPort for PgPeopleLifecycleData {
    fn lifecycle_data<'a>(
        &'a self,
        actor: &'a PeopleLifecycleDataActor,
    ) -> LifecycleDataFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let purchases = self.purchases.clone();
        Box::pin(async move {
            // Retained readable gate first (application:182;
            // domain:44-48). The purchased-read wrapper
            // (adapters:332) stays a composition concern: its
            // controls object is fetched below via the port.
            actor.require_readable()?;
            let hr_view = actor.hr_view();
            let now = now_ms();
            let company = actor.company_id.clone();
            let scoped: Binds = vec![
                some(&company),
                actor.branch_id.clone(),
                actor.branch_id.clone(),
                actor.department_id.clone(),
                actor.department_id.clone(),
            ];
            let core = actor.core_actor();
            let purchases = match &purchases {
                Some(port) => Some(port.purchase_controls(&core).await?),
                None => None,
            };
            let result = unit
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| -> std::pin::Pin<
                        Box<
                            dyn std::future::Future<
                                Output = Result<Value, PgTransactionError<BusinessError>>,
                            >
                                + Send
                                + '_,
                        >,
                    > {
                    let company = company.clone();
                    let scoped = scoped.clone();
                    let branch = actor.branch_id.clone();
                    let dept = actor.department_id.clone();
                    let permissions = actor.permissions.clone();
                    Box::pin(async move { let result: Result<Value, BusinessError> = async move {
                        let connection: &mut PgConnection = connection;
                        // 1. Positions + visible filter (application:185-187).
                        let pos_rows = fetch_kind(
                            connection,
                            RD_ORG_POSITION_PACKAGES_BY_POSITION,
                            vec![some(&company)],
                        )
                        .await?;
                        let mut positions: Vec<Map<String, Value>> = Vec::new();
                        for row in &pos_rows {
                            let row_branch = opt_text(row, "branch_id")?;
                            let row_dept = opt_text(row, "department_id")?;
                            if !visible(
                                &PeopleLifecycleDataActor {
                                    company_id: company.clone(),
                                    user_id: String::new(),
                                    assignment_id: None,
                                    role: None,
                                    holding_id: None,
                                    branch_id: branch.clone(),
                                    department_id: dept.clone(),
                                    permissions: Vec::new(),
                                },
                                row_branch.as_deref(),
                                row_dept.as_deref(),
                            ) {
                                continue;
                            }
                            positions.push(json!({
                                "id": text(row, "id")?,
                                "title": text(row, "title")?,
                                "version": int(row, "version")?,
                                "requirements": text(row, "requirements")?,
                                "package_id": opt_text(row, "package_id")?,
                                "package_revision": jval_opt(row, "package_revision"),
                                "branch_id": row_branch,
                                "department_id": row_dept,
                                "level_id": text(row, "level_id")?,
                                "active": int(row, "active")?,
                            }).as_object().cloned().ok_or_else(unavailable)?);
                        }
                        // 2. GPO rules -> position.gpo (application:188-195).
                        let rule_rows = fetch_sql(connection, SQL_LIFECYCLE_GPO_RULES, vec![some(&company)]).await?;
                        let mut gpo_by_position: BTreeMap<String, Vec<Map<String, Value>>> = BTreeMap::new();
                        for row in &rule_rows {
                            gpo_by_position.entry(text(row, "position_id")?).or_default().push(json!({
                                "id": text(row, "id")?,
                                "connection_id": text(row, "connection_id")?,
                                "directory_config_status": text(row, "directory_config_status")?,
                            }).as_object().cloned().ok_or_else(unavailable)?);
                        }
                        for position in &mut positions {
                            let pid = position.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
                            let policies = gpo_by_position.get(&pid).cloned().unwrap_or_default();
                            let status = if policies.is_empty() {
                                Value::Null
                            } else if policies.iter().any(|p| p.get("directory_config_status").and_then(Value::as_str) == Some("blocked")) {
                                json!("blocked")
                            } else if policies.iter().all(|p| p.get("directory_config_status").and_then(Value::as_str) == Some("directory_applied")) {
                                json!("directory_applied")
                            } else {
                                json!("pending")
                            };
                            position.insert("gpo".into(), json!({ "mapped": !policies.is_empty(), "directoryStatus": status }));
                        }
                        // 3. Packages + scoped filter (application:196-202).
                        let pkg_rows = fetch_kind(connection, RD_LIFECYCLE_ACCESS_PACKAGES, vec![some(&company)]).await?;
                        let all_packages: Vec<Value> = pkg_rows.iter().map(package_row).collect::<Result<_, _>>()?;
                        let scoped_actor = branch.is_some() || dept.is_some();
                        let bound: BTreeSet<String> = positions.iter().filter_map(|p| p.get("package_id")).filter_map(Value::as_str).map(str::to_owned).collect();
                        let packages: Vec<Value> = if scoped_actor {
                            all_packages.into_iter().filter(|p| {
                                p.get("id").and_then(Value::as_str).is_some_and(|id| bound.contains(id))
                            }).collect()
                        } else {
                            all_packages
                        };
                        // 4. Cases + cutoffEffective (application:206-212).
                        let case_kind = if hr_view { RD_IAM_LIFECYCLE_CASES_HR } else { RD_IAM_LIFECYCLE_CASES_RESTRICTED };
                        let case_rows = fetch_kind(connection, case_kind, scoped.clone()).await?;
                        let mut cases: Vec<Value> = Vec::new();
                        for row in &case_rows {
                            let mut case = case_row(row, hr_view)?;
                            let status = text(row, "status")?;
                            let effective = num(row, "effective_at")?;
                            let cutoff = (status == "scheduled" || status == "completed") && effective <= now;
                            case.as_object_mut().ok_or_else(unavailable)?.insert("cutoffEffective".into(), json!(cutoff));
                            cases.push(case);
                        }
                        // 5. Tasks + retained visibility (application:213-219,259).
                        let task_kind = if hr_view { RD_LIFECYCLE_PREPARATION_TASKS } else { RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY };
                        let task_rows = fetch_kind(connection, task_kind, vec![some(&company)]).await?;
                        let position_ids: BTreeSet<String> = positions.iter().filter_map(|p| p.get("id")).filter_map(Value::as_str).map(str::to_owned).collect();
                        let case_ids: BTreeSet<String> = cases.iter().filter_map(|c| c.get("id")).filter_map(Value::as_str).map(str::to_owned).collect();
                        let mut tasks: Vec<Value> = Vec::new();
                        for row in &task_rows {
                            let mut task = task_row(row)?;
                            let obj = task.as_object_mut().ok_or_else(unavailable)?;
                            let keep = if let Some(pid) = obj.get("position_id").and_then(Value::as_str) {
                                position_ids.contains(pid)
                            } else if obj.get("application_id").and_then(Value::as_str).is_some() {
                                branch.is_none() && dept.is_none() && permissions.iter().any(|p| p == "iam.directory.manage")
                            } else {
                                obj.get("case_id").and_then(Value::as_str).is_some_and(|id| case_ids.contains(id))
                            };
                            if !keep {
                                continue;
                            }
                            let clearance = obj.get("clearance_type").and_then(Value::as_str).map(str::to_owned);
                            obj.insert("document_references".into(), json!([]));
                            if matches!(clearance.as_deref(), Some("finance") | Some("payroll")) {
                                obj.remove("completion_reason");
                            }
                            tasks.push(task);
                        }
                        // 6. Settings row (application:220; adapters:102-104).
                        let setting_rows = fetch_kind(connection, RD_LIFECYCLE_SETTINGS, vec![some(&company)]).await?;
                        let settings_row = setting_rows.first();
                        let (settings_version, definition) = match settings_row {
                            Some(row) => (int(row, "version")?, jval(row, "definition")?),
                            None => (0, Value::Null),
                        };
                        // 7. Roster + preparation -> itStatus (application:221-228).
                        let roster_rows = fetch_kind(connection, RD_LIFECYCLE_ROSTER, scoped.clone()).await?;
                        let prep_rows = fetch_kind(connection, RD_IAM_LIFECYCLE_PREPARATION, vec![some(&now.to_string()), some(&company)]).await?;
                        let mut preparation: Vec<Map<String, Value>> = Vec::new();
                        for row in &prep_rows {
                            preparation.push(json!({
                                "engagement_id": text(row, "engagement_id")?,
                                "position_id": opt_text(row, "position_id")?,
                                "package_id": text(row, "package_id")?,
                                "package_revision": jval_opt(row, "package_revision"),
                                "active": row.try_get::<bool, _>("active").map_err(|_| unavailable())?,
                                "status": opt_text(row, "status")?,
                                "pending": row.try_get::<bool, _>("pending").map_err(|_| unavailable())?,
                            }).as_object().cloned().ok_or_else(unavailable)?);
                        }
                        let mut roster: Vec<Map<String, Value>> = Vec::new();
                        for row in &roster_rows {
                            let mut employee = json!({
                                "id": text(row, "id")?,
                                "name": text(row, "name")?,
                                "engagementId": text(row, "engagementId")?,
                                "positionId": opt_text(row, "positionId")?,
                                "managerPersonId": opt_text(row, "managerPersonId")?,
                                "status": text(row, "status")?,
                            }).as_object().cloned().ok_or_else(unavailable)?;
                            let engagement = employee.get("engagementId").and_then(Value::as_str).unwrap_or_default().to_owned();
                            let applied: Vec<&Map<String, Value>> = preparation.iter().filter(|a| a.get("engagement_id").and_then(Value::as_str) == Some(engagement.as_str())).collect();
                            let position_id = employee.get("positionId").and_then(Value::as_str).map(str::to_owned);
                            let position = position_id.as_deref().and_then(|pid| positions.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(pid)));
                            let it_status = if applied.iter().any(|a| a.get("status").and_then(Value::as_str) == Some("blocked")) {
                                "problem"
                            } else if applied.iter().any(|a| matches!(a.get("status").and_then(Value::as_str), Some("queued" | "running" | "retry")) || a.get("pending").and_then(Value::as_bool) == Some(true)) {
                                "working"
                            } else if applied.iter().any(|a| {
                                a.get("active").and_then(Value::as_bool) == Some(true)
                                    && a.get("position_id").and_then(Value::as_str).map(|v| Some(v)) == position_id.as_deref().map(Some)
                                    && a.get("package_id") == position.and_then(|p| p.get("package_id"))
                                    && a.get("package_revision") == position.and_then(|p| p.get("package_revision"))
                            }) {
                                "ready"
                            } else {
                                "waiting"
                            };
                            employee.insert("itStatus".into(), json!(it_status));
                            roster.push(employee);
                        }
                        // 8. GPO accounts+jobs -> gpoDelivery (application:229-243).
                        let account_rows = fetch_sql(connection, SQL_LIFECYCLE_GPO_ACCOUNTS, vec![some(&company)]).await?;
                        let job_rows = fetch_kind(connection, RD_LIFECYCLE_GPO_JOBS, vec![some(&company)]).await?;
                        let accounts: Vec<Map<String, Value>> = account_rows.iter().map(|row| {
                            Ok(json!({ "person_id": text(row, "person_id")?, "connection_id": text(row, "connection_id")?, "external_id": text(row, "external_id")? }).as_object().cloned().ok_or_else(unavailable)?)
                        }).collect::<Result<_, BusinessError>>()?;
                        let jobs: Vec<Map<String, Value>> = job_rows.iter().map(|row| {
                            Ok(json!({ "position_id": text(row, "position_id")?, "person_id": text(row, "person_id")?, "engagement_id": opt_text(row, "engagement_id")?, "account_id": opt_text(row, "account_id")?, "status": text(row, "status")?, "connection_id": text(row, "connection_id")?, "rule_id": text(row, "rule_id")? }).as_object().cloned().ok_or_else(unavailable)?)
                        }).collect::<Result<_, BusinessError>>()?;
                        for employee in &mut roster {
                            let person = employee.get("id").and_then(Value::as_str).unwrap_or_default().to_owned();
                            let engagement = employee.get("engagementId").and_then(Value::as_str).unwrap_or_default().to_owned();
                            let position_id = employee.get("positionId").and_then(Value::as_str).map(str::to_owned);
                            let active = employee.get("status").and_then(Value::as_str) == Some("active");
                            let policies: Vec<&Map<String, Value>> = position_id.as_deref().and_then(|pid| gpo_by_position.get(pid)).map(|v| v.iter().collect::<Vec<_>>()).unwrap_or_default();
                            let delivery = if !active || policies.is_empty() {
                                "none"
                            } else {
                                let mut has_blocked = false;
                                let mut has_awaiting = false;
                                let mut has_queued = false;
                                for policy in &policies {
                                    let conn = policy.get("connection_id").and_then(Value::as_str).unwrap_or_default();
                                    let rule_id = policy.get("id").and_then(Value::as_str).unwrap_or_default();
                                    let pstatus = policy.get("directory_config_status").and_then(Value::as_str).unwrap_or_default();
                                    if pstatus == "blocked" { has_blocked = true; continue; }
                                    let mine: Vec<&Map<String, Value>> = jobs.iter().filter(|j| {
                                        j.get("rule_id").and_then(Value::as_str) == Some(rule_id)
                                            && j.get("connection_id").and_then(Value::as_str) == Some(conn)
                                            && j.get("position_id").and_then(Value::as_str) == position_id.as_deref()
                                            && j.get("person_id").and_then(Value::as_str) == Some(person.as_str())
                                            && j.get("engagement_id").and_then(Value::as_str) == Some(engagement.as_str())
                                    }).collect();
                                    if mine.iter().any(|j| j.get("status").and_then(Value::as_str) == Some("blocked")) { has_blocked = true; continue; }
                                    let accts: Vec<&Map<String, Value>> = accounts.iter().filter(|a| a.get("person_id").and_then(Value::as_str) == Some(person.as_str()) && a.get("connection_id").and_then(Value::as_str) == Some(conn)).collect();
                                    if accts.is_empty() { has_awaiting = true; continue; }
                                    let applied = pstatus == "directory_applied" && accts.iter().all(|a| {
                                        let ext = a.get("external_id").and_then(Value::as_str).unwrap_or_default();
                                        mine.iter().any(|j| j.get("account_id").and_then(Value::as_str) == Some(ext) && j.get("status").and_then(Value::as_str) == Some("directory_applied"))
                                    });
                                    if !applied { has_queued = true; }
                                }
                                if has_blocked { "blocked" } else if has_awaiting { "awaiting_identity" } else if has_queued { "queued" } else { "directory_applied" }
                            };
                            employee.insert("gpoDelivery".into(), json!(delivery));
                        }
                        // 9. Managers, nodes, clearance owners (application:244-250).
                        let manager_rows = fetch_kind(connection, RD_LIFECYCLE_ACTIVE_PEOPLE, vec![some(&company)]).await?;
                        let managers: Vec<Value> = manager_rows.iter().map(|row| Ok(json!({ "id": text(row, "id")?, "name": text(row, "name")? }))).collect::<Result<_, BusinessError>>()?;
                        let node_rows = fetch_sql(connection, SQL_LIFECYCLE_NODES, vec![some(&company)]).await?;
                        let nodes: Vec<Value> = node_rows.iter().map(|row| Ok(json!({ "id": text(row, "id")?, "name": text(row, "name")?, "kind": text(row, "kind")? }))).collect::<Result<_, BusinessError>>()?;
                        let owner_rows = fetch_kind(connection, RD_IAM_LIFECYCLE_CLEARANCE_OWNERS, vec![some(&company), some(&now.to_string())]).await?;
                        let clearance_owners: Vec<Value> = owner_rows.iter().map(|row| Ok(json!({ "id": text(row, "id")?, "name": text(row, "name")?, "payroll": row.try_get::<bool, _>("payroll").map_err(|_| unavailable())?, "finance": row.try_get::<bool, _>("finance").map_err(|_| unavailable())?, "equipment": row.try_get::<bool, _>("equipment").map_err(|_| unavailable())? }))).collect::<Result<_, BusinessError>>()?;
                        // 10. Assemble in retained return order (application:251-283).
                        let settings = if hr_view {
                            let mut s = json!({
                                "version": settings_version,
                                "itAssigneeId": Value::Null,
                                "onboardingTasks": [],
                                "offboardingTasks": ["Hand over work and pending approvals", "Return assigned equipment"],
                            }).as_object().cloned().ok_or_else(unavailable)?;
                            if let Some(def) = definition.as_object() {
                                for (k, v) in def { s.insert(k.clone(), v.clone()); }
                            }
                            Value::Object(s)
                        } else {
                            json!({
                                "version": settings_version,
                                "itAssigneeId": definition.get("itAssigneeId").cloned().unwrap_or(Value::Null),
                                "onboardingTasks": [],
                                "offboardingTasks": [],
                            })
                        };
                        Ok::<Value, BusinessError>(json!({
                            "clearanceOwners": if hr_view { clearance_owners } else { vec![] },
                            "roster": roster,
                            "managers": if hr_view { managers } else { vec![] },
                            "nodes": nodes,
                            "positions": positions,
                            "packages": packages,
                            "cases": cases,
                            "tasks": tasks,
                            "settings": settings,
                            "canPrepare": permissions.iter().any(|p| p == "iam.directory.manage") && branch.is_none() && dept.is_none(),
                            "canManage": hr_view,
                            "canReview": permissions.iter().any(|p| p == "iam.manage"),
                        }))
                    }.await;
                    result.map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(map_unit_error)?;
            let mut out = result.as_object().cloned().ok_or_else(unavailable)?;
            if let Some(purchases) = purchases {
                out.insert("purchases".into(), purchases);
            }
            Ok(Value::Object(out))
        })
    }
}

// r64e03 land notes (lead compile check, not code):
// - Purchased-read DECISION (403 on unpurchased, capability
//   people.lifecycle / foundation.identity) is NOT in this port:
//   it only merges the controls object via PurchaseControlsPort.
//   Disabled-mode parity is exact; enforced mode needs the r63d04
//   draft-05 withPeoplePurchasedRead wrapper at composition (see
//   REPORT.md). Do not flip [5] on this file alone.
// - The unit closure captures `actor`/`company`/`scoped`/`branch`/
//   `dept`/`now`/`hr_view`; confirm move/clone at compile time
//   (pattern: native_r3_explorer_detail/postgres.rs:79-86 clones
//   before the async block). Integer widths (i32 vs i64) and bool
//   decodes follow 0026 DDL per r61b01 risk 4 — live-schema check.
// - SQL_LIFECYCLE_GPO_RULES is new owner-local SQL (r61b01 risk 1):
//   no people-payroll RD kind exists; lead may instead promote an
//   identity-access public port. Either way no trait/bind change.
