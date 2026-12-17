//! Support-owned ticket workspace and detail reads.
//!
//! Every query retains the exact selected Company/branch/department scope and
//! the current assignment/role read predicate used by the TypeScript reader.
//! Callers must supply the already-authorized selected context; this port only
//! reads support-owned facts and never opens, commits or retries a transaction.
use crate::domain::session::{SessionSnapshot, SessionStatus};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Current selected Support reader. Permission booleans are presentation
/// inputs; row visibility is still re-evaluated by the SQL predicate.
#[derive(Clone, Debug)]
pub struct SupportReadScope {
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub support_read: bool,
    pub records_read: bool,
    pub support_create: bool,
    pub support_work: bool,
    pub support_manage: bool,
    pub commerce_read: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportTicketWorkspaceRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub due_date: Option<String>,
    pub owner_id: Option<String>,
    pub version: i64,
    pub updated_at: i64,
    pub source_kind: String,
    pub source_record_json: Option<String>,
    pub issue: Option<String>,
    pub resolution: Option<String>,
    pub owner_name: Option<String>,
    pub customer_name: Option<String>,
    pub order_number: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportRecipient {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportSlaPolicyChoice {
    pub id: String,
    pub name: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupportOrderSource {
    pub id: String,
    pub number: String,
    pub version: i64,
    pub customer_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportSourceReference {
    pub kind: String,
    pub id: String,
    pub version: i64,
}

/// A stored source link is evidence; it never grants access to its owner.
pub fn parse_source_link(raw: &str) -> Option<SupportSourceReference> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let kind = value["kind"].as_str()?;
    let id = value["id"].as_str()?;
    if kind.is_empty()
        || id.is_empty()
        || id.chars().count() > 180
        || id.contains('\0')
    {
        return None;
    }
    Some(SupportSourceReference {
        kind: kind.to_owned(),
        id: id.to_owned(),
        version: value["version"].as_i64().filter(|version| *version > 0)?,
    })
}

fn serializable() -> Error {
    PersistenceError::new("SUPPORT_SERIALIZABLE_REQUIRED").into()
}

async fn require_serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(serializable());
    }
    Ok(())
}

fn limited() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_READ_LIMIT",
        "The Support read exceeds this bounded response.",
    )
    .into()
}

/// The TypeScript `supportTicketReadPredicate`: support.read on the selected
/// Company assignment, or records.read for the reporter of a non-order report.
pub(crate) fn read_predicate(assignment: &str, user: &str, role: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id={assignment} AND g.user_id={user} AND g.role={role} AND g.company_id=t.company_id
   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)
   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read')))"
    )
}

/// Exact `supportRecipientEligibility()` predicate for a ticket owner.
pub(crate) fn recipient_eligibility() -> &'static str {
    "EXISTS(SELECT 1 FROM assignments a JOIN hr_people p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"
}

/// Exact `reviewers` projection retained by the TypeScript ticket reader.
fn reviewer_count() -> &'static str {
    "(SELECT COUNT(DISTINCT m.user_id) FROM assignments m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.resolved_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM assignments a JOIN hr_people p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))))"
}

fn ticket_workspace_sql(permission: &str) -> String {
    format!(
        "SELECT t.id,t.title,t.issue,t.status,t.due_date,t.owner_id,t.version,t.updated_at,t.source_kind,t.source_record_json,t.resolution,o.number order_number,p.name customer_name,(SELECT legal_name FROM hr_people WHERE company_id=t.company_id AND user_id=t.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name
         FROM support_tickets t
         LEFT JOIN commerce_orders o ON o.id=t.order_id AND o.company_id=t.company_id
         LEFT JOIN finance_parties p ON p.id=t.customer_id AND p.company_id=t.company_id
         WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) AND ($3::text IS NULL OR t.department_id=$3)
           AND {permission}
         ORDER BY t.updated_at DESC,t.id LIMIT 200"
    )
}

/// Bounded ticket list in the selected Company/branch/department scope,
/// carrying the full ticket record plus the same owner/order facts as the
/// detail read so list consumers never render blank issue, resolution,
/// owner, customer or order fields.
pub async fn read_ticket_workspace(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<SupportTicketWorkspaceRow>, Error> {
    require_serializable(c).await?;
    let permission = read_predicate("$4", "$5", "$6");
    let sql = ticket_workspace_sql(&permission);
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.assignment_id)
        .bind(&scope.user_id)
        .bind(&scope.role)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportTicketWorkspaceRow {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                status: row.try_get("status")?,
                due_date: row.try_get("due_date")?,
                owner_id: row.try_get("owner_id")?,
                version: row.try_get("version")?,
                updated_at: row.try_get("updated_at")?,
                source_kind: row.try_get("source_kind")?,
                source_record_json: row.try_get("source_record_json")?,
                issue: row.try_get("issue")?,
                resolution: row.try_get("resolution")?,
                owner_name: row.try_get("owner_name")?,
                customer_name: row.try_get("customer_name")?,
                order_number: row.try_get("order_number")?,
            })
        })
        .collect()
}

/// Full retained ticket row plus the same computed owner/order facts as the
/// TypeScript detail read. JSON is returned verbatim so column additions are
/// retained without a second hand-written projection.
pub async fn read_ticket_detail(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
) -> Result<Option<Value>, Error> {
    require_serializable(c).await?;
    let permission = read_predicate("$5", "$6", "$7");
    let sql = format!(
        "SELECT ((to_jsonb(t) - 'sla_clock_json') || jsonb_build_object(
             'sla_clock_json',t.sla_clock_json::text,
             'order_number',o.number,
             'customer_name',p.name,
             'owner_name',(SELECT legal_name FROM hr_people WHERE company_id=t.company_id AND user_id=t.owner_id AND merged_into_id IS NULL LIMIT 1),
             'owner_eligible',CASE WHEN {eligible} THEN 1 ELSE 0 END,
             'reviewer_count',{reviewers}
         ))::text
         FROM support_tickets t
         LEFT JOIN commerce_orders o ON o.id=t.order_id AND o.company_id=t.company_id
         LEFT JOIN finance_parties p ON p.id=t.customer_id AND p.company_id=t.company_id
         WHERE t.id=$1 AND t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
           AND {permission}",
        eligible = recipient_eligibility(),
        reviewers = reviewer_count(),
    );
    let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.assignment_id)
        .bind(&scope.user_id)
        .bind(&scope.role)
        .fetch_optional(&mut *c)
        .await?;
    let Some(raw) = raw else {
        return Ok(None);
    };
    serde_json::from_str(&raw).map(Some).map_err(|_| limited())
}

/// Active incident links visible from a retained ticket detail.
pub async fn read_ticket_incidents(
    c: &mut PgConnection,
    id: &str,
) -> Result<Vec<Value>, Error> {
    let raw: String = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(jsonb_build_object('id',i.id,'title',i.title,'status',i.status) ORDER BY i.updated_at DESC),'[]'::jsonb)::text
         FROM support_incident_tickets l JOIN support_incidents i ON i.id=l.incident_id
         WHERE l.ticket_id=$1 AND l.active",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    serde_json::from_str(&raw).map_err(|_| limited())
}

/// Immutable ticket event history, newest first.
pub async fn read_ticket_history(c: &mut PgConnection, id: &str) -> Result<Vec<Value>, Error> {
    let raw: String = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(to_jsonb(e) ORDER BY e.version DESC),'[]'::jsonb)::text
         FROM support_ticket_events e WHERE e.ticket_id=$1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    serde_json::from_str(&raw).map_err(|_| limited())
}

/// Currently eligible ticket recipients. The caller already checked purchase
/// settlement authority before exposing this list.
pub async fn read_ticket_recipients(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
) -> Result<Vec<SupportRecipient>, Error> {
    let eligible = recipient_eligibility().replace("t.owner_id", "m.user_id");
    let sql = format!(
        "SELECT DISTINCT m.user_id id,p.legal_name name
         FROM support_tickets t
         JOIN assignments m ON m.company_id=t.company_id
         JOIN hr_people p ON p.company_id=t.company_id AND p.user_id=m.user_id
         WHERE t.id=$1 AND t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
           AND {eligible}
         ORDER BY p.legal_name"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportRecipient {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
            })
        })
        .collect()
}

/// Currently eligible recipients for an order-backed ticket create.
pub async fn read_order_recipients(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    order_id: &str,
) -> Result<Vec<SupportRecipient>, Error> {
    let eligible = recipient_eligibility();
    let sql = format!(
        "SELECT DISTINCT t.owner_id id,p.legal_name name
         FROM (SELECT o.company_id,o.branch_id,o.department_id,a.user_id owner_id
               FROM commerce_orders o JOIN assignments a ON a.company_id=o.company_id
               WHERE o.id=$1) t
         JOIN hr_people p ON p.company_id=t.company_id AND p.user_id=t.owner_id
         WHERE t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
           AND {eligible}
         ORDER BY p.legal_name"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(order_id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportRecipient {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
            })
        })
        .collect()
}

/// Approved SLA policies offered by ticket detail.
pub async fn read_sla_policies(
    c: &mut PgConnection,
    company: &CompanyId,
) -> Result<Vec<SupportSlaPolicyChoice>, Error> {
    let rows = sqlx::query(
        "SELECT id,name,version FROM support_sla_policies WHERE company_id=$1 AND status='approved' ORDER BY name",
    )
    .bind(company.as_str())
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportSlaPolicyChoice {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                version: row.try_get("version")?,
            })
        })
        .collect()
}

/// Active customer contact notes used by Support managers on order-backed tickets.
pub async fn read_customer_contact_notes(
    c: &mut PgConnection,
    company: &CompanyId,
    order_id: &str,
) -> Result<Vec<Value>, Error> {
    let raw: String = sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'version',version,'channel',channel,'occurred_at',occurred_at,'body',body) ORDER BY occurred_at DESC),'[]'::jsonb)::text
         FROM customer_contact_notes WHERE order_id=$1 AND company_id=$2 AND status='active'",
    )
    .bind(order_id)
    .bind(company.as_str())
    .fetch_one(&mut *c)
    .await?;
    serde_json::from_str(&raw).map_err(|_| limited())
}

/// Order/quote sources offered by the ticket workspace create form.
pub async fn read_order_sources(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<SupportOrderSource>, Error> {
    let rows = sqlx::query(
        "SELECT t.id,t.number,t.version,p.name customer_name
         FROM commerce_orders t JOIN finance_parties p ON p.id=t.party_id
         WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) AND ($3::text IS NULL OR t.department_id=$3)
           AND t.kind IN ('sales','quote') AND p.kind='customer'
         ORDER BY t.updated_at DESC LIMIT 200",
    )
    .bind(scope.company_id.as_str())
    .bind(scope.branch_id.as_deref())
    .bind(scope.department_id.as_deref())
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportOrderSource {
                id: row.try_get("id")?,
                number: row.try_get("number")?,
                version: row.try_get("version")?,
                customer_name: row.try_get("customer_name")?,
            })
        })
        .collect()
}

/// Exact `supportIncidentReadPredicate`: support.read on the selected Company
/// assignment within the incident branch/department.
fn incident_read_predicate(assignment: &str, user: &str, role: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id={assignment} AND g.user_id={user} AND g.role={role} AND g.company_id=t.company_id
  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id))"
    )
}

/// Exact incident `reviewers` fact: an independent eligible manager.
fn incident_reviewer() -> String {
    format!(
        "m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by
 AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))
 AND {}",
        recipient_eligibility().replace("t.owner_id", "m.user_id")
    )
}

/// The retained TypeScript policy reviewer inlines the Company recipient
/// eligibility after substituting the policy/manager aliases. Keep the same
/// textual substitution so the `p` shadowing inside the eligibility subquery
/// stays identical.
fn policy_recipient() -> String {
    recipient_eligibility()
        .replace("t.company_id", "p.company_id")
        .replace("t.owner_id", "m.user_id")
        .replace("t.branch_id", "NULL::text")
        .replace("t.department_id", "NULL::text")
}

fn policy_reviewer() -> String {
    format!(
        "m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND {}",
        policy_recipient()
    )
}

/// Exact session reviewer predicate (`t` is the linked support ticket).
fn session_reviewer(user: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments m JOIN hr_people p ON p.user_id=m.user_id AND p.company_id=m.company_id JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE m.company_id=t.company_id AND m.user_id={user} AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(m.user_id,m.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"
    )
}

fn session_target_eligible() -> String {
    recipient_eligibility().replace("t.owner_id", "s.requested_for")
}

fn json_rows(rows: Vec<String>) -> Result<Vec<Value>, Error> {
    rows.into_iter()
        .map(|raw| serde_json::from_str(&raw).map_err(|_| limited()))
        .collect()
}

/// Bounded incident workspace in the selected Company/branch/department scope.
pub async fn read_incident_workspace(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<Value>, Error> {
    require_serializable(c).await?;
    let permission = incident_read_predicate("$4", "$5", "$6");
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM support_incidents t
         WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) AND ($3::text IS NULL OR t.department_id=$3)
           AND {permission}
         ORDER BY t.updated_at DESC,t.id LIMIT 200"
    );
    let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.assignment_id)
        .bind(&scope.user_id)
        .bind(&scope.role)
        .fetch_all(&mut *c)
        .await?;
    json_rows(rows)
}

/// Sales-order tickets offered by the incident create form.
pub async fn read_incident_workspace_tickets(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<Value>, Error> {
    let sql = "SELECT to_jsonb(t)::text FROM (
                 SELECT t.id,t.title,t.version,t.status FROM support_tickets t
                 WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) AND ($3::text IS NULL OR t.department_id=$3)
                   AND t.source_kind='sales_order'
                 ORDER BY t.updated_at DESC,t.id LIMIT 200
               ) t";
    let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_all(&mut *c)
        .await?;
    json_rows(rows)
}

/// Full incident row plus the exact owner/reviewer eligibility facts.
pub async fn read_incident_detail(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
) -> Result<Option<Value>, Error> {
    require_serializable(c).await?;
    let reviewer = incident_reviewer();
    let permission = incident_read_predicate("$6", "$7", "$8");
    let sql = format!(
        "SELECT (to_jsonb(t) || jsonb_build_object(
             'owner_eligible',CASE WHEN {eligible} THEN 1 ELSE 0 END,
             'reviewer_eligible',CASE WHEN EXISTS(SELECT 1 FROM assignments m WHERE {reviewer} AND m.user_id=$5) THEN 1 ELSE 0 END,
             'reviewer_count',(SELECT COUNT(DISTINCT m.user_id) FROM assignments m WHERE {reviewer})
         ))::text
         FROM support_incidents t
         WHERE t.id=$1 AND t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
           AND {permission}",
        eligible = recipient_eligibility(),
    );
    let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.user_id)
        .bind(&scope.assignment_id)
        .bind(&scope.user_id)
        .bind(&scope.role)
        .fetch_optional(&mut *c)
        .await?;
    raw.map(|raw| serde_json::from_str(&raw).map_err(|_| limited()))
        .transpose()
}

/// Active tickets linked to the retained incident.
pub async fn read_incident_links(c: &mut PgConnection, id: &str) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(t)::text FROM (
           SELECT t.id,t.title,t.status,t.version,l.linked_version
           FROM support_incident_tickets l JOIN support_tickets t ON t.id=l.ticket_id
           WHERE l.incident_id=$1 AND l.active
           ORDER BY l.linked_at,t.id
         ) t",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

/// Sales-order tickets in the incident branch/department that are not linked.
pub async fn read_incident_candidates(
    c: &mut PgConnection,
    company: &CompanyId,
    branch: Option<&str>,
    department: Option<&str>,
    id: &str,
) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(t)::text FROM (
           SELECT id,title,version FROM support_tickets
           WHERE company_id=$1 AND branch_id=$2 AND department_id IS NOT DISTINCT FROM $3::text
             AND source_kind='sales_order'
             AND id NOT IN(SELECT ticket_id FROM support_incident_tickets WHERE incident_id=$4 AND active)
           ORDER BY updated_at DESC LIMIT 200
         ) t",
    )
    .bind(company.as_str())
    .bind(branch)
    .bind(department)
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

/// Immutable incident history, newest first.
pub async fn read_incident_history(c: &mut PgConnection, id: &str) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(e)::text FROM support_incident_events e
         WHERE e.incident_id=$1 ORDER BY e.version DESC",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportSlaPolicyRecord {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub status: String,
    pub created_by: String,
    pub policy_json: String,
    pub actor_eligible: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportSlaTicketRecord {
    pub id: String,
    pub title: String,
    pub status: String,
    pub owner_id: Option<String>,
    pub sla_policy_id: Option<String>,
    pub sla_policy_version: Option<i64>,
    pub sla_clock_json: String,
}

/// Company SLA policies with the exact independent reviewer fact.
pub async fn read_sla_policy_records(
    c: &mut PgConnection,
    company: &CompanyId,
    user: &str,
) -> Result<Vec<SupportSlaPolicyRecord>, Error> {
    require_serializable(c).await?;
    let reviewer = policy_reviewer();
    let sql = format!(
        "SELECT p.id,p.name,p.version,p.status,p.created_by,p.policy_json::text policy_json,
                CASE WHEN EXISTS(SELECT 1 FROM assignments m WHERE {reviewer} AND m.user_id=$2) THEN 1::bigint ELSE 0::bigint END actor_eligible
         FROM support_sla_policies p
         WHERE p.company_id=$1
         ORDER BY p.created_at DESC,p.id"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company.as_str())
        .bind(user)
        .fetch_all(&mut *c)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportSlaPolicyRecord {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                version: row.try_get("version")?,
                status: row.try_get("status")?,
                created_by: row.try_get("created_by")?,
                policy_json: row.try_get("policy_json")?,
                actor_eligible: row.try_get("actor_eligible")?,
            })
        })
        .collect()
}

/// Active tickets carrying an SLA clock in the selected scope.
pub async fn read_sla_tickets(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<SupportSlaTicketRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,title,status,owner_id,sla_policy_id,sla_policy_version,sla_clock_json::text sla_clock_json
         FROM support_tickets
         WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) AND ($3::text IS NULL OR department_id=$3)
           AND sla_clock_json IS NOT NULL AND status NOT IN ('closed','cancelled')
         ORDER BY updated_at DESC,id",
    )
    .bind(scope.company_id.as_str())
    .bind(scope.branch_id.as_deref())
    .bind(scope.department_id.as_deref())
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(SupportSlaTicketRecord {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                status: row.try_get("status")?,
                owner_id: row.try_get("owner_id")?,
                sla_policy_id: row.try_get("sla_policy_id")?,
                sla_policy_version: row.try_get("sla_policy_version")?,
                sla_clock_json: row.try_get("sla_clock_json")?,
            })
        })
        .collect()
}

/// SLA breach alerts in the selected scope with the exact acknowledgement facts.
pub async fn read_sla_alerts(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<Value>, Error> {
    let recipient = format!(
        "m.company_id=t.company_id AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
 AND iam_role_allows(m.role,m.company_id,'support.manage')
 AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))
 AND {}",
        recipient_eligibility().replace("t.owner_id", "m.user_id")
    );
    let sql = format!(
        "SELECT (to_jsonb(s) || jsonb_build_object(
             'title',t.title,
             'company_id',t.company_id,
             'branch_id',t.branch_id,
             'department_id',t.department_id,
             'can_ack',CASE WHEN EXISTS(SELECT 1 FROM assignments m WHERE {recipient} AND m.user_id=$1) THEN 1 ELSE 0 END,
             'recipients',(SELECT COUNT(DISTINCT m.user_id) FROM assignments m WHERE {recipient})
         ))::text
         FROM support_sla_alerts s JOIN support_tickets t ON t.id=s.ticket_id
         WHERE t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
         ORDER BY s.breached_at,s.id"
    );
    let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(&scope.user_id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_all(&mut *c)
        .await?;
    json_rows(rows)
}

/// Session rows visible to the actor as requester, subject or independent
/// reviewer. The linked ticket carries the selected scope, exactly as before.
pub async fn read_session_workspace(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<Value>, Error> {
    require_serializable(c).await?;
    let reviewer_select = session_reviewer("$1");
    let reviewer_where = session_reviewer("$7");
    let target = session_target_eligible();
    let sql = format!(
        "SELECT to_jsonb(s)::text FROM (
           SELECT s.*,t.title,o.number order_number,p.name customer_name,
             (SELECT legal_name FROM hr_people WHERE company_id=s.company_id AND user_id=s.requested_for AND merged_into_id IS NULL LIMIT 1) requested_for_name,
             CASE WHEN {reviewer_select} THEN 1 ELSE 0 END can_review,
             CASE WHEN {target} THEN 1 ELSE 0 END target_eligible
           FROM support_sessions s
           JOIN support_tickets t ON t.id=s.ticket_id
           JOIN commerce_orders o ON o.id=t.order_id
           JOIN finance_parties p ON p.id=t.customer_id
           WHERE t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
             AND (s.created_by=$5 OR s.requested_for=$6 OR {reviewer_where})
           ORDER BY s.updated_at DESC,s.id
         ) s"
    );
    let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(&scope.user_id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.user_id)
        .bind(&scope.user_id)
        .bind(&scope.user_id)
        .fetch_all(&mut *c)
        .await?;
    json_rows(rows)
}

/// Map one [`read_session_workspace`] JSON row to its typed snapshot.
///
/// Parity with the former composition mapping (`work_probe`
/// `support_session_rows`), retained verbatim: `approved`/`rejected`/
/// `revoked` map exactly and every other status — `pending`, unknown,
/// missing or non-string — falls back to [`SessionStatus::Pending`];
/// missing/non-string text defaults to `""` (optionals to `None`) and
/// missing/non-integer numbers to `0`. The status fallback is deliberately
/// preserved in this refactor, not tightened to the work-port parser's
/// fail-closed error: stored statuses are CHECK-restricted to the four
/// known values, and tightening would change the probe's behavior. This
/// note is the documented fallback contract for the composition swap.
fn session_snapshot_from_workspace_row(row: &Value) -> SessionSnapshot {
    let text = |key: &str| {
        row.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let opt_text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
    let num = |key: &str| row.get(key).and_then(Value::as_i64).unwrap_or_default();
    let status = match text("status").as_str() {
        "approved" => SessionStatus::Approved,
        "rejected" => SessionStatus::Rejected,
        "revoked" => SessionStatus::Revoked,
        _ => SessionStatus::Pending,
    };
    SessionSnapshot {
        id: text("id"),
        company_id: text("company_id"),
        branch_id: opt_text("branch_id"),
        department_id: opt_text("department_id"),
        ticket_id: text("ticket_id"),
        ticket_version: num("ticket_version"),
        requested_for: text("requested_for"),
        status,
        created_by: text("created_by"),
        reviewed_by: opt_text("reviewed_by"),
        expires_at: num("expires_at"),
        version: num("version"),
    }
}

/// Typed form of [`read_session_workspace`]: the identical statement,
/// binds and SERIALIZABLE gate on the caller's connection, with each row
/// mapped owner-side by [`session_snapshot_from_workspace_row`] (see its
/// fallback-parity notes). The JSON read stays unchanged for its other
/// callers.
pub async fn read_session_workspace_typed(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<SessionSnapshot>, Error> {
    let rows = read_session_workspace(c, scope).await?;
    Ok(rows
        .iter()
        .map(session_snapshot_from_workspace_row)
        .collect())
}

/// Active assigned sales-order tickets offered by the session request form.
pub async fn read_session_tickets(
    c: &mut PgConnection,
    scope: &SupportReadScope,
) -> Result<Vec<Value>, Error> {
    let eligible = recipient_eligibility();
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM (
           SELECT t.id,t.title,t.version FROM support_tickets t
           WHERE t.company_id=$1 AND ($2::text IS NULL OR t.branch_id=$2) AND ($3::text IS NULL OR t.department_id=$3)
             AND t.source_kind='sales_order' AND t.owner_id=$4
             AND t.status IN ('open','in_progress','waiting_customer') AND {eligible}
           ORDER BY t.updated_at DESC
         ) t"
    );
    let rows = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.user_id)
        .fetch_all(&mut *c)
        .await?;
    json_rows(rows)
}

pub async fn read_session_capabilities(c: &mut PgConnection, id: &str) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(c)::text FROM support_capabilities c WHERE c.session_id=$1 ORDER BY c.code",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

pub async fn read_session_history(c: &mut PgConnection, id: &str) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(e)::text FROM support_session_events e WHERE e.session_id=$1 ORDER BY e.version",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

pub async fn read_session_capability_history(
    c: &mut PgConnection,
    id: &str,
) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(e)::text FROM support_capability_events e
         JOIN support_capabilities c ON c.id=e.capability_id
         WHERE c.session_id=$1 ORDER BY e.created_at,e.id",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

/// Capability-gated customer order context for an approved temporary session.
pub async fn read_session_context(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
    now: i64,
) -> Result<Option<Value>, Error> {
    let target = session_target_eligible();
    let sql = format!(
        "SELECT to_jsonb(x)::text FROM (
           SELECT s.id session_id,s.expires_at,t.id ticket_id,t.title,t.status ticket_status,
             o.id order_id,o.number order_number,o.kind order_kind,o.state order_state,o.due_date,o.currency currency_code
           FROM support_sessions s
           JOIN support_tickets t ON t.id=s.ticket_id
           JOIN commerce_orders o ON o.id=t.order_id
           WHERE s.id=$1 AND s.requested_for=$2 AND s.status='approved' AND s.expires_at>$3
             AND t.status IN ('open','in_progress','waiting_customer')
             AND t.company_id=$4 AND ($5::text IS NULL OR t.branch_id=$5) AND ($6::text IS NULL OR t.department_id=$6)
             AND {target}
             AND EXISTS(SELECT 1 FROM support_capabilities c WHERE c.session_id=s.id AND c.code='customer_order_context' AND c.status='active')
         ) x"
    );
    let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&scope.user_id)
        .bind(now)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_optional(&mut *c)
        .await?;
    raw.map(|raw| serde_json::from_str(&raw).map_err(|_| limited()))
        .transpose()
}

/// Metadata-only evidence offered by the `ticket_evidence_metadata` capability.
pub async fn read_session_context_evidence(
    c: &mut PgConnection,
    ticket_id: &str,
    session_id: &str,
) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(a)::text FROM (
           SELECT a.id,a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.created_at
           FROM attachments a
           WHERE a.owner_type='support_ticket' AND a.owner_id=$1 AND a.revoked_at IS NULL AND a.source_state='available'
             AND EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
                        WHERE l.attachment_id=a.id AND l.state='bound' AND s.company_id=a.company_id
                          AND s.target_type='support_ticket' AND s.target_id=a.owner_id)
             AND EXISTS(SELECT 1 FROM support_capabilities WHERE session_id=$2 AND code='ticket_evidence_metadata' AND status='active')
           ORDER BY a.created_at,a.id
         ) a",
    )
    .bind(ticket_id)
    .bind(session_id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

/// Readable ticket facts used by the evidence readback. The caller still
/// applies the typed source-link visibility rule.
pub async fn read_evidence_ticket(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
) -> Result<Option<Value>, Error> {
    let permission = read_predicate("$5", "$6", "$7");
    let sql = format!(
        "SELECT (to_jsonb(t) || jsonb_build_object(
             'owner_eligible',CASE WHEN {eligible} THEN 1 ELSE 0 END
         ))::text
         FROM support_tickets t
         WHERE t.id=$1 AND t.company_id=$2 AND ($3::text IS NULL OR t.branch_id=$3) AND ($4::text IS NULL OR t.department_id=$4)
           AND {permission}",
        eligible = recipient_eligibility(),
    );
    let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(scope.company_id.as_str())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(&scope.assignment_id)
        .bind(&scope.user_id)
        .bind(&scope.role)
        .fetch_optional(&mut *c)
        .await?;
    raw.map(|raw| serde_json::from_str(&raw).map_err(|_| limited()))
        .transpose()
}

/// Exact ticket recipient eligibility bound to the requesting user.
pub async fn read_ticket_actor_eligible(
    c: &mut PgConnection,
    id: &str,
    user: &str,
) -> Result<bool, Error> {
    let eligible = recipient_eligibility().replace("t.owner_id", "$2::text");
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=$1 AND {eligible})"
    );
    let value: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(user)
        .fetch_one(&mut *c)
        .await?;
    Ok(value)
}

/// Bound Support evidence metadata owned by the ticket, including revoked and
/// legally held rows exactly as the retained TypeScript reader returns them.
pub async fn read_evidence_items(
    c: &mut PgConnection,
    ticket_id: &str,
) -> Result<Vec<Value>, Error> {
    let rows = sqlx::query_scalar(
        "SELECT to_jsonb(a)::text FROM (
           SELECT a.id,a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.created_at,a.created_by,a.revoked_at,a.legal_hold
           FROM attachments a
           WHERE a.owner_type='support_ticket' AND a.owner_id=$1 AND (a.company_id IS NULL OR EXISTS(
             SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
             WHERE l.attachment_id=a.id AND l.state='bound' AND s.company_id=a.company_id
               AND s.target_type='support_ticket' AND s.target_id=a.owner_id))
           ORDER BY a.created_at,a.id
         ) a",
    )
    .bind(ticket_id)
    .fetch_all(&mut *c)
    .await?;
    json_rows(rows)
}

/// Typed Support-ticket facts for one Files attachment-content read.
/// `owner_eligible` and `reviewer_count` are the retained detail-read facts;
/// `actor_eligible` is the evidence-change eligibility witness for the
/// requesting user (`SUPPORT_RD_EVIDENCE_ELIGIBILITY` equivalent) and is
/// informational on a read. `source` is the typed linked source when the
/// stored JSON parses as one; `source_record_json` is retained verbatim so
/// the caller can still apply the Records owner visibility rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketAttachmentReadFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub status: String,
    pub source_kind: String,
    pub owner_id: Option<String>,
    pub version: i64,
    pub owner_eligible: bool,
    pub reviewer_count: i64,
    pub actor_eligible: bool,
    pub source: Option<SupportSourceReference>,
    pub source_record_json: Option<String>,
}

fn facts_from_row(row: &Value) -> Result<SupportTicketAttachmentReadFacts, Error> {
    let text = |key: &str| row[key].as_str().map(str::to_owned).ok_or_else(limited);
    let opt = |key: &str| match &row[key] {
        Value::Null => Ok(None),
        Value::String(value) => Ok(Some(value.clone())),
        _ => Err(limited()),
    };
    let num = |key: &str| row[key].as_i64().ok_or_else(limited);
    let source_record_json = opt("source_record_json")?;
    let source = source_record_json
        .as_deref()
        .filter(|raw| !raw.is_empty())
        .and_then(parse_source_link);
    Ok(SupportTicketAttachmentReadFacts {
        id: text("id")?,
        company_id: text("company_id")?,
        branch_id: opt("branch_id")?,
        department_id: opt("department_id")?,
        status: text("status")?,
        source_kind: text("source_kind")?,
        owner_id: opt("owner_id")?,
        version: num("version")?,
        owner_eligible: num("owner_eligible")? > 0,
        reviewer_count: num("reviewer_count")?,
        actor_eligible: false,
        source,
        source_record_json,
    })
}

/// Purpose rule for a Support-ticket attachment *read*, mirroring the
/// TypeScript Files policy: the purpose must be registered for
/// `support_ticket`, and `internal_evidence` is limited to a Support manager
/// or the current eligible assigned owner. The customer-shareable manager
/// restriction and the evidence version/status guard are write-only and do
/// not apply here; ticket visibility itself is the SQL read predicate.
pub fn authorize_support_ticket_attachment_purpose(
    scope: &SupportReadScope,
    facts: &SupportTicketAttachmentReadFacts,
    purpose: &str,
) -> Result<(), BusinessError> {
    if !crate::domain::support_attachment::valid_purpose(purpose) {
        return Err(BusinessError::invalid(
            "ATTACHMENT_POLICY_UNKNOWN",
            "This file purpose is not registered for the selected record and context.",
        ));
    }
    let assigned = scope.support_work
        && facts.owner_id.as_deref() == Some(scope.user_id.as_str())
        && facts.owner_eligible;
    if purpose == "internal_evidence" && !scope.support_manage && !assigned {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Internal evidence is limited to the current assigned Support colleague and Support managers.",
        ));
    }
    Ok(())
}

/// Authorize one Support-ticket attachment read on the caller's connection
/// and return the exact typed ticket facts. Visibility reuses the retained
/// detail read (selected Company/branch/department scope plus the assignment
/// read predicate), so the caller connection must be SERIALIZABLE like that
/// read. Linked-source authority stays with the caller: inspect
/// `facts.source` / `facts.source_record_json` on this same connection.
/// Failures: unregistered purpose is invalid; a reader with neither
/// `support.read` nor `records.read`, or an invisible ticket without
/// `support.read`, fails Forbidden `SUPPORT_TICKET_NOT_FOUND`; an invisible
/// ticket with `support.read` fails NotFound `SUPPORT_TICKET_NOT_FOUND`.
pub async fn authorize_support_ticket_attachment_read(
    c: &mut PgConnection,
    scope: &SupportReadScope,
    id: &str,
    purpose: &str,
) -> Result<SupportTicketAttachmentReadFacts, Error> {
    if !crate::domain::support_attachment::valid_purpose(purpose) {
        return Err(BusinessError::invalid(
            "ATTACHMENT_POLICY_UNKNOWN",
            "This file purpose is not registered for the selected record and context.",
        )
        .into());
    }
    if !scope.support_read && !scope.records_read {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "SUPPORT_TICKET_NOT_FOUND",
            "Ticket not found in this scope.",
        )
        .into());
    }
    let Some(row) = read_ticket_detail(c, scope, id).await? else {
        return Err(BusinessError::new(
            if scope.support_read {
                FailureKind::NotFound
            } else {
                FailureKind::Forbidden
            },
            "SUPPORT_TICKET_NOT_FOUND",
            "Ticket not found in this scope.",
        )
        .into());
    };
    let mut facts = facts_from_row(&row)?;
    authorize_support_ticket_attachment_purpose(scope, &facts, purpose)?;
    facts.actor_eligible = read_ticket_actor_eligible(c, id, &scope.user_id).await?;
    Ok(facts)
}

#[cfg(test)]
mod tests {
    use super::{
        SupportReadScope, SupportSourceReference, SupportTicketAttachmentReadFacts,
        SupportTicketWorkspaceRow, authorize_support_ticket_attachment_purpose, parse_source_link,
        session_snapshot_from_workspace_row, ticket_workspace_sql,
    };
    use crate::domain::session::{SessionSnapshot, SessionStatus};
    use erpx_platform_shared_server::public::{CompanyId, FailureKind};
    use serde_json::{json, Value};

    #[test]
    fn source_links_require_a_bounded_typed_reference() {
        assert_eq!(
            parse_source_link(r#"{"kind":"asset","id":"asset-1","version":3}"#),
            Some(SupportSourceReference {
                kind: "asset".into(),
                id: "asset-1".into(),
                version: 3,
            })
        );
        // Kind admission is the caller's; parsing stays kind-agnostic.
        assert_eq!(
            parse_source_link(r#"{"kind":"staff_task","id":"task-1","version":2}"#),
            Some(SupportSourceReference {
                kind: "staff_task".into(),
                id: "task-1".into(),
                version: 2,
            })
        );
        assert_eq!(parse_source_link("{}"), None);
        assert_eq!(parse_source_link(r#"{"kind":"asset","id":"","version":1}"#), None);
        assert_eq!(parse_source_link(r#"{"kind":"asset","id":"a","version":0}"#), None);
        assert_eq!(parse_source_link("not-json"), None);
    }

    fn scope() -> SupportReadScope {
        SupportReadScope {
            company_id: CompanyId::new("company".to_owned()).expect("company"),
            branch_id: Some("branch".into()),
            department_id: None,
            user_id: "agent".into(),
            assignment_id: "assignment-1".into(),
            role: "support".into(),
            support_read: true,
            records_read: false,
            support_create: false,
            support_work: true,
            support_manage: false,
            commerce_read: false,
        }
    }
    fn facts() -> SupportTicketAttachmentReadFacts {
        SupportTicketAttachmentReadFacts {
            id: "ticket-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            status: "open".into(),
            source_kind: "manual".into(),
            owner_id: Some("agent".into()),
            version: 3,
            owner_eligible: true,
            reviewer_count: 2,
            actor_eligible: true,
            source: None,
            source_record_json: None,
        }
    }

    #[test]
    fn internal_evidence_read_requires_manager_or_eligible_assigned_owner() {
        let scope = scope();
        assert_eq!(
            authorize_support_ticket_attachment_purpose(&scope, &facts(), "internal_evidence"),
            Ok(())
        );
        let mut manager = scope.clone();
        manager.support_manage = true;
        manager.user_id = "manager".into();
        assert_eq!(
            authorize_support_ticket_attachment_purpose(&manager, &facts(), "internal_evidence"),
            Ok(())
        );
        let mut other = scope.clone();
        other.user_id = "other".into();
        let denied = authorize_support_ticket_attachment_purpose(&other, &facts(), "internal_evidence")
            .unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "ATTACHMENT_FORBIDDEN");
        let mut stale = facts();
        stale.owner_eligible = false;
        assert_eq!(
            authorize_support_ticket_attachment_purpose(&scope, &stale, "internal_evidence")
                .unwrap_err()
                .code,
            "ATTACHMENT_FORBIDDEN"
        );
        let mut not_working = scope;
        not_working.support_work = false;
        assert_eq!(
            authorize_support_ticket_attachment_purpose(&not_working, &facts(), "internal_evidence")
                .unwrap_err()
                .code,
            "ATTACHMENT_FORBIDDEN"
        );
    }

    #[test]
    fn non_internal_and_closed_ticket_reads_are_not_write_gated() {
        let mut other = scope();
        other.user_id = "reporter".into();
        other.support_work = false;
        for purpose in ["support_evidence", "customer_shareable"] {
            assert_eq!(
                authorize_support_ticket_attachment_purpose(&other, &facts(), purpose),
                Ok(())
            );
        }
        let mut resolved = facts();
        resolved.status = "resolved".into();
        assert_eq!(
            authorize_support_ticket_attachment_purpose(&other, &resolved, "support_evidence"),
            Ok(())
        );
    }

    #[test]
    fn unregistered_purpose_is_invalid_before_assignment_rules() {
        let error =
            authorize_support_ticket_attachment_purpose(&scope(), &facts(), "unknown_purpose")
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "ATTACHMENT_POLICY_UNKNOWN");
    }

    fn workspace_row(status: Value) -> Value {
        json!({
            "id": "session-1",
            "company_id": "company",
            "branch_id": "branch-1",
            "department_id": null,
            "ticket_id": "ticket-1",
            "ticket_version": 3,
            "requested_for": "agent",
            "status": status,
            "created_by": "manager",
            "reviewed_by": "manager",
            "expires_at": 1234,
            "version": 2,
        })
    }

    #[test]
    fn session_workspace_row_maps_known_statuses_exactly() {
        for (raw, expected) in [
            ("pending", SessionStatus::Pending),
            ("approved", SessionStatus::Approved),
            ("rejected", SessionStatus::Rejected),
            ("revoked", SessionStatus::Revoked),
        ] {
            assert_eq!(
                session_snapshot_from_workspace_row(&workspace_row(json!(raw))).status,
                expected
            );
        }
        assert_eq!(
            session_snapshot_from_workspace_row(&workspace_row(json!("approved"))),
            SessionSnapshot {
                id: "session-1".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                ticket_id: "ticket-1".into(),
                ticket_version: 3,
                requested_for: "agent".into(),
                status: SessionStatus::Approved,
                created_by: "manager".into(),
                reviewed_by: Some("manager".into()),
                expires_at: 1234,
                version: 2,
            }
        );
    }

    #[test]
    fn session_workspace_row_keeps_pending_fallback_and_field_defaults() {
        // Former composition fallback, preserved verbatim: unknown, null,
        // non-string and missing statuses all become Pending.
        for raw in [json!("mystery"), json!(null), json!(7)] {
            assert_eq!(
                session_snapshot_from_workspace_row(&workspace_row(raw)).status,
                SessionStatus::Pending
            );
        }
        let mut missing = workspace_row(json!("approved"));
        missing.as_object_mut().unwrap().remove("status");
        assert_eq!(
            session_snapshot_from_workspace_row(&missing).status,
            SessionStatus::Pending
        );
        // Missing fields default exactly as the composition mapping did:
        // text "", optionals None, numbers 0.
        assert_eq!(
            session_snapshot_from_workspace_row(&json!({})),
            SessionSnapshot {
                id: "".into(),
                company_id: "".into(),
                branch_id: None,
                department_id: None,
                ticket_id: "".into(),
                ticket_version: 0,
                requested_for: "".into(),
                status: SessionStatus::Pending,
                created_by: "".into(),
                reviewed_by: None,
                expires_at: 0,
                version: 0,
            }
        );
        let partial = session_snapshot_from_workspace_row(
            &json!({"id": "s", "status": "revoked", "branch_id": null, "ticket_version": "x", "expires_at": null}),
        );
        assert_eq!(partial.status, SessionStatus::Revoked);
        assert_eq!(partial.branch_id, None);
        assert_eq!(partial.ticket_version, 0);
        assert_eq!(partial.expires_at, 0);
    }

    #[test]
    fn ticket_workspace_sql_returns_the_full_ticket_record() {
        let sql = ticket_workspace_sql("PERMISSION");
        for fragment in [
            "t.issue",
            "t.resolution",
            "o.number order_number",
            "p.name customer_name",
            "owner_name",
            "LEFT JOIN commerce_orders o ON o.id=t.order_id AND o.company_id=t.company_id",
            "LEFT JOIN finance_parties p ON p.id=t.customer_id AND p.company_id=t.company_id",
            "t.company_id=$1",
            "AND PERMISSION",
            "ORDER BY t.updated_at DESC,t.id LIMIT 200",
        ] {
            assert!(sql.contains(fragment), "{fragment}");
        }
    }

    #[test]
    fn source_link_id_bounds_count_unicode_scalars() {
        let wide = format!(
            "{{\"kind\":\"sales_order\",\"id\":\"{}\",\"version\":2}}",
            "😀".repeat(180)
        );
        assert!(parse_source_link(&wide).is_some());
        let wider = format!(
            "{{\"kind\":\"sales_order\",\"id\":\"{}\",\"version\":2}}",
            "😀".repeat(181)
        );
        assert!(parse_source_link(&wider).is_none());
    }

    #[test]
    fn ticket_workspace_row_serializes_every_dioxus_ticket_field() {
        let row = SupportTicketWorkspaceRow {
            id: "ticket-1".into(),
            title: "Printer offline".into(),
            status: "open".into(),
            due_date: None,
            owner_id: Some("agent-1".into()),
            version: 3,
            updated_at: 42,
            source_kind: "sales_order".into(),
            source_record_json: None,
            issue: Some("Printer is offline".into()),
            resolution: None,
            owner_name: Some("Agent One".into()),
            customer_name: Some("Acme".into()),
            order_number: Some("SO-1".into()),
        };
        let value = serde_json::to_value(&row).unwrap();
        for key in [
            "id",
            "title",
            "issue",
            "status",
            "due_date",
            "owner_id",
            "owner_name",
            "customer_name",
            "order_number",
            "resolution",
            "source_kind",
            "version",
        ] {
            assert!(value.get(key).is_some(), "{key}");
        }
        assert_eq!(value["issue"], "Printer is offline");
        assert_eq!(value["owner_name"], "Agent One");
        assert_eq!(value["customer_name"], "Acme");
        assert_eq!(value["order_number"], "SO-1");
    }
}
