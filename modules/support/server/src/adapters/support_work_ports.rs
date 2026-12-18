//! PostgreSQL ticket/incident/session ports for the Work
//! Projection work queues (and the command-path reads they share).
//!
//! Binds `TicketPorts` / `IncidentPorts` / `SessionPorts` on the
//! caller's Holding connection, executing the registered owner
//! plans verbatim (`support_rd_ticket_work`,
//! `support_rd_ticket_by_id`, `support_rd_incident_work`,
//! `support_rd_incident_by_id`, `support_rd_session_by_id`,
//! `support_rd_session_target_eligible` in
//! `native_support_read_sql`, with their documented bind orders)
//! — no plan SQL is retyped here. Reads reuse the existing owner
//! adapters where they already return the needed shape
//! (`read_incident_links`, `read_session_capabilities`).
//!
//! Per-method status:
//! - `authorize`: decided from the actor's already-projected
//!   permission booleans (composition resolves them from the
//!   authorized context; the PG impl re-derives nothing from the
//!   database — the retained `requirePermission` equivalent).
//! - `replay`: faithful through `support_command_receipt`
//!   (`replay_support_receipt` + `support_request_hash`); the
//!   assignment/role hash inputs are carried at construction
//!   because the trait actors do not.
//! - reads (`ticket`, `incident`, `session`, `workspace_rows`,
//!   `link_count`, `target_eligible`, `capability_active`):
//!   implemented on the caller connection as documented per fn.
//! - session `commit_change` / `commit_request`, ticket
//!   `commit_create` / `commit_change`, and incident
//!   `commit_create` / `commit_change`: execute the planned
//!   writes (rows + events + notifications) on the caller
//!   connection, mirroring the composition executors' retained
//!   write shapes verbatim. No `commit_*` in this module fakes a
//!   commit or fails loud any longer, and the Work Projection
//!   `work()` paths never call them.
use crate::adapters::native_support_read_sql::{
    RD_EVIDENCE_ELIGIBILITY, RD_INCIDENT_BY_ID, RD_INCIDENT_WORK, RD_SESSION_BY_ID,
    RD_SESSION_TARGET_ELIGIBLE, RD_TICKET_BY_ID, RD_TICKET_WORK, read_statement,
};
use crate::adapters::support_command_receipt::{
    SupportRequestHash, replay_support_receipt, support_request_hash,
};
use crate::adapters::support_ticket_read::{read_incident_links, read_session_capabilities};
use crate::application::incident::{IncidentPorts, IncidentTicketSnapshot};
use crate::application::session::{SessionPorts, SessionTicketSnapshot};
use crate::application::ticket::TicketPorts;
use crate::domain::incident::{IncidentActor, IncidentSeverity, IncidentSnapshot, IncidentStatus};
use crate::domain::session::{SessionActor, SessionSnapshot, SessionStatus};
use crate::domain::ticket::{SourceKind, TicketActor, TicketSnapshot, TicketStatus};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

type IncidentSourceRow = (String, String, Option<String>, Option<String>, String, i64);

fn unavailable(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Unavailable, code, message).into()
}

/// Renumber a registered plan's `?` placeholders to `$n` in bind order.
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

fn plan_sql(kind: &str, bind_count: usize) -> String {
    let statement = read_statement(kind).expect("support work read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    assert_eq!(statement.bind_count, bind_count, "{kind} expected binds");
    numbered(statement.sql)
}

fn ticket_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_TICKET_NOT_FOUND",
        "Ticket not found in this scope.",
    )
    .into()
}

fn incident_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_INCIDENT_NOT_FOUND",
        "Incident not found in this scope.",
    )
    .into()
}

fn session_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "SUPPORT_SESSION_NOT_FOUND",
        "Support session not found in this scope.",
    )
    .into()
}

fn source_invalid(code: &'static str) -> Error {
    unavailable(code, "The Support work source row is malformed.")
}

fn parse_source_kind(value: &str) -> Result<SourceKind, Error> {
    Ok(match value {
        "general" => SourceKind::General,
        "sales_order" => SourceKind::SalesOrder,
        "pos_sale" => SourceKind::PosSale,
        "pms_record" => SourceKind::PmsRecord,
        "asset" => SourceKind::Asset,
        "field_service" => SourceKind::FieldService,
        _ => return Err(source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID")),
    })
}

fn parse_ticket_status(value: &str) -> Result<TicketStatus, Error> {
    Ok(match value {
        "triage" => TicketStatus::Triage,
        "open" => TicketStatus::Open,
        "in_progress" => TicketStatus::InProgress,
        "waiting_customer" => TicketStatus::WaitingCustomer,
        "resolved" => TicketStatus::Resolved,
        "closed" => TicketStatus::Closed,
        "cancelled" => TicketStatus::Cancelled,
        _ => return Err(source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID")),
    })
}

fn ticket_snapshot(row: &sqlx::postgres::PgRow) -> Result<TicketSnapshot, Error> {
    Ok(TicketSnapshot {
        id: row.try_get("id").map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        company_id: row
            .try_get("company_id")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        branch_id: row
            .try_get("branch_id")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        department_id: row
            .try_get("department_id")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        source_kind: parse_source_kind(
            &row.try_get::<String, _>("source_kind")
                .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        )?,
        status: parse_ticket_status(
            &row.try_get::<String, _>("status")
                .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        )?,
        owner_id: row
            .try_get("owner_id")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        due_date: row
            .try_get("due_date")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        resolved_by: row
            .try_get("resolved_by")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        created_by: row
            .try_get("created_by")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        confirmation_note_id: row
            .try_get("confirmation_note_id")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
        version: row
            .try_get("version")
            .map_err(|_| source_invalid("SUPPORT_TICKET_WORK_SOURCE_INVALID"))?,
    })
}

async fn read_ticket_by_id(
    connection: &mut PgConnection,
    assignment_id: &str,
    role: &str,
    actor: &TicketActor,
    id: &str,
) -> Result<TicketSnapshot, Error> {
    let sql = plan_sql(RD_TICKET_BY_ID, 9);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(assignment_id)
        .bind(&actor.user_id)
        .bind(role)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => ticket_snapshot(&row),
        None => Err(ticket_not_found()),
    }
}

// ---------------------------------------------------------------------------
// Ticket ports
// ---------------------------------------------------------------------------

/// PostgreSQL ticket ports bound to one caller connection, the
/// current assignment/role (predicate binds + receipt hash inputs)
/// and the snapshot clock.
pub struct PgTicketPorts<'c> {
    connection: &'c mut PgConnection,
    assignment_id: String,
    role: String,
    now: i64,
}

impl<'c> PgTicketPorts<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        assignment_id: impl Into<String>,
        role: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            assignment_id: assignment_id.into(),
            role: role.into(),
            now,
        }
    }
}

impl TicketPorts for PgTicketPorts<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize(&mut self, actor: &TicketActor, write: bool) -> Result<(), BusinessError> {
        let allowed = if write {
            actor.permissions.can_write || actor.permissions.can_create
        } else {
            actor.permissions.can_read || actor.permissions.can_work
        };
        if allowed {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "SUPPORT_AUTHORITY_REQUIRED",
                "Current Support authority is required.",
            ))
        }
    }

    async fn replay(
        &mut self,
        actor: &TicketActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let hash = support_request_hash(&SupportRequestHash {
            actor_id: &actor.user_id,
            assignment_id: &self.assignment_id,
            role: &self.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            input,
        });
        replay_support_receipt(
            self.connection,
            key,
            operation,
            &actor.user_id,
            record_id,
            &hash,
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_TICKET_REPLAY_UNAVAILABLE",
                "The ticket command replay is unavailable.",
            ),
        })
    }

    async fn ticket(&mut self, actor: &TicketActor, id: &str) -> Result<TicketSnapshot, BusinessError> {
        read_ticket_by_id(self.connection, &self.assignment_id, &self.role, actor, id)
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_TICKET_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                ),
            })
    }

    async fn commit_create(
        &mut self,
        actor: &TicketActor,
        key: &str,
        plan: &crate::domain::ticket::TicketCreatePlan,
        input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_ticket_create(actor, key, plan, input)
            .await
            .map_err(|error| {
                business(
                    error,
                    "SUPPORT_TICKET_COMMIT_UNAVAILABLE",
                    "The ticket creation write is unavailable.",
                )
            })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": 1,
        }))
    }

    async fn commit_change(
        &mut self,
        actor: &TicketActor,
        key: &str,
        plan: &crate::domain::ticket::TicketChangePlan,
        _input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_ticket_change(actor, key, plan)
            .await
            .map_err(|error| {
                business(
                    error,
                    "SUPPORT_TICKET_COMMIT_UNAVAILABLE",
                    "The ticket change write is unavailable.",
                )
            })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": plan.version,
        }))
    }

    async fn workspace_rows(
        &mut self,
        actor: &TicketActor,
    ) -> Result<Vec<(TicketSnapshot, String)>, BusinessError> {
        let sql = plan_sql(RD_TICKET_WORK, 8);
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(&self.assignment_id)
            .bind(&actor.user_id)
            .bind(&self.role)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_TICKET_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                )
            })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let title: String = row
                .try_get("title")
                .map_err(|_| BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_TICKET_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                ))?;
            let snapshot = ticket_snapshot(row).map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_TICKET_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                ),
            })?;
            out.push((snapshot, title));
        }
        Ok(out)
    }
}

fn ticket_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_TICKET_CHANGED",
        "The Support ticket changed. Reload before retrying.",
    )
    .into()
}

const TICKET_CREATED_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,owner_id,'support_ticket',id,version,'New customer support case: accept and review the issue',updated_at FROM support_tickets WHERE id=$2";
const TICKET_REOPENED_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT $1||m.user_id,t.company_id,m.user_id,'support_ticket',t.id,t.version,'New issue needs Support triage',t.updated_at FROM support_tickets t JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=t.company_id WHERE t.id=$2 AND m.user_id<>t.created_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) ON CONFLICT DO NOTHING";

impl<'c> PgTicketPorts<'c> {
    /// Execute one planned ticket creation on the caller's
    /// connection, mirroring the composition executor's retained
    /// write shapes verbatim (same SQL texts, binds and statement
    /// order): order-backed tickets load their branch/department/
    /// customer facts and recheck owner eligibility after insert
    /// through the registered eligibility plan; general/source
    /// tickets insert at `triage` with the domain plan's source
    /// JSON. Replay dedupe stays the application/ledger layer.
    /// No transaction is opened or committed here.
    async fn apply_ticket_create(
        &mut self,
        actor: &TicketActor,
        key: &str,
        plan: &crate::domain::ticket::TicketCreatePlan,
        input: &Value,
    ) -> Result<(), Error> {
        use crate::domain::ticket::SourceKind;
        let event_id = format!("ticket-event-{key}");
        if plan.source_kind == SourceKind::SalesOrder {
            let source_version = input["sourceVersion"]
                .as_i64()
                .ok_or_else(ticket_changed)?;
            let order: Option<(Option<String>, Option<String>, String)> = sqlx::query_as(
                "SELECT o.branch_id,o.department_id,o.party_id FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id AND p.company_id=o.company_id WHERE o.id=$1 AND o.version=$2 AND o.company_id=$3 AND o.kind IN ('sales','quote') AND p.kind='customer' AND ($4::text IS NULL OR o.branch_id=$4) AND ($5::text IS NULL OR o.department_id=$5)",
            )
            .bind(plan.order_id.as_deref().ok_or_else(ticket_changed)?)
            .bind(source_version)
            .bind(&plan.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some((Some(branch_id), department_id, customer_id)) = order else {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "SUPPORT_ORDER_SOURCE_UNAVAILABLE",
                    "The order source is unavailable in this scope.",
                )
                .into());
            };
            sqlx::query("INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)")
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(&branch_id)
                .bind(&department_id)
                .bind(plan.order_id.as_deref())
                .bind(&customer_id)
                .bind(&plan.title)
                .bind(&plan.issue)
                .bind(plan.owner_id.as_deref())
                .bind(plan.due_date.as_deref())
                .bind(&plan.created_by)
                .bind(plan.created_at)
                .bind(plan.updated_at)
                .execute(&mut *self.connection)
                .await?;
            let owner_id = plan.owner_id.as_deref().ok_or_else(ticket_changed)?;
            let statement = read_statement(RD_EVIDENCE_ELIGIBILITY).ok_or_else(ticket_changed)?;
            if statement.bind_count != 2 {
                return Err(ticket_changed());
            }
            let eligible = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
                .bind(&plan.id)
                .bind(owner_id)
                .fetch_optional(&mut *self.connection)
                .await?
                .is_some();
            if !eligible {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SUPPORT_OWNER_INELIGIBLE",
                    "Choose a currently eligible Support owner.",
                )
                .into());
            }
            sqlx::query("INSERT INTO support_ticket_events(id,ticket_id,version,action,actor_id,reason,owner_id,due_date,status,created_at,evidence_json) SELECT $1,id,version,'create',$2,$3,owner_id,due_date,status,updated_at,$4::jsonb FROM support_tickets WHERE id=$5")
                .bind(&event_id)
                .bind(&plan.created_by)
                .bind(&plan.issue)
                .bind(serde_json::to_string(&serde_json::json!({"kind":"order"})).map_err(|_| ticket_changed())?)
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
            sqlx::query(TICKET_CREATED_NOTIFICATION)
                .bind(format!("ticket-notice-{key}"))
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
            return Ok(());
        }
        sqlx::query("INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,source_kind,created_by,created_at,updated_at,source_record_json) VALUES($1,$2,$3,$4,NULL,NULL,$5,$6,NULL,NULL,'triage',$7,$8,$9,$10,$11)")
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(&plan.branch_id)
            .bind(&plan.department_id)
            .bind(&plan.title)
            .bind(&plan.issue)
            .bind(plan.source_kind.as_str())
            .bind(&plan.created_by)
            .bind(plan.created_at)
            .bind(plan.updated_at)
            .bind(plan.source_record_json.as_deref())
            .execute(&mut *self.connection)
            .await?;
        sqlx::query("INSERT INTO support_ticket_events(id,ticket_id,version,action,actor_id,reason,owner_id,due_date,status,created_at,evidence_json) SELECT $1,id,version,'create',$2,$3,owner_id,due_date,status,updated_at,$4::jsonb FROM support_tickets WHERE id=$5")
            .bind(&event_id)
            .bind(&plan.created_by)
            .bind(&plan.issue)
            .bind(serde_json::to_string(&serde_json::json!({"kind":"report"})).map_err(|_| ticket_changed())?)
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(TICKET_REOPENED_NOTIFICATION)
            .bind(format!("ticket-triage-{key}-"))
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

const TICKET_UPDATED_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,owner_id,'support_ticket',id,version,'Support case updated: review current status and next action',updated_at FROM support_tickets WHERE id=$2 AND owner_id IS NOT NULL";
const TICKET_REVIEWERS_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT $1||m.user_id,t.company_id,m.user_id,'support_ticket',t.id,t.version,'Review proposed issue resolution',t.updated_at FROM support_tickets t JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=t.company_id WHERE t.id=$2 AND m.user_id<>t.owner_id AND m.user_id<>t.resolved_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) ON CONFLICT DO NOTHING";

struct TicketChangeRow {
    snapshot: TicketSnapshot,
    order_id: Option<String>,
    customer_id: Option<String>,
    resolved_at: Option<i64>,
    blocked_reason: Option<String>,
    resolution: Option<String>,
    confirmation_note_version: Option<i64>,
    confirmed_by: Option<String>,
    confirmed_at: Option<i64>,
    confirmation_reason: Option<String>,
    sla_clock_json: Option<String>,
}

impl<'c> PgTicketPorts<'c> {
    /// Load the full change row (composition `load_ticket` shape)
    /// for one planned change on the caller connection.
    async fn load_ticket_change_row(
        &mut self,
        company_id: &str,
        id: &str,
    ) -> Result<TicketChangeRow, Error> {
        let row = sqlx::query(
            "SELECT id,company_id,branch_id,department_id,source_kind,status,owner_id,due_date,resolved_by,created_by,confirmation_note_id,version,order_id,customer_id,resolved_at,blocked_reason,resolution,confirmation_note_version,confirmed_by,confirmed_at,confirmation_reason,sla_clock_json::text,source_record_json FROM support_tickets WHERE id=$1 AND company_id=$2",
        )
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "SUPPORT_TICKET_NOT_FOUND",
                "Ticket not found in this scope.",
            )
            .into());
        };
        Ok(TicketChangeRow {
            snapshot: ticket_snapshot(&row)?,
            order_id: row.try_get("order_id").map_err(|_| ticket_changed())?,
            customer_id: row.try_get("customer_id").map_err(|_| ticket_changed())?,
            resolved_at: row.try_get("resolved_at").map_err(|_| ticket_changed())?,
            blocked_reason: row
                .try_get("blocked_reason")
                .map_err(|_| ticket_changed())?,
            resolution: row.try_get("resolution").map_err(|_| ticket_changed())?,
            confirmation_note_version: row
                .try_get("confirmation_note_version")
                .map_err(|_| ticket_changed())?,
            confirmed_by: row.try_get("confirmed_by").map_err(|_| ticket_changed())?,
            confirmed_at: row.try_get("confirmed_at").map_err(|_| ticket_changed())?,
            confirmation_reason: row
                .try_get("confirmation_reason")
                .map_err(|_| ticket_changed())?,
            sla_clock_json: row
                .try_get("sla_clock_json")
                .map_err(|_| ticket_changed())?,
        })
    }

    /// Execute one planned ticket lifecycle change on the caller
    /// connection, mirroring the composition executor's retained
    /// shapes verbatim and in order: full-row load, SLA clock
    /// advance computation, confirmation-note recheck for
    /// `confirm`, version-CAS ticket UPDATE with the retained
    /// derived fields, edit-report/clock follow-up UPDATEs,
    /// event INSERT (evidence carries the advanced clock when
    /// present), then updated/reviewer notifications. No
    /// transaction is opened or committed here.
    async fn apply_ticket_change(
        &mut self,
        actor: &TicketActor,
        key: &str,
        plan: &crate::domain::ticket::TicketChangePlan,
    ) -> Result<(), Error> {
        use crate::domain::ticket::TicketStatus;
        let row = self
            .load_ticket_change_row(&plan.company_id, &plan.id)
            .await?;
        let snapshot = &row.snapshot;
        let clock_json = match row.sla_clock_json.as_deref() {
            Some(raw) => {
                let clock = crate::domain::sla::parse_clock(raw).map_err(Error::from)?;
                let next = crate::domain::sla::advance_clock(&clock, plan.action, plan.event_at)
                    .map_err(Error::from)?;
                Some(crate::domain::sla::clock_value(&next).map_err(Error::from)?)
            }
            None => None,
        };
        let resetting = matches!(plan.action, "reopen" | "reject-resolution");
        let blocked = if plan.status == TicketStatus::WaitingCustomer {
            if plan.action == "reassign" {
                row.blocked_reason.clone()
            } else {
                Some(plan.reason.clone())
            }
        } else {
            None
        };
        let resolution = if plan.action == "resolve" {
            Some(plan.reason.clone())
        } else if resetting {
            None
        } else {
            row.resolution.clone()
        };
        let resolved_by = if plan.action == "resolve" {
            Some(actor.user_id.clone())
        } else if resetting {
            None
        } else {
            snapshot.resolved_by.clone()
        };
        let resolved_at = if plan.action == "resolve" {
            Some(plan.event_at)
        } else if resetting {
            None
        } else {
            row.resolved_at
        };
        let confirmation_note_id = if plan.action == "confirm" {
            plan.confirmation_note_id.clone()
        } else if plan.action == "reopen" {
            None
        } else {
            snapshot.confirmation_note_id.clone()
        };
        let confirmation_note_version = if plan.action == "confirm" {
            plan.confirmation_note_version
        } else if plan.action == "reopen" {
            None
        } else {
            row.confirmation_note_version
        };
        let confirmed_by = if plan.action == "confirm-general" {
            Some(actor.user_id.clone())
        } else if plan.action == "reopen" {
            None
        } else {
            row.confirmed_by.clone()
        };
        let confirmed_at = if plan.action == "confirm-general" {
            Some(plan.event_at)
        } else if plan.action == "reopen" {
            None
        } else {
            row.confirmed_at
        };
        let confirmation_reason = if plan.action == "confirm-general" {
            Some(plan.reason.clone())
        } else if plan.action == "reopen" {
            None
        } else {
            row.confirmation_reason.clone()
        };
        if plan.action == "confirm" {
            let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM customer_contact_notes WHERE id=$1 AND version=$2 AND order_id=$3 AND company_id=$4 AND customer_id=$5 AND status='active' AND occurred_at>=$6 AND created_at>=$6)")
                .bind(plan.confirmation_note_id.as_deref())
                .bind(plan.confirmation_note_version)
                .bind(row.order_id.as_deref())
                .bind(&plan.company_id)
                .bind(row.customer_id.as_deref())
                .bind(row.resolved_at)
                .fetch_one(&mut *self.connection)
                .await?;
            if !exists {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SUPPORT_CONFIRMATION_NOTE_CHANGED",
                    "The customer confirmation changed. Reload before confirming.",
                )
                .into());
            }
        }
        // CAS binds the version the plan was made against
        // (composition's prepare snapshot), not this load's row.
        let expected = plan.version.checked_sub(1).filter(|v| *v >= 1).ok_or_else(ticket_changed)?;
        let updated = sqlx::query("UPDATE support_tickets SET status=$1,owner_id=$2,due_date=$3,blocked_reason=$4,resolution=$5,resolved_by=$6,resolved_at=$7,confirmation_note_id=$8,confirmation_note_version=$9,confirmed_by=$10,confirmed_at=$11,confirmation_reason=$12,version=version+1,updated_at=$13 WHERE id=$14 AND company_id=$15 AND version=$16")
            .bind(plan.status.as_str())
            .bind(plan.owner_id.as_deref())
            .bind(plan.due_date.as_deref())
            .bind(blocked)
            .bind(resolution)
            .bind(resolved_by)
            .bind(resolved_at)
            .bind(confirmation_note_id)
            .bind(confirmation_note_version)
            .bind(confirmed_by)
            .bind(confirmed_at)
            .bind(confirmation_reason)
            .bind(plan.event_at)
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(expected)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(ticket_changed());
        }
        if plan.action == "edit-report" {
            sqlx::query("UPDATE support_tickets SET title=$1,issue=$2 WHERE id=$3")
                .bind(plan.title.as_deref())
                .bind(plan.issue.as_deref())
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
        }
        if let Some(clock) = clock_json.as_deref() {
            sqlx::query("UPDATE support_tickets SET sla_clock_json=$1::jsonb WHERE id=$2")
                .bind(clock)
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
        }
        let evidence = match clock_json.as_deref() {
            Some(clock) => serde_json::json!({
                "action": plan.action,
                "clock": serde_json::from_str::<serde_json::Value>(clock).map_err(|_| ticket_changed())?,
            }),
            None => serde_json::json!({"action": plan.action}),
        };
        sqlx::query("INSERT INTO support_ticket_events(id,ticket_id,version,action,actor_id,reason,owner_id,due_date,status,created_at,evidence_json) SELECT $1,id,version,$2,$3,$4,owner_id,due_date,status,updated_at,$5::jsonb FROM support_tickets WHERE id=$6")
            .bind(format!("ticket-event-{key}"))
            .bind(plan.action)
            .bind(&actor.user_id)
            .bind(&plan.reason)
            .bind(serde_json::to_string(&evidence).map_err(|_| ticket_changed())?)
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        if plan.action != "cancel" {
            sqlx::query(TICKET_UPDATED_NOTIFICATION)
                .bind(format!("ticket-notice-{key}"))
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
        }
        if plan.action == "resolve" {
            sqlx::query(TICKET_REVIEWERS_NOTIFICATION)
                .bind(format!("ticket-review-{key}-"))
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Incident ports
// ---------------------------------------------------------------------------

fn parse_incident_status(value: &str) -> Result<IncidentStatus, Error> {
    Ok(match value {
        "open" => IncidentStatus::Open,
        "investigating" => IncidentStatus::Investigating,
        "mitigated" => IncidentStatus::Mitigated,
        "closed" => IncidentStatus::Closed,
        "cancelled" => IncidentStatus::Cancelled,
        _ => return Err(source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID")),
    })
}

fn parse_incident_severity(value: &str) -> Result<IncidentSeverity, Error> {
    Ok(match value {
        "critical" => IncidentSeverity::Critical,
        "high" => IncidentSeverity::High,
        "normal" => IncidentSeverity::Normal,
        _ => return Err(source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID")),
    })
}

fn incident_snapshot(row: &sqlx::postgres::PgRow) -> Result<IncidentSnapshot, Error> {
    Ok(IncidentSnapshot {
        id: row.try_get("id").map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        company_id: row
            .try_get("company_id")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        branch_id: row
            .try_get("branch_id")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        department_id: row
            .try_get("department_id")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        status: parse_incident_status(
            &row.try_get::<String, _>("status")
                .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        )?,
        severity: parse_incident_severity(
            &row.try_get::<String, _>("severity")
                .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        )?,
        owner_id: row
            .try_get("owner_id")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        mitigated_by: row
            .try_get("mitigated_by")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        created_by: row
            .try_get("created_by")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
        version: row
            .try_get("version")
            .map_err(|_| source_invalid("SUPPORT_INCIDENT_WORK_SOURCE_INVALID"))?,
    })
}

/// PostgreSQL incident ports; see [`PgTicketPorts`] for the
/// construction contract.
pub struct PgIncidentPorts<'c> {
    connection: &'c mut PgConnection,
    assignment_id: String,
    role: String,
    now: i64,
}

impl<'c> PgIncidentPorts<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        assignment_id: impl Into<String>,
        role: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            assignment_id: assignment_id.into(),
            role: role.into(),
            now,
        }
    }
}

fn business(error: Error, code: &'static str, message: &'static str) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => {
            BusinessError::new(FailureKind::Unavailable, code, message)
        }
    }
}

impl IncidentPorts for PgIncidentPorts<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize(
        &mut self,
        actor: &IncidentActor,
        manage: bool,
    ) -> Result<(), BusinessError> {
        let allowed = if manage {
            actor.permissions.can_manage
        } else {
            actor.permissions.can_read || actor.permissions.can_work
        };
        if allowed {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "SUPPORT_INCIDENT_AUTHORITY_REQUIRED",
                "Current Support incident authority is required.",
            ))
        }
    }

    async fn replay(
        &mut self,
        actor: &IncidentActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let hash = support_request_hash(&SupportRequestHash {
            actor_id: &actor.user_id,
            assignment_id: &self.assignment_id,
            role: &self.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            input,
        });
        replay_support_receipt(
            self.connection,
            key,
            operation,
            &actor.user_id,
            record_id,
            &hash,
        )
        .await
        .map_err(|error| business(error, "SUPPORT_INCIDENT_REPLAY_UNAVAILABLE", "The incident command replay is unavailable."))
    }

    async fn incident(
        &mut self,
        actor: &IncidentActor,
        id: &str,
    ) -> Result<IncidentSnapshot, BusinessError> {
        let sql = plan_sql(RD_INCIDENT_BY_ID, 10);
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&actor.user_id)
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(&self.assignment_id)
            .bind(&actor.user_id)
            .bind(&self.role)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|error| business(error.into(), "SUPPORT_INCIDENT_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?;
        match row {
            Some(row) => incident_snapshot(&row).map_err(|error| {
                business(error, "SUPPORT_INCIDENT_WORK_SOURCE_INVALID", "The Support work source row is malformed.")
            }),
            None => Err(match incident_not_found() {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::NotFound,
                    "SUPPORT_INCIDENT_NOT_FOUND",
                    "Incident not found in this scope.",
                ),
            }),
        }
    }

    async fn ticket(
        &mut self,
        actor: &IncidentActor,
        id: &str,
    ) -> Result<IncidentTicketSnapshot, BusinessError> {
        let ticket_actor = TicketActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: crate::domain::ticket::TicketPermissions {
                can_read: true,
                can_create: false,
                can_write: false,
                can_manage: false,
                can_work: false,
            },
            same_person_ids: Vec::new(),
        };
        let snapshot = read_ticket_by_id(
            self.connection,
            &self.assignment_id,
            &self.role,
            &ticket_actor,
            id,
        )
        .await
        .map_err(|error| business(error, "SUPPORT_TICKET_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?;
        Ok(IncidentTicketSnapshot {
            id: snapshot.id,
            company_id: snapshot.company_id,
            source_kind: snapshot.source_kind.as_str().to_owned(),
            version: snapshot.version,
        })
    }

    async fn link_count(&mut self, _actor: &IncidentActor, id: &str) -> Result<i64, BusinessError> {
        let links = read_incident_links(&mut *self.connection, id)
            .await
            .map_err(|error| business(error, "SUPPORT_INCIDENT_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?;
        Ok(links.len() as i64)
    }

    async fn commit_create(
        &mut self,
        _actor: &IncidentActor,
        key: &str,
        plan: &crate::domain::incident::IncidentCreatePlan,
        _input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_incident_create(key, plan)
            .await
            .map_err(|error| {
                business(
                    error,
                    "SUPPORT_INCIDENT_COMMIT_UNAVAILABLE",
                    "The incident creation write is unavailable.",
                )
            })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": 1,
        }))
    }

    async fn commit_change(
        &mut self,
        actor: &IncidentActor,
        key: &str,
        plan: &crate::domain::incident::IncidentChangePlan,
        _input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_incident_change(actor, key, plan)
            .await
            .map_err(|error| {
                business(
                    error,
                    "SUPPORT_INCIDENT_COMMIT_UNAVAILABLE",
                    "The incident change write is unavailable.",
                )
            })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": plan.version,
        }))
    }

    async fn workspace_rows(
        &mut self,
        actor: &IncidentActor,
    ) -> Result<Vec<(IncidentSnapshot, String)>, BusinessError> {
        let sql = plan_sql(RD_INCIDENT_WORK, 9);
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(&actor.user_id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(&self.assignment_id)
            .bind(&actor.user_id)
            .bind(&self.role)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_INCIDENT_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                )
            })?;
        let mut out = Vec::with_capacity(rows.len());
        for row in &rows {
            let title: String = row.try_get("title").map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "SUPPORT_INCIDENT_WORK_SOURCE_INVALID",
                    "The Support work source row is malformed.",
                )
            })?;
            let snapshot = incident_snapshot(row).map_err(|error| {
                business(error, "SUPPORT_INCIDENT_WORK_SOURCE_INVALID", "The Support work source row is malformed.")
            })?;
            out.push((snapshot, title));
        }
        Ok(out)
    }
}

fn incident_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_INCIDENT_CHANGED",
        "The Support incident changed. Reload before retrying.",
    )
    .into()
}

/// Retained owner-eligibility witness for a freshly inserted
/// incident (composition executor const, verbatim).
const INCIDENT_OWNER_ELIGIBLE: &str = "SELECT EXISTS(SELECT 1 FROM support_incidents t WHERE t.id=$1 AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))))";

/// Retained updated-incident notification (composition executor
/// const, verbatim).
const INCIDENT_UPDATED_NOTIFICATION: &str = "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,owner_id,'support_incident',id,version,'Shared Support incident updated: review current status and next action',updated_at FROM support_incidents WHERE id=$2 AND owner_id IS NOT NULL ON CONFLICT DO NOTHING";

impl<'c> PgIncidentPorts<'c> {
    /// Execute one planned incident creation on the caller's
    /// connection, mirroring the composition executor's retained
    /// write shapes verbatim and in order: source-ticket load
    /// (branch/department/link version), incident INSERT,
    /// owner-eligibility recheck, ticket link INSERT, create
    /// event INSERT, owner notification. No transaction is
    /// opened or committed here.
    async fn apply_incident_create(
        &mut self,
        key: &str,
        plan: &crate::domain::incident::IncidentCreatePlan,
    ) -> Result<(), Error> {
        let source: Option<IncidentSourceRow> =
            sqlx::query_as(
                "SELECT id,company_id,branch_id,department_id,source_kind,version FROM support_tickets WHERE id=$1 AND company_id=$2",
            )
            .bind(&plan.ticket_id)
            .bind(&plan.company_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        let Some((source_id, _company_id, source_branch, source_department, _kind, source_version)) =
            source
        else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "SUPPORT_TICKET_NOT_FOUND",
                "Ticket not found in this scope.",
            )
            .into());
        };
        // Composition's prepare overwrites plan branch/department
        // from the source ticket before apply; mirror that here.
        let branch_id = source_branch
            .as_deref()
            .or(plan.branch_id.as_deref())
            .ok_or_else(incident_changed)?;
        sqlx::query("INSERT INTO support_incidents(id,company_id,branch_id,department_id,title,impact,severity,owner_id,due_date,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)")
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(branch_id)
            .bind(source_department.as_deref().or(plan.department_id.as_deref()))
            .bind(&plan.title)
            .bind(&plan.impact)
            .bind(plan.severity.as_str())
            .bind(&plan.owner_id)
            .bind(&plan.due_date)
            .bind(&plan.created_by)
            .bind(plan.created_at)
            .bind(plan.updated_at)
            .execute(&mut *self.connection)
            .await?;
        let eligible: bool = sqlx::query_scalar(INCIDENT_OWNER_ELIGIBLE)
            .bind(&plan.id)
            .fetch_one(&mut *self.connection)
            .await?;
        if !eligible {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "SUPPORT_INCIDENT_OWNER_INELIGIBLE",
                "Choose a currently eligible incident owner.",
            )
            .into());
        }
        sqlx::query("INSERT INTO support_incident_tickets(incident_id,ticket_id,linked_version,linked_by,linked_at) VALUES($1,$2,$3,$4,$5)")
            .bind(&plan.id)
            .bind(&source_id)
            .bind(source_version)
            .bind(&plan.created_by)
            .bind(plan.created_at)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query("INSERT INTO support_incident_events(id,incident_id,version,action,actor_id,reason,created_at,evidence_json) VALUES($1,$2,1,'create',$3,$4,$5,$6::jsonb)")
            .bind(format!("incident-event-{key}"))
            .bind(&plan.id)
            .bind(&plan.created_by)
            .bind(&plan.impact)
            .bind(plan.created_at)
            .bind(serde_json::to_string(&serde_json::json!({"action":"create","ticketId":source_id,"severity":plan.severity.as_str()})).map_err(|_| incident_changed())?)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(INCIDENT_UPDATED_NOTIFICATION)
            .bind(format!("incident-notice-{key}"))
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

/// Retained independent-reviewer recheck for incident close
/// (composition executor const, verbatim).
const INCIDENT_REVIEWER: &str = "SELECT EXISTS(SELECT 1 FROM support_incidents t JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=t.company_id WHERE t.id=$1 AND m.user_id=$2 AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)))";

impl<'c> PgIncidentPorts<'c> {
    /// Execute one planned incident change on the caller's
    /// connection, mirroring the composition executor's retained
    /// shapes verbatim and in order: close reviewer recheck,
    /// per-action version-CAS UPDATE (CAS binds the plan's
    /// expected version), link/unlink effects with the retained
    /// last-link refusal, event INSERT, owner notification
    /// (suppressed on cancel). No transaction is opened or
    /// committed here.
    async fn apply_incident_change(
        &mut self,
        actor: &IncidentActor,
        key: &str,
        plan: &crate::domain::incident::IncidentChangePlan,
    ) -> Result<(), Error> {
        if plan.action == "close" {
            let reviewer: bool = sqlx::query_scalar(INCIDENT_REVIEWER)
                .bind(&plan.id)
                .bind(&actor.user_id)
                .fetch_one(&mut *self.connection)
                .await?;
            if !reviewer {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "INDEPENDENT_APPROVER_REQUIRED",
                    "Another manager must review the incident mitigation.",
                )
                .into());
            }
        }
        let expected = plan
            .version
            .checked_sub(1)
            .filter(|version| *version >= 1)
            .ok_or_else(incident_changed)?;
        let updated = match plan.action {
            "mitigate" => sqlx::query("UPDATE support_incidents SET status='mitigated',root_cause=$1,mitigation=$2,mitigated_by=$3,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6 AND version=$7")
                .bind(plan.root_cause.as_deref())
                .bind(plan.mitigation.as_deref())
                .bind(plan.mitigated_by.as_deref())
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            "reject" | "reopen" => sqlx::query("UPDATE support_incidents SET status='investigating',mitigated_by=NULL,version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4")
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            "close" => sqlx::query("UPDATE support_incidents SET status='closed',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4")
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            "cancel" => sqlx::query("UPDATE support_incidents SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4")
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            "reassign" => sqlx::query("UPDATE support_incidents SET owner_id=$1,due_date=$2,version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5 AND version=$6")
                .bind(&plan.owner_id)
                .bind(plan.due_date.as_deref())
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            "link" | "unlink" => sqlx::query("UPDATE support_incidents SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4")
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
            _ => sqlx::query("UPDATE support_incidents SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND version=$5")
                .bind(plan.status.as_str())
                .bind(plan.event_at)
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(expected)
                .execute(&mut *self.connection)
                .await?
                .rows_affected(),
        };
        if updated != 1 {
            return Err(incident_changed());
        }
        if plan.action == "link" {
            let ticket_id = plan.ticket_id.as_deref().ok_or_else(incident_changed)?;
            let ticket_version = plan.ticket_version.ok_or_else(incident_changed)?;
            sqlx::query("INSERT INTO support_incident_tickets(incident_id,ticket_id,linked_version,linked_by,linked_at,active) VALUES($1,$2,$3,$4,$5,true) ON CONFLICT(incident_id,ticket_id) DO UPDATE SET linked_version=EXCLUDED.linked_version,linked_by=EXCLUDED.linked_by,linked_at=EXCLUDED.linked_at,active=true")
                .bind(&plan.id)
                .bind(ticket_id)
                .bind(ticket_version)
                .bind(&actor.user_id)
                .bind(plan.event_at)
                .execute(&mut *self.connection)
                .await?;
        }
        if plan.action == "unlink" {
            let ticket_id = plan.ticket_id.as_deref().ok_or_else(incident_changed)?;
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_incident_tickets WHERE incident_id=$1 AND active",
            )
            .bind(&plan.id)
            .fetch_one(&mut *self.connection)
            .await?;
            if count <= 1 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SUPPORT_INCIDENT_LAST_LINK",
                    "Keep at least one affected customer case linked to the incident.",
                )
                .into());
            }
            sqlx::query("UPDATE support_incident_tickets SET active=false WHERE incident_id=$1 AND ticket_id=$2 AND active")
                .bind(&plan.id)
                .bind(ticket_id)
                .execute(&mut *self.connection)
                .await?;
        }
        sqlx::query("INSERT INTO support_incident_events(id,incident_id,version,action,actor_id,reason,created_at,evidence_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8::jsonb)")
            .bind(format!("incident-event-{key}"))
            .bind(&plan.id)
            .bind(plan.version)
            .bind(plan.action)
            .bind(&actor.user_id)
            .bind(&plan.reason)
            .bind(plan.event_at)
            .bind(serde_json::to_string(&serde_json::json!({"action":plan.action,"status":plan.status.as_str()})).map_err(|_| incident_changed())?)
            .execute(&mut *self.connection)
            .await?;
        if plan.action != "cancel" {
            sqlx::query(INCIDENT_UPDATED_NOTIFICATION)
                .bind(format!("incident-notice-{key}"))
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Session ports
// ---------------------------------------------------------------------------

fn parse_session_status(value: &str) -> Result<SessionStatus, Error> {
    Ok(match value {
        "pending" => SessionStatus::Pending,
        "approved" => SessionStatus::Approved,
        "rejected" => SessionStatus::Rejected,
        "revoked" => SessionStatus::Revoked,
        _ => return Err(source_invalid("SUPPORT_SESSION_WORK_SOURCE_INVALID")),
    })
}

/// PostgreSQL session ports; see [`PgTicketPorts`] for the
/// construction contract.
pub struct PgSessionPorts<'c> {
    connection: &'c mut PgConnection,
    assignment_id: String,
    role: String,
    now: i64,
}

impl<'c> PgSessionPorts<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        assignment_id: impl Into<String>,
        role: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            assignment_id: assignment_id.into(),
            role: role.into(),
            now,
        }
    }
}

impl SessionPorts for PgSessionPorts<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize(
        &mut self,
        actor: &SessionActor,
        manage: bool,
    ) -> Result<(), BusinessError> {
        let allowed = if manage {
            actor.permissions.can_manage
        } else {
            actor.permissions.can_read || actor.permissions.can_work
        };
        if allowed {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "SUPPORT_SESSION_AUTHORITY_REQUIRED",
                "Current Support session authority is required.",
            ))
        }
    }

    async fn replay(
        &mut self,
        actor: &SessionActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let hash = support_request_hash(&SupportRequestHash {
            actor_id: &actor.user_id,
            assignment_id: &self.assignment_id,
            role: &self.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            input,
        });
        replay_support_receipt(
            self.connection,
            key,
            operation,
            &actor.user_id,
            record_id,
            &hash,
        )
        .await
        .map_err(|error| business(error, "SUPPORT_SESSION_REPLAY_UNAVAILABLE", "The session command replay is unavailable."))
    }

    async fn ticket(
        &mut self,
        actor: &SessionActor,
        id: &str,
    ) -> Result<SessionTicketSnapshot, BusinessError> {
        let ticket_actor = TicketActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: crate::domain::ticket::TicketPermissions {
                can_read: true,
                can_create: false,
                can_write: false,
                can_manage: false,
                can_work: false,
            },
            same_person_ids: Vec::new(),
        };
        let snapshot = read_ticket_by_id(
            self.connection,
            &self.assignment_id,
            &self.role,
            &ticket_actor,
            id,
        )
        .await
        .map_err(|error| business(error, "SUPPORT_TICKET_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?;
        Ok(SessionTicketSnapshot {
            id: snapshot.id,
            company_id: snapshot.company_id,
            branch_id: snapshot.branch_id,
            department_id: snapshot.department_id,
            source_kind: snapshot.source_kind.as_str().to_owned(),
            owner_id: snapshot.owner_id.unwrap_or_default(),
            status: snapshot.status.as_str().to_owned(),
            version: snapshot.version,
        })
    }

    async fn session(
        &mut self,
        actor: &SessionActor,
        id: &str,
    ) -> Result<SessionSnapshot, BusinessError> {
        // Registered single-session plan (verbatim since registry
        // landed): company + null-or-equal branch/department scope
        // on the caller connection.
        let sql = plan_sql(RD_SESSION_BY_ID, 6);
        let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(actor.department_id.as_deref())
        .fetch_optional(&mut *self.connection)
        .await
        .map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_SESSION_WORK_SOURCE_INVALID",
                "The Support work source row is malformed.",
            )
        })?;
        let Some(row) = row else {
            return Err(match session_not_found() {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => BusinessError::new(
                    FailureKind::NotFound,
                    "SUPPORT_SESSION_NOT_FOUND",
                    "Support session not found in this scope.",
                ),
            });
        };
        let invalid = || {
            BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_SESSION_WORK_SOURCE_INVALID",
                "The Support work source row is malformed.",
            )
        };
        Ok(SessionSnapshot {
            id: row.try_get("id").map_err(|_| invalid())?,
            company_id: row.try_get("company_id").map_err(|_| invalid())?,
            branch_id: row.try_get("branch_id").map_err(|_| invalid())?,
            department_id: row.try_get("department_id").map_err(|_| invalid())?,
            ticket_id: row.try_get("ticket_id").map_err(|_| invalid())?,
            ticket_version: row.try_get("ticket_version").map_err(|_| invalid())?,
            requested_for: row.try_get("requested_for").map_err(|_| invalid())?,
            status: parse_session_status(
                &row.try_get::<String, _>("status").map_err(|_| invalid())?,
            )
            .map_err(|error| business(error, "SUPPORT_SESSION_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?,
            created_by: row.try_get("created_by").map_err(|_| invalid())?,
            reviewed_by: row.try_get("reviewed_by").map_err(|_| invalid())?,
            expires_at: row.try_get("expires_at").map_err(|_| invalid())?,
            version: row.try_get("version").map_err(|_| invalid())?,
        })
    }

    async fn target_eligible(
        &mut self,
        _actor: &SessionActor,
        requested_for: &str,
        ticket: &SessionTicketSnapshot,
    ) -> Result<bool, BusinessError> {
        // Registered standalone form of support_ticket_read's
        // `session_target_eligible()` fragment (recipient eligibility
        // with owner=requested_for): an active assignment + active
        // people/engagement for the requested colleague holding both
        // support.work and support.read in the ticket's scope.
        let sql = plan_sql(RD_SESSION_TARGET_ELIGIBLE, 4);
        let eligible: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(&ticket.company_id)
        .bind(requested_for)
        .bind(ticket.branch_id.as_deref())
        .bind(ticket.department_id.as_deref())
        .fetch_one(&mut *self.connection)
        .await
        .map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_SESSION_WORK_SOURCE_INVALID",
                "The Support work source row is malformed.",
            )
        })?;
        Ok(eligible)
    }

    async fn capability_active(
        &mut self,
        _actor: &SessionActor,
        session_id: &str,
        capability_id: &str,
        version: i64,
    ) -> Result<bool, BusinessError> {
        let rows = read_session_capabilities(&mut *self.connection, session_id)
            .await
            .map_err(|error| business(error, "SUPPORT_SESSION_WORK_SOURCE_INVALID", "The Support work source row is malformed."))?;
        Ok(rows.iter().any(|row| {
            row.get("id").and_then(Value::as_str) == Some(capability_id)
                && row.get("version").and_then(Value::as_i64) == Some(version)
                && row.get("status").and_then(Value::as_str) == Some("active")
        }))
    }

    async fn commit_request(
        &mut self,
        _actor: &SessionActor,
        key: &str,
        plan: &crate::domain::session::SessionRequestPlan,
        _input: &Value,
    ) -> Result<Value, BusinessError> {
        // Mirror the composition executor's retained write shapes
        // verbatim, in order: session INSERT, request event,
        // reviewer notifications. Idempotency/replay dedupe stays
        // the caller's ledger duty (application `replay` runs
        // before this commit); a duplicate direct commit surfaces
        // the primary-key persistence failure, mapped below.
        let result: Result<(), Error> = async {
            sqlx::query("INSERT INTO support_sessions(id,company_id,branch_id,department_id,ticket_id,ticket_version,requested_for,reason,expires_at,status,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'pending',$10,$11,$12)")
                .bind(&plan.id)
                .bind(&plan.company_id)
                .bind(&plan.branch_id)
                .bind(plan.department_id.as_deref())
                .bind(&plan.ticket_id)
                .bind(plan.ticket_version)
                .bind(&plan.requested_for)
                .bind(&plan.reason)
                .bind(plan.expires_at)
                .bind(&plan.created_by)
                .bind(plan.created_at)
                .bind(plan.updated_at)
                .execute(&mut *self.connection)
                .await?;
            sqlx::query("INSERT INTO support_session_events(id,session_id,version,action,actor_id,reason,status,expires_at,created_at) VALUES($1,$2,1,'request',$3,$4,'pending',$5,$6)")
                .bind(format!("support-session-event-{key}"))
                .bind(&plan.id)
                .bind(&plan.created_by)
                .bind(&plan.reason)
                .bind(plan.expires_at)
                .bind(plan.created_at)
                .execute(&mut *self.connection)
                .await?;
            sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT DISTINCT $1||m.user_id,s.company_id,m.user_id,'support_session',s.id,s.version,'Review a temporary customer support session',s.updated_at FROM support_sessions s JOIN support_tickets t ON t.id=s.ticket_id JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=s.company_id AND m.user_id<>s.created_by AND m.user_id<>s.requested_for AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) WHERE s.id=$2 ON CONFLICT DO NOTHING")
                .bind(format!("support-session-review-{key}-"))
                .bind(&plan.id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        }
        .await;
        result.map_err(|error| {
            business(
                error,
                "SUPPORT_SESSION_COMMIT_UNAVAILABLE",
                "The session request write is unavailable.",
            )
        })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": 1,
        }))
    }

    async fn commit_change(
        &mut self,
        actor: &SessionActor,
        key: &str,
        plan: &crate::domain::session::SessionChangePlan,
        _input: &Value,
    ) -> Result<Value, BusinessError> {
        self.apply_session_change(actor, key, plan)
            .await
            .map_err(|error| {
                business(
                    error,
                    "SUPPORT_SESSION_COMMIT_UNAVAILABLE",
                    "The session decision write is unavailable.",
                )
            })?;
        Ok(serde_json::json!({
            "id": plan.id,
            "status": plan.status.as_str(),
            "version": plan.version,
        }))
    }
}

fn session_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SUPPORT_SESSION_CHANGED",
        "The Support session changed. Reload before retrying.",
    )
    .into()
}

impl<'c> PgSessionPorts<'c> {
    /// Execute one planned session decision on the caller's
    /// connection, mirroring the composition executor's retained
    /// write shapes verbatim: version-CAS session UPDATE, session
    /// event INSERT, capability cascade for revoke/issue/revoke-
    /// capability, session version bump for capability actions,
    /// and the updated-session notification. A CAS miss is the
    /// retained `SUPPORT_SESSION_CHANGED` conflict. No transaction
    /// is opened or committed here.
    async fn apply_session_change(
        &mut self,
        actor: &SessionActor,
        key: &str,
        plan: &crate::domain::session::SessionChangePlan,
    ) -> Result<(), Error> {
        let expected = plan
            .version
            .checked_sub(1)
            .filter(|version| *version >= 1)
            .ok_or_else(session_changed)?;
        match plan.action {
            "approve" | "reject" => {
                let updated = sqlx::query("UPDATE support_sessions SET status=$1,reviewed_by=$2,reviewed_at=$3,version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5 AND version=$6")
                    .bind(plan.status.as_str())
                    .bind(&actor.user_id)
                    .bind(plan.event_at)
                    .bind(&plan.id)
                    .bind(&plan.company_id)
                    .bind(expected)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if updated != 1 {
                    return Err(session_changed());
                }
                self.insert_session_event(key, plan, &actor.user_id).await?;
            }
            "revoke" => {
                let updated = sqlx::query("UPDATE support_sessions SET status='revoked',reviewed_by=coalesce(reviewed_by,$1),reviewed_at=coalesce(reviewed_at,$2),revoked_by=$1,revoked_at=$2,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND version=$5")
                    .bind(&actor.user_id)
                    .bind(plan.event_at)
                    .bind(&plan.id)
                    .bind(&plan.company_id)
                    .bind(expected)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if updated != 1 {
                    return Err(session_changed());
                }
                self.insert_session_event(key, plan, &actor.user_id).await?;
                sqlx::query("INSERT INTO support_capability_events(id,capability_id,version,action,actor_id,reason,status,created_at) SELECT $1||id,id,version+1,'session-revoke',$2,$3,'revoked',$4 FROM support_capabilities WHERE session_id=$5 AND status='active'")
                    .bind(format!("support-cap-event-{key}-"))
                    .bind(&actor.user_id)
                    .bind(&plan.reason)
                    .bind(plan.event_at)
                    .bind(&plan.id)
                    .execute(&mut *self.connection)
                    .await?;
                sqlx::query("UPDATE support_capabilities SET status='revoked',revoked_by=$1,revoked_at=$2,version=version+1,updated_at=$2 WHERE session_id=$3 AND status='active'")
                    .bind(&actor.user_id)
                    .bind(plan.event_at)
                    .bind(&plan.id)
                    .execute(&mut *self.connection)
                    .await?;
            }
            "issue-capability" => {
                let code = plan.capability_code.ok_or_else(session_changed)?;
                sqlx::query("INSERT INTO support_capabilities(id,session_id,code,status,reason,issued_by,created_at,updated_at) VALUES($1,$2,$3,'active',$4,$5,$6,$6) ON CONFLICT(session_id,code) DO UPDATE SET status='active',reason=excluded.reason,revoked_by=NULL,revoked_at=NULL,version=support_capabilities.version+1,updated_at=excluded.updated_at")
                    .bind(format!("support-capability-{key}"))
                    .bind(&plan.id)
                    .bind(code.as_str())
                    .bind(&plan.reason)
                    .bind(&actor.user_id)
                    .bind(plan.event_at)
                    .execute(&mut *self.connection)
                    .await?;
                sqlx::query("INSERT INTO support_capability_events(id,capability_id,version,action,actor_id,reason,status,created_at) SELECT $1||id,id,version,CASE WHEN version=1 THEN 'issue' ELSE 'reissue' END,$2,$3,'active',$4 FROM support_capabilities WHERE session_id=$5 AND code=$6")
                    .bind(format!("support-cap-event-{key}-"))
                    .bind(&actor.user_id)
                    .bind(&plan.reason)
                    .bind(plan.event_at)
                    .bind(&plan.id)
                    .bind(code.as_str())
                    .execute(&mut *self.connection)
                    .await?;
                self.bump_session(plan, expected).await?;
            }
            "revoke-capability" => {
                let capability_id = plan.capability_id.as_deref().ok_or_else(session_changed)?;
                let expected_capability = plan
                    .expected_capability_version
                    .ok_or_else(session_changed)?;
                let updated = sqlx::query("UPDATE support_capabilities SET status='revoked',revoked_by=$1,revoked_at=$2,version=version+1,updated_at=$2 WHERE id=$3 AND session_id=$4 AND version=$5 AND status='active'")
                    .bind(&actor.user_id)
                    .bind(plan.event_at)
                    .bind(capability_id)
                    .bind(&plan.id)
                    .bind(expected_capability)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if updated != 1 {
                    return Err(session_changed());
                }
                sqlx::query("INSERT INTO support_capability_events(id,capability_id,version,action,actor_id,reason,status,created_at) SELECT $1,id,version,'revoke',$2,$3,'revoked',$4 FROM support_capabilities WHERE id=$5")
                    .bind(format!("support-cap-event-{key}"))
                    .bind(&actor.user_id)
                    .bind(&plan.reason)
                    .bind(plan.event_at)
                    .bind(capability_id)
                    .execute(&mut *self.connection)
                    .await?;
                self.bump_session(plan, expected).await?;
            }
            _ => return Err(session_changed()),
        }
        sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) SELECT $1,company_id,requested_for,'support_session',id,version,'Temporary support access changed: review current grants',updated_at FROM support_sessions WHERE id=$2 ON CONFLICT DO NOTHING")
            .bind(format!("support-session-notice-{key}"))
            .bind(&plan.id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn insert_session_event(
        &mut self,
        key: &str,
        plan: &crate::domain::session::SessionChangePlan,
        actor_id: &str,
    ) -> Result<(), Error> {
        let event = plan.session_event().ok_or_else(session_changed)?;
        sqlx::query("INSERT INTO support_session_events(id,session_id,version,action,actor_id,reason,status,expires_at,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(format!("support-session-event-{key}"))
            .bind(&plan.id)
            .bind(plan.version)
            .bind(event)
            .bind(actor_id)
            .bind(&plan.reason)
            .bind(plan.status.as_str())
            .bind(plan.expires_at)
            .bind(plan.event_at)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn bump_session(
        &mut self,
        plan: &crate::domain::session::SessionChangePlan,
        expected: i64,
    ) -> Result<(), Error> {
        let updated = sqlx::query("UPDATE support_sessions SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4")
            .bind(plan.event_at)
            .bind(&plan.id)
            .bind(&plan.company_id)
            .bind(expected)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
        if updated != 1 {
            return Err(session_changed());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::application::ticket::work as ticket_work;
    use crate::domain::incident::IncidentPermissions;
    use crate::domain::session::SessionPermissions;
    use crate::domain::ticket::TicketPermissions;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn ticket_actor() -> TicketActor {
        TicketActor {
            user_id: "agent-user".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: TicketPermissions {
                can_read: true,
                can_create: true,
                can_write: true,
                can_manage: true,
                can_work: true,
            },
            same_person_ids: Vec::new(),
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','support-role','Support',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','support-role',1,'[\"support.read\",\"support.work\",\"support.manage\",\"support.create\",\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-agent','agent-user','company','Agent','TH','active',1,'fixture',0,0),\
             ('p-owner','owner-user','company','Owner','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester','TH','active',1,'fixture',0,0),\
             ('p-manager','manager-user','company','Manager','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','manager-user','local:manager-user','p-manager','active','local',1);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-agent','p-agent','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'fixture',0,0),\
             ('e-owner','p-owner','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'fixture',0,0),\
             ('e-manager','p-manager','company','branch-1','dept-1','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-agent','agent-user','support-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-owner','owner-user','support-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-manager','manager-user','support-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,status,source_kind,owner_id,due_date,created_by,version,created_at,updated_at) VALUES \
             ('ticket-1','company','branch-1','dept-1','Printer broken','Paper jam','open','general','agent-user','2027-01-01','agent-user',1,10,100),\
             ('ticket-2','company','branch-1','dept-1','Other ticket','Details','open','general','owner-user','2027-01-01','owner-user',1,10,90);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','CUS-1','Customer','THB',0,0);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
             ('warehouse-1','company','branch-1','WH-1','Main warehouse');\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES \
             ('order-1','company','branch-1','dept-1','sales','SO-1','party-1','warehouse-1','THB','2026-11-01','2026-11-10','confirmed',0,0,1,'owner-user',0,0);\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind) VALUES \
             ('ticket-sales','company','branch-1','dept-1','order-1','party-1','Order case','Needs context','owner-user','2027-01-01','open',1,'owner-user',10,100,'sales_order');\
             INSERT INTO support_incidents(id,company_id,branch_id,department_id,title,impact,status,severity,owner_id,due_date,created_by,version,created_at,updated_at) VALUES \
             ('incident-1','company','branch-1','dept-1','Outage','Many users','open','high','agent-user','2027-01-01','agent-user',1,10,100);\
             INSERT INTO support_incident_tickets(incident_id,ticket_id,active,linked_by,linked_at,linked_version) VALUES \
             ('incident-1','ticket-1',true,'agent-user',50,1);\
             INSERT INTO support_sessions(id,company_id,branch_id,department_id,ticket_id,ticket_version,requested_for,reason,status,created_by,expires_at,version,created_at,updated_at) VALUES \
             ('session-1','company','branch-1','dept-1','ticket-1',1,'owner-user','Help','pending','agent-user',9999999999999,1,10,100),\
             ('session-2','company','branch-1','dept-1','ticket-1',1,'owner-user','Help','pending','agent-user',9999999999999,1,10,100);\
             INSERT INTO support_capabilities(id,session_id,code,status,reason,issued_by,version,created_at,updated_at) VALUES \
             ('cap-1','session-1','customer_order_context','active','ctx','agent-user',1,10,100)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn ticket_work_visible_queue_and_authorize_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let actor = ticket_actor();
            let mut ports = PgTicketPorts::new(&mut tx, "a-agent", "support-role", NOW);
            // authorize: write/read gates from projected permissions.
            ports.authorize(&actor, true).await.unwrap();
            ports.authorize(&actor, false).await.unwrap();
            let mut denied = actor.clone();
            denied.permissions.can_write = false;
            denied.permissions.can_create = false;
            denied.permissions.can_read = false;
            denied.permissions.can_work = false;
            assert!(ports.authorize(&denied, true).await.is_err());
            assert!(ports.authorize(&denied, false).await.is_err());

            let items = ticket_work(&mut ports, &actor).await.unwrap();
            let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
            // ticket-sales (seeded for the creation-path test) is
            // visible to the same holding-scope reader.
            assert_eq!(ids, ["ticket-1", "ticket-sales", "ticket-2"]);
            assert_eq!(items[0].queue, "todo");
            assert!(items[0].can_act);
            assert_eq!(items[1].queue, "waiting");
            assert!(!items[1].can_act);

            // Single-ticket read + replay miss.
            let snapshot = ports.ticket(&actor, "ticket-1").await.unwrap();
            assert_eq!(snapshot.version, 1);
            assert!(ports.ticket(&actor, "ticket-missing").await.is_err());
            let replay = ports
                .replay(
                    &actor,
                    "key-1",
                    "support.create",
                    "ticket-key-1",
                    &serde_json::json!({"title": "x"}),
                )
                .await
                .unwrap();
            assert!(replay.is_none());
            // Commits fail loud, never fake success.
            let commit = ports
                .commit_create(
                    &actor,
                    "key-1",
                    &crate::domain::ticket::TicketCreatePlan {
                        id: "ticket-key-1".into(),
                        company_id: "company".into(),
                        branch_id: Some("branch-1".into()),
                        department_id: Some("dept-1".into()),
                        source_kind: crate::domain::ticket::SourceKind::General,
                        source_record_json: None,
                        order_id: None,
                        customer_id: None,
                        title: "Title".into(),
                        issue: "Issue".into(),
                        owner_id: None,
                        due_date: None,
                        status: crate::domain::ticket::TicketStatus::Triage,
                        created_by: "agent-user".into(),
                        created_at: NOW,
                        updated_at: NOW,
                        event_action: "create",
                    },
                    &serde_json::json!({}),
                )
                .await;
            // commit_create now executes owner-side: the general
            // plan inserts at triage (composition write shape).
            let created = commit.expect("direct commit_create executes");
            assert_eq!(created["id"], "ticket-key-1");
            assert_eq!(created["status"], "triage");
            assert_eq!(created["version"], 1);
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn incident_and_session_ports_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();

            let incident_actor = IncidentActor {
                user_id: "agent-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: IncidentPermissions {
                    can_read: true,
                    can_work: true,
                    can_manage: true,
                },
                same_person_ids: Vec::new(),
            };
            let mut incidents = PgIncidentPorts::new(&mut tx, "a-agent", "support-role", NOW);
            let snapshot = incidents.incident(&incident_actor, "incident-1").await.unwrap();
            assert_eq!(snapshot.owner_id, "agent-user");
            assert_eq!(incidents.link_count(&incident_actor, "incident-1").await.unwrap(), 1);
            let linked = incidents.ticket(&incident_actor, "ticket-1").await.unwrap();
            assert_eq!(linked.id, "ticket-1");

            let session_actor = SessionActor {
                user_id: "agent-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: SessionPermissions {
                    can_read: true,
                    can_work: true,
                    can_manage: true,
                },
                same_person_ids: Vec::new(),
            };
            let mut sessions = PgSessionPorts::new(&mut tx, "a-agent", "support-role", NOW);
            let session = sessions.session(&session_actor, "session-1").await.unwrap();
            assert_eq!(session.requested_for, "owner-user");
            let ticket = sessions.ticket(&session_actor, "ticket-1").await.unwrap();
            assert!(
                sessions
                    .target_eligible(&session_actor, "owner-user", &ticket)
                    .await
                    .unwrap()
            );
            assert!(
                !sessions
                    .target_eligible(&session_actor, "ghost-user", &ticket)
                    .await
                    .unwrap()
            );
            assert!(
                sessions
                    .capability_active(&session_actor, "session-1", "cap-1", 1)
                    .await
                    .unwrap()
            );
            assert!(
                !sessions
                    .capability_active(&session_actor, "session-1", "cap-1", 2)
                    .await
                    .unwrap()
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn session_decision_writes_approve_reject_revoke_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            use crate::application::session::{SessionPorts as _, change_session};
            use crate::domain::session::{
                CapabilityCode, SessionAction, plan_change,
            };
            let manager = SessionActor {
                user_id: "manager-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: SessionPermissions {
                    can_read: true,
                    can_work: true,
                    can_manage: true,
                },
                same_person_ids: Vec::new(),
            };
            let mut sessions = PgSessionPorts::new(&mut tx, "a-manager", "support-role", NOW);

            // Approve happy path: status/version/reviewed seat the
            // decision, with its event + owner notification.
            let result = change_session(
                &mut sessions,
                &manager,
                "session-1",
                &SessionAction::Approve {
                    expected_version: 1,
                    reason: "Reviewed".into(),
                },
                "key-approve-1",
            )
            .await
            .unwrap();
            assert_eq!(result["status"], "approved");
            assert_eq!(result["version"], 2);
            let row: (String, i64, Option<String>) = sqlx::query_as(
                "SELECT status,version,reviewed_by FROM support_sessions WHERE id='session-1'",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            assert_eq!(row, ("approved".into(), 2, Some("manager-user".into())));
            let event: (String, i64) = sqlx::query_as(
                "SELECT action,version FROM support_session_events WHERE session_id='session-1' AND version=2",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            assert_eq!(event, ("approve".into(), 2));
            let notified: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM staff_notifications WHERE record_id='session-1' AND user_id='owner-user'",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            assert_eq!(notified, 1);

            // Terminal-state denial: approving again at the current
            // version fails the pending-status requirement.
            let error = change_session(
                &mut sessions,
                &manager,
                "session-1",
                &SessionAction::Approve {
                    expected_version: 2,
                    reason: "Again".into(),
                },
                "key-approve-2",
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "SUPPORT_SESSION_STATE_CHANGED");

            // Stale version denial at the plan layer.
            let error = change_session(
                &mut sessions,
                &manager,
                "session-2",
                &SessionAction::Reject {
                    expected_version: 99,
                    reason: "Stale".into(),
                },
                "key-reject-stale",
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "SUPPORT_SESSION_STATE_CHANGED");

            // Non-reviewer denial: the creator (even as manager)
            // cannot review their own request.
            let creator_manager = SessionActor {
                user_id: "agent-user".into(),
                ..manager.clone()
            };
            let error = change_session(
                &mut sessions,
                &creator_manager,
                "session-2",
                &SessionAction::Approve {
                    expected_version: 1,
                    reason: "Self review".into(),
                },
                "key-approve-self",
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "INDEPENDENT_SESSION_REVIEWER_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);

            // Reject happy path on the second session.
            let result = change_session(
                &mut sessions,
                &manager,
                "session-2",
                &SessionAction::Reject {
                    expected_version: 1,
                    reason: "Not now".into(),
                },
                "key-reject-1",
            )
            .await
            .unwrap();
            assert_eq!(result["status"], "rejected");
            assert_eq!(result["version"], 2);

            // Issue a capability on the approved session, then
            // revoke the session: capabilities cascade to revoked
            // with session-revoke events, session version bumped.
            let result = change_session(
                &mut sessions,
                &manager,
                "session-1",
                &SessionAction::IssueCapability {
                    expected_version: 2,
                    code: CapabilityCode::CustomerOrderContext,
                    reason: "Context needed".into(),
                },
                "key-issue-1",
            )
            .await
            .unwrap();
            assert_eq!(result["version"], 3);
            change_session(
                &mut sessions,
                &manager,
                "session-1",
                &SessionAction::Revoke {
                    expected_version: 3,
                    reason: "Access no longer needed".into(),
                },
                "key-revoke-1",
            )
            .await
            .unwrap();
            let row: (String, i64) = sqlx::query_as(
                "SELECT status,version FROM support_sessions WHERE id='session-1'",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            assert_eq!(row, ("revoked".into(), 4));
            let capability: (String, i64) = sqlx::query_as(
                "SELECT status,version FROM support_capabilities WHERE session_id='session-1' AND code='customer_order_context'",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            // Seeded cap-1 (v1) -> reissue bumps to v2 -> revoke to v3.
            assert_eq!(capability, ("revoked".into(), 3));
            let cascade_events: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_capability_events WHERE action='session-revoke'",
            )
            .fetch_one(&mut *sessions.connection)
            .await
            .unwrap();
            assert_eq!(cascade_events, 1);

            // Executor CAS: a plan built on a stale snapshot fails
            // at the UPDATE guard, never partially writing.
            let snapshot = sessions.session(&manager, "session-2").await.unwrap();
            let plan = match plan_change(
                &manager,
                &snapshot,
                &SessionAction::Reject {
                    expected_version: snapshot.version,
                    reason: "Stale plan".into(),
                },
                NOW,
            ) {
                // session-2 is rejected (terminal): rebuild a plan
                // shape directly against the current row instead.
                Err(_) => {
                    let pending = crate::domain::session::SessionSnapshot {
                        status: crate::domain::session::SessionStatus::Pending,
                        version: 1,
                        ..snapshot.clone()
                    };
                    match plan_change(
                        &manager,
                        &pending,
                        &SessionAction::Approve {
                            expected_version: 1,
                            reason: "Stale plan".into(),
                        },
                        NOW,
                    ) {
                        Ok(crate::domain::session::SessionPlan::Change(plan)) => plan,
                        other => panic!("expected stale plan, got {other:?}"),
                    }
                }
                Ok(crate::domain::session::SessionPlan::Change(plan)) => plan,
                other => panic!("unexpected plan outcome {other:?}"),
            };
            let error = sessions
                .commit_change(&manager, "key-cas-stale", &plan, &serde_json::json!({}))
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_SESSION_CHANGED");
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn session_creation_writes_request_event_and_reviewer_notifications_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            use crate::application::session::{SessionPorts as _, request_session};
            use crate::domain::session::SessionRequest;
            let owner = SessionActor {
                user_id: "owner-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: SessionPermissions {
                    can_read: true,
                    can_work: true,
                    can_manage: false,
                },
                same_person_ids: Vec::new(),
            };
            let input = SessionRequest {
                ticket_id: "ticket-sales".into(),
                ticket_version: 1,
                requested_for: "owner-user".into(),
                expires_at: NOW + 3_600_000,
                reason: "Customer context needed".into(),
            };

            // Eligibility denial is preserved at the application
            // layer: an ineligible requested colleague never
            // reaches the insert.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgSessionPorts::new(&mut transaction, "a-owner", "support-role", NOW);
            let mut denied_input = input.clone();
            denied_input.requested_for = "outsider-user".into();
            let error = request_session(&mut ports, &owner, &denied_input, "key-create-denied")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_SESSION_TARGET_INELIGIBLE");
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM support_sessions WHERE id='support-session-key-create-denied'")
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
            assert_eq!(count, 0);
            transaction.rollback().await.unwrap();

            // Happy path: session + request event + reviewer
            // notifications (holding-scope managers other than the
            // creator/requester: agent-user and manager-user).
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgSessionPorts::new(&mut transaction, "a-owner", "support-role", NOW);
            let result = request_session(&mut ports, &owner, &input, "key-create-1")
                .await
                .unwrap();
            assert_eq!(result["id"], "support-session-key-create-1");
            assert_eq!(result["status"], "pending");
            assert_eq!(result["version"], 1);
            let row: (String, i64, String) = sqlx::query_as(
                "SELECT status,version,requested_for FROM support_sessions WHERE id='support-session-key-create-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(row, ("pending".into(), 1, "owner-user".into()));
            let event: (String, i64) = sqlx::query_as(
                "SELECT action,version FROM support_session_events WHERE session_id='support-session-key-create-1' AND version=1",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(event, ("request".into(), 1));
            let notified: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='support-session-key-create-1' ORDER BY user_id",
            )
            .fetch_all(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(notified, ["agent-user", "manager-user"]);
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_sessions WHERE id='support-session-key-create-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(count, 1);

            // Duplicate direct commit (same key/plan reaching the
            // executor without the caller's replay ledger) fails
            // on the session primary key: replay dedupe stays the
            // application/ledger layer. Last, since the failure
            // aborts this unit.
            let plan = match crate::domain::session::plan_request(
                &owner,
                "key-create-1",
                &input,
                NOW,
            )
            .unwrap()
            {
                crate::domain::session::SessionPlan::Request(plan) => plan,
                other => panic!("expected request plan, got {other:?}"),
            };
            let duplicate = ports
                .commit_request(&owner, "key-create-1", &plan, &serde_json::json!({}))
                .await;
            assert!(duplicate.is_err(), "duplicate commit must fail closed");
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn ticket_creation_writes_rows_events_and_notifications_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            use crate::application::ticket::{TicketPorts as _, create_ticket};
            use crate::domain::ticket::{TicketCreate, plan_create};
            let actor = ticket_actor();

            // General creation: triage row + create event + triage
            // notifications to eligible managers other than creator.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgTicketPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let general = TicketCreate::General {
                title: "Printer jam again".into(),
                issue: "Paper tray broken".into(),
            };
            let result = create_ticket(&mut ports, &actor, &general, "create-general-1")
                .await
                .unwrap();
            assert_eq!(result["id"], "ticket-create-general-1");
            assert_eq!(result["status"], "triage");
            assert_eq!(result["version"], 1);
            let row: (String, String) = sqlx::query_as(
                "SELECT status,source_kind FROM support_tickets WHERE id='ticket-create-general-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(row, ("triage".into(), "general".into()));
            let event: (String, i64) = sqlx::query_as(
                "SELECT action,version FROM support_ticket_events WHERE ticket_id='ticket-create-general-1' AND version=1",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(event, ("create".into(), 1));
            let notified: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ticket-create-general-1' ORDER BY user_id",
            )
            .fetch_all(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(notified, ["manager-user", "owner-user"]);

            // Order-backed creation: order facts seat branch/
            // department/customer, owner eligibility rechecked
            // after insert, create event + owner notification.
            let order = TicketCreate::Order {
                order_id: "order-1".into(),
                source_version: 1,
                title: "Order problem".into(),
                issue: "Delivery late".into(),
                owner_id: "owner-user".into(),
                due_date: "2027-01-01".into(),
            };
            let result = create_ticket(&mut ports, &actor, &order, "create-order-1")
                .await
                .unwrap();
            assert_eq!(result["id"], "ticket-create-order-1");
            assert_eq!(result["status"], "open");
            let row: (String, String, String) = sqlx::query_as(
                "SELECT customer_id,owner_id,status FROM support_tickets WHERE id='ticket-create-order-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(row, ("party-1".into(), "owner-user".into(), "open".into()));
            let event: (String, i64) = sqlx::query_as(
                "SELECT action,version FROM support_ticket_events WHERE ticket_id='ticket-create-order-1' AND version=1",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(event, ("create".into(), 1));
            let notified: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='ticket-create-order-1' ORDER BY user_id",
            )
            .fetch_all(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(notified, ["owner-user"]);

            // Duplicate direct commit (no ledger receipt written by
            // the executor): PK failure surfaces mapped, and the
            // application replay check is the caller's dedupe duty.
            let plan = match plan_create(&actor, "create-general-1", &general, NOW).unwrap() {
                crate::domain::ticket::TicketPlan::Create(plan) => plan,
                other => panic!("expected create plan, got {other:?}"),
            };
            let duplicate = ports
                .commit_create(&actor, "create-general-1", &plan, &serde_json::json!({}))
                .await;
            assert!(duplicate.is_err(), "duplicate commit must fail closed");
            transaction.rollback().await.unwrap();

            // Ineligible order owner: refused after the insert
            // inside the executor (same-tx row visible), before
            // any event/notification; rollback leaves nothing.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgTicketPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let mut ineligible = order.clone();
            if let TicketCreate::Order { owner_id, .. } = &mut ineligible {
                *owner_id = "requester-user".into();
            }
            let error = create_ticket(&mut ports, &actor, &ineligible, "create-order-ineligible")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_OWNER_INELIGIBLE");
            assert_eq!(error.kind, FailureKind::Conflict);
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_tickets WHERE id='ticket-create-order-ineligible'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(count, 1, "eligibility recheck runs post-insert in-unit");
            transaction.rollback().await.unwrap();

            // Stale order source version refuses before any insert.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgTicketPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let mut stale = order.clone();
            if let TicketCreate::Order { source_version, .. } = &mut stale {
                *source_version = 99;
            }
            let error = create_ticket(&mut ports, &actor, &stale, "create-order-stale")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_ORDER_SOURCE_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::NotFound);
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_tickets WHERE id='ticket-create-order-stale'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(count, 0);
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn ticket_change_transitions_sla_clock_and_cas_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            use crate::application::ticket::{TicketPorts as _, change_ticket};
            use crate::domain::ticket::{TicketChange, plan_change};
            let actor = ticket_actor();
            let manager = crate::domain::ticket::TicketActor {
                user_id: "manager-user".into(),
                ..actor.clone()
            };
            let owner_actor = crate::domain::ticket::TicketActor {
                user_id: "owner-user".into(),
                ..actor.clone()
            };

            let mut transaction = connection.begin().await.unwrap();
            // Attach a running SLA clock to ticket-1 (open, owner
            // agent-user, v1) inside this unit.
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "INSERT INTO support_sla_policies(id,company_id,name,policy_json,status,version,created_by,approved_by,approved_at,created_at,updated_at) VALUES('policy-1','company','Resolution','{{\"calendar\":{{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]}},\"targetMinutes\":60,\"pauseWhileWaiting\":true}}','approved',1,'agent-user','manager-user',0,0,0);\
                 UPDATE support_tickets SET sla_policy_id='policy-1',sla_policy_version=1,sla_clock_json='{{\"snapshot\":{{\"calendar\":{{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]}},\"targetMinutes\":60,\"pauseWhileWaiting\":true}},\"remainingMs\":3600000,\"startedAt\":{},\"dueAt\":{},\"state\":\"running\",\"breachedAt\":null}}'::jsonb WHERE id='ticket-1'",
                NOW - 3_600_000,
                NOW + 3_600_000
            )))
            .execute(&mut *transaction)
            .await
            .unwrap();

            // Agent-owned lifecycle: start/wait/resume/resolve/
            // reject-resolution/resolve on ticket-1.
            {
                let mut ports = PgTicketPorts::new(&mut transaction, "a-agent", "support-role", NOW);
                let result = change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::Start {
                        expected_version: 1,
                        reason: "Starting work".into(),
                    },
                    "key-start-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "in_progress");
                assert_eq!(result["version"], 2);
                let clock: String = sqlx::query_scalar(
                    "SELECT sla_clock_json::text FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                let clock: serde_json::Value = serde_json::from_str(&clock).unwrap();
                assert_eq!(clock["state"], "running");
                assert_eq!(clock["startedAt"], NOW);
                let evidence: String = sqlx::query_scalar(
                    "SELECT evidence_json::text FROM support_ticket_events WHERE ticket_id='ticket-1' AND version=2",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                let evidence: serde_json::Value = serde_json::from_str(&evidence).unwrap();
                assert_eq!(evidence["action"], "start");
                assert_eq!(evidence["clock"]["state"], "running");

                change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::WaitCustomer {
                        expected_version: 2,
                        reason: "Waiting on customer".into(),
                    },
                    "key-wait-1",
                )
                .await
                .unwrap();
                let clock: String = sqlx::query_scalar(
                    "SELECT sla_clock_json::text FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                let clock: serde_json::Value = serde_json::from_str(&clock).unwrap();
                assert_eq!(clock["state"], "paused");
                assert!(clock["startedAt"].is_null());

                change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::Resume {
                        expected_version: 3,
                        reason: "Customer replied".into(),
                    },
                    "key-resume-1",
                )
                .await
                .unwrap();
                let result = change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::Resolve {
                        expected_version: 4,
                        reason: "Fixed the jam".into(),
                    },
                    "key-resolve-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "resolved");
                assert_eq!(result["version"], 5);
                let row: (String, Option<String>, Option<i64>) = sqlx::query_as(
                    "SELECT status,resolved_by,resolved_at FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(row, ("resolved".into(), Some("agent-user".into()), Some(NOW)));
                let clock: String = sqlx::query_scalar(
                    "SELECT sla_clock_json::text FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                let clock: serde_json::Value = serde_json::from_str(&clock).unwrap();
                assert_eq!(clock["state"], "stopped");
                let reviewers: Vec<String> = sqlx::query_scalar(
                    "SELECT user_id FROM staff_notifications WHERE record_id='ticket-1' AND message='Review proposed issue resolution' ORDER BY user_id",
                )
                .fetch_all(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(reviewers, ["manager-user", "owner-user"]);

                change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::RejectResolution {
                        expected_version: 5,
                        reason: "Not fixed".into(),
                    },
                    "key-reject-resolution-1",
                )
                .await
                .unwrap();
                let row: (String, Option<String>) = sqlx::query_as(
                    "SELECT status,resolution FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(row, ("in_progress".into(), None));
                change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::Resolve {
                        expected_version: 6,
                        reason: "Fixed for real".into(),
                    },
                    "key-resolve-2",
                )
                .await
                .unwrap();
            }

            // Independent manager confirmation closes the ticket;
            // terminal and stale denials fail at the plan layer.
            {
                let mut ports = PgTicketPorts::new(&mut transaction, "a-manager", "support-role", NOW);
                let result = change_ticket(
                    &mut ports,
                    &manager,
                    "ticket-1",
                    &TicketChange::ConfirmGeneral {
                        expected_version: 7,
                        reason: "Customer confirmed".into(),
                    },
                    "key-confirm-general-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "closed");
                let row: (Option<String>, Option<i64>) = sqlx::query_as(
                    "SELECT confirmed_by,confirmed_at FROM support_tickets WHERE id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(row, (Some("manager-user".into()), Some(NOW)));
                let error = change_ticket(
                    &mut ports,
                    &manager,
                    "ticket-2",
                    &TicketChange::Start {
                        expected_version: 99,
                        reason: "Stale".into(),
                    },
                    "key-start-stale",
                )
                .await
                .unwrap_err();
                assert_eq!(error.code, "SUPPORT_STATE_CHANGED");
            }

            // Terminal denial: starting the closed ticket as its
            // owner fails the status machine at the plan layer.
            {
                let mut ports = PgTicketPorts::new(&mut transaction, "a-agent", "support-role", NOW);
                let error = change_ticket(
                    &mut ports,
                    &actor,
                    "ticket-1",
                    &TicketChange::Start {
                        expected_version: 8,
                        reason: "Too late".into(),
                    },
                    "key-start-closed",
                )
                .await
                .unwrap_err();
                assert_eq!(error.code, "SUPPORT_STATE_CHANGED");
            }

            // Cancel by the owner actor, then executor CAS: a plan
            // built on the pre-cancel snapshot fails at the UPDATE
            // guard after the row moved.
            {
                let mut ports = PgTicketPorts::new(&mut transaction, "a-owner", "support-role", NOW);
                let result = change_ticket(
                    &mut ports,
                    &owner_actor,
                    "ticket-2",
                    &TicketChange::Cancel {
                        expected_version: 1,
                        reason: "Duplicate report".into(),
                    },
                    "key-cancel-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "cancelled");

                let snapshot = ports.ticket(&owner_actor, "ticket-sales").await.unwrap();
                let plan = match plan_change(
                    &owner_actor,
                    &snapshot,
                    &TicketChange::Start {
                        expected_version: snapshot.version,
                        reason: "Stale plan".into(),
                    },
                    NOW,
                )
                .unwrap()
                {
                    crate::domain::ticket::TicketPlan::Change(plan) => plan,
                    other => panic!("expected change plan, got {other:?}"),
                };
                sqlx::query("UPDATE support_tickets SET version=version+1 WHERE id='ticket-sales'")
                    .execute(&mut *ports.connection)
                    .await
                    .unwrap();
                let error = ports
                    .commit_change(&owner_actor, "key-cas-stale", &plan, &serde_json::json!({}))
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "SUPPORT_TICKET_CHANGED");
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn incident_creation_writes_rows_link_event_and_notification_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            use crate::application::incident::{IncidentPorts as _, create_incident};
            use crate::domain::incident::{IncidentCreate, IncidentSeverity};
            let actor = crate::domain::incident::IncidentActor {
                user_id: "agent-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: IncidentPermissions {
                    can_read: true,
                    can_work: true,
                    can_manage: true,
                },
                same_person_ids: Vec::new(),
            };
            let input = IncidentCreate {
                ticket_id: "ticket-sales".into(),
                ticket_version: 1,
                title: "Checkout outage".into(),
                impact: "Customers cannot pay".into(),
                severity: IncidentSeverity::High,
                owner_id: "owner-user".into(),
                due_date: "2027-01-01".into(),
            };

            // Happy path: incident row (branch/department from the
            // source ticket), link, create event, owner notice.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgIncidentPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let result = create_incident(&mut ports, &actor, &input, "create-incident-1")
                .await
                .unwrap();
            assert_eq!(result["id"], "incident-create-incident-1");
            assert_eq!(result["status"], "open");
            assert_eq!(result["version"], 1);
            let row: (String, Option<String>, String, String) = sqlx::query_as(
                "SELECT branch_id,department_id,owner_id,status FROM support_incidents WHERE id='incident-create-incident-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(
                row,
                (
                    "branch-1".into(),
                    Some("dept-1".into()),
                    "owner-user".into(),
                    "open".into()
                )
            );
            let link: (String, i64) = sqlx::query_as(
                "SELECT ticket_id,linked_version FROM support_incident_tickets WHERE incident_id='incident-create-incident-1'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(link, ("ticket-sales".into(), 1));
            let evidence: String = sqlx::query_scalar(
                "SELECT evidence_json::text FROM support_incident_events WHERE incident_id='incident-create-incident-1' AND version=1",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            let evidence: serde_json::Value = serde_json::from_str(&evidence).unwrap();
            assert_eq!(evidence["action"], "create");
            assert_eq!(evidence["ticketId"], "ticket-sales");
            assert_eq!(evidence["severity"], "high");
            let notified: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_id='incident-create-incident-1' ORDER BY user_id",
            )
            .fetch_all(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(notified, ["owner-user"]);

            // Duplicate direct commit (no ledger receipt written by
            // the executor): PK failure surfaces mapped; replay
            // dedupe stays the application/ledger layer.
            let plan = match crate::domain::incident::plan_create(&actor, "create-incident-1", &input, NOW)
                .unwrap()
            {
                crate::domain::incident::IncidentPlan::Create(plan) => plan,
                other => panic!("expected create plan, got {other:?}"),
            };
            let duplicate = ports
                .commit_create(&actor, "create-incident-1", &plan, &serde_json::json!({}))
                .await;
            assert!(duplicate.is_err(), "duplicate commit must fail closed");
            transaction.rollback().await.unwrap();

            // Ineligible owner: refused at the post-insert
            // eligibility recheck (row visible in-unit), rollback
            // leaves nothing behind.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgIncidentPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let mut ineligible = input.clone();
            ineligible.owner_id = "requester-user".into();
            let error = create_incident(&mut ports, &actor, &ineligible, "create-incident-ineligible")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_INCIDENT_OWNER_INELIGIBLE");
            assert_eq!(error.kind, FailureKind::Conflict);
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_incidents WHERE id='incident-create-incident-ineligible'",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(count, 1, "eligibility recheck runs post-insert in-unit");
            transaction.rollback().await.unwrap();

            // Application-order denials before any insert: general
            // (non-order) source and stale ticket version.
            let mut transaction = connection.begin().await.unwrap();
            let mut ports = PgIncidentPorts::new(&mut transaction, "a-agent", "support-role", NOW);
            let mut general = input.clone();
            general.ticket_id = "ticket-1".into();
            let error = create_incident(&mut ports, &actor, &general, "create-incident-general")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_INCIDENT_SOURCE_REQUIRED");
            let mut stale = input.clone();
            stale.ticket_version = 99;
            let error = create_incident(&mut ports, &actor, &stale, "create-incident-stale")
                .await
                .unwrap_err();
            assert_eq!(error.code, "SUPPORT_INCIDENT_SOURCE_CHANGED");
            let count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM support_incidents WHERE id IN ('incident-create-incident-general','incident-create-incident-stale')",
            )
            .fetch_one(&mut *ports.connection)
            .await
            .unwrap();
            assert_eq!(count, 0);
            transaction.rollback().await.unwrap();
        })
        .await;
    
    }

    #[tokio::test]
    async fn incident_change_transitions_reviewer_cas_and_links_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            use crate::application::incident::{IncidentPorts as _, change_incident};
            use crate::domain::incident::{IncidentActor, IncidentChange, plan_change};
            let privileges = IncidentPermissions {
                can_read: true,
                can_work: true,
                can_manage: true,
            };
            let actor = IncidentActor {
                user_id: "agent-user".into(),
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
                permissions: privileges.clone(),
                same_person_ids: Vec::new(),
            };
            let manager = IncidentActor {
                user_id: "manager-user".into(),
                ..actor.clone()
            };

            let mut transaction = connection.begin().await.unwrap();
            // Owner lifecycle: start -> mitigate -> reject ->
            // mitigate on incident-1 (open v1, owner agent-user).
            {
                let mut ports = PgIncidentPorts::new(&mut transaction, "a-agent", "support-role", NOW);
                let result = change_incident(
                    &mut ports,
                    &actor,
                    "incident-1",
                    &IncidentChange::Start {
                        expected_version: 1,
                        reason: "Triaging".into(),
                    },
                    "key-inc-start",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "investigating");
                assert_eq!(result["version"], 2);
                change_incident(
                    &mut ports,
                    &actor,
                    "incident-1",
                    &IncidentChange::Mitigate {
                        expected_version: 2,
                        reason: "Mitigating".into(),
                        root_cause: "Bad deploy".into(),
                        mitigation: "Rolled back".into(),
                    },
                    "key-inc-mitigate-1",
                )
                .await
                .unwrap();
                let row: (String, Option<String>) = sqlx::query_as(
                    "SELECT status,mitigated_by FROM support_incidents WHERE id='incident-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(row, ("mitigated".into(), Some("agent-user".into())));
                change_incident(
                    &mut ports,
                    &actor,
                    "incident-1",
                    &IncidentChange::Reject {
                        expected_version: 3,
                        reason: "Mitigation insufficient".into(),
                    },
                    "key-inc-reject-1",
                )
                .await
                .unwrap();
                let row: (String, Option<String>) = sqlx::query_as(
                    "SELECT status,mitigated_by FROM support_incidents WHERE id='incident-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(row, ("investigating".into(), None));
                change_incident(
                    &mut ports,
                    &actor,
                    "incident-1",
                    &IncidentChange::Mitigate {
                        expected_version: 4,
                        reason: "Mitigating again".into(),
                        root_cause: "Bad deploy".into(),
                        mitigation: "Rolled back plus fix".into(),
                    },
                    "key-inc-mitigate-2",
                )
                .await
                .unwrap();

                // Executor reviewer recheck: a plan built for the
                // manager fails at the guard SQL when committed by
                // an actor with no manager assignment witness.
                let snapshot = ports.incident(&actor, "incident-1").await.unwrap();
                let plan = match plan_change(
                    &manager,
                    &snapshot,
                    &IncidentChange::Close {
                        expected_version: snapshot.version,
                        reason: "Closing".into(),
                    },
                    NOW,
                )
                .unwrap()
                {
                    crate::domain::incident::IncidentPlan::Change(plan) => plan,
                    other => panic!("expected change plan, got {other:?}"),
                };
                let outsider = IncidentActor {
                    user_id: "requester-user".into(),
                    ..manager.clone()
                };
                let error = ports
                    .commit_change(&outsider, "key-inc-close-denied", &plan, &serde_json::json!({}))
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "INDEPENDENT_APPROVER_REQUIRED");
                assert_eq!(error.kind, FailureKind::Forbidden);
            }

            // Manager lifecycle: close -> reopen -> link ->
            // unlink -> reassign -> cancel.
            {
                let mut ports = PgIncidentPorts::new(&mut transaction, "a-manager", "support-role", NOW);
                let result = change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Close {
                        expected_version: 5,
                        reason: "Verified fixed".into(),
                    },
                    "key-inc-close-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "closed");
                change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Reopen {
                        expected_version: 6,
                        reason: "Regressed".into(),
                    },
                    "key-inc-reopen-1",
                )
                .await
                .unwrap();
                // Link the sales-order ticket, then unlink the
                // seeded ticket-1 link (two active -> one left).
                change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Link {
                        expected_version: 7,
                        reason: "Also affects order case".into(),
                        ticket_id: "ticket-sales".into(),
                        ticket_version: 1,
                    },
                    "key-inc-link-1",
                )
                .await
                .unwrap();
                let active: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM support_incident_tickets WHERE incident_id='incident-1' AND active",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(active, 2);
                change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Unlink {
                        expected_version: 8,
                        reason: "Not affected".into(),
                        ticket_id: "ticket-1".into(),
                    },
                    "key-inc-unlink-1",
                )
                .await
                .unwrap();
                let inactive: bool = sqlx::query_scalar(
                    "SELECT active FROM support_incident_tickets WHERE incident_id='incident-1' AND ticket_id='ticket-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert!(!inactive);
                // Application last-link guard refuses unlinking the
                // final active link before any write.
                let error = change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Unlink {
                        expected_version: 9,
                        reason: "Last link".into(),
                        ticket_id: "ticket-sales".into(),
                    },
                    "key-inc-unlink-last",
                )
                .await
                .unwrap_err();
                assert_eq!(error.code, "SUPPORT_INCIDENT_LAST_LINK");
                // Reassign then cancel; cancel writes no updated
                // notification.
                let result = change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Reassign {
                        expected_version: 9,
                        reason: "Handover".into(),
                        owner_id: "owner-user".into(),
                        due_date: "2027-02-01".into(),
                    },
                    "key-inc-reassign-1",
                )
                .await
                .unwrap();
                assert_eq!(result["version"], 10);
                let result = change_incident(
                    &mut ports,
                    &manager,
                    "incident-1",
                    &IncidentChange::Cancel {
                        expected_version: 10,
                        reason: "Duplicate".into(),
                    },
                    "key-inc-cancel-1",
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "cancelled");
                let notices: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM staff_notifications WHERE id='incident-notice-key-inc-cancel-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(notices, 0);
                let events: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM support_incident_events WHERE incident_id='incident-1'",
                )
                .fetch_one(&mut *ports.connection)
                .await
                .unwrap();
                assert_eq!(events, 10, "create + 9 change events");
            }

            // Executor CAS: a plan built on a stale snapshot fails
            // at the UPDATE guard after the row moved.
            {
                let mut ports = PgIncidentPorts::new(&mut transaction, "a-agent", "support-role", NOW);
                let mut stale = ports.incident(&actor, "incident-1").await.unwrap();
                stale.version = 1;
                stale.status = crate::domain::incident::IncidentStatus::Open;
                stale.owner_id = "agent-user".into();
                let plan = match plan_change(
                    &actor,
                    &stale,
                    &IncidentChange::Start {
                        expected_version: 1,
                        reason: "Stale plan".into(),
                    },
                    NOW,
                )
                .unwrap()
                {
                    crate::domain::incident::IncidentPlan::Change(plan) => plan,
                    other => panic!("expected change plan, got {other:?}"),
                };
                let error = ports
                    .commit_change(&actor, "key-inc-cas-stale", &plan, &serde_json::json!({}))
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "SUPPORT_INCIDENT_CHANGED");
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}

