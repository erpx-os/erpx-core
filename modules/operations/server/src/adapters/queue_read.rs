//! Operations-owned queue reads. Only `operations_queue_policies`,
//! `operations_exceptions` and `operations_exception_events` are read here.
//! Records source visibility, People labels, IAM and Workflow stay public ports
//! owned by their crates.
//!
//! Parity decisions (queue census, resolved against the retired TS
//! oracle at `2300bdda4^` `operations-exceptions.ts`):
//! - Candidates: TS silently truncates with `ORDER BY updated_at DESC
//!   LIMIT 200` before visibility filtering, so the SQL here keeps
//!   `LIMIT 200` (no 201st-row error) and callers truncate defensively
//!   to the same bound instead of failing the read.
//! - Policies/history: the TS reads carry no `LIMIT` and the TS
//!   application raises no count bound, so no count error is raised
//!   here either; the payload octet cap remains the bounded-read
//!   safety valve (as in the field workspace sibling).
//! - Field-only policy exclusion keeps the ARRAY containment form of
//!   the original TS literal (`<@ '["field_service_order"]'` guarded by
//!   `jsonb_typeof='array'` and non-empty). Stored-shape census: every
//!   writer serializes a deduped `Vec<String>` JSON array and every
//!   reader parses an array, so a scalar shape is never produced; the
//!   scalar form in the generated `RD_OPERATIONS_QUEUE_POLICIES` plan
//!   was a transcription error introduced when that plan was generated
//!   (its own commit removed the array literal) and never fires for
//!   array-stored rows, matching `fieldOnlyPolicy` (non-empty
//!   all-field array) and the outbox quarantine predicates.
use crate::application::queue_read::{OperationsReadFuture, OperationsReadRepository};
use crate::domain::queue_read::{
    MAX_EXCEPTIONS, OperationsEventRow, PersonOption, QueueException, WorkspaceData, read_limit,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("OPERATIONS_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("OPERATIONS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub async fn lock_operations_read_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE operations_queue_policies,operations_exceptions,operations_exception_events IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

async fn workspace_image(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<String, Error> {
    let value: Option<String> = sqlx::query_scalar(
        "WITH exceptions AS MATERIALIZED (SELECT * FROM operations_exceptions WHERE company_id=$1 AND source_kind<>'field_service_order' AND ($2::text IS NULL OR branch_id=$2) AND ($3::text IS NULL OR department_id=$3) ORDER BY updated_at DESC,id LIMIT 200),policies AS MATERIALIZED (SELECT * FROM operations_queue_policies WHERE company_id=$1 AND NOT (jsonb_typeof(source_kinds_json::jsonb)='array' AND source_kinds_json::jsonb<>'[]'::jsonb AND source_kinds_json::jsonb <@ '[\"field_service_order\"]'::jsonb) ORDER BY area,revision DESC,id),payload AS (SELECT jsonb_build_object('exceptions',coalesce((SELECT jsonb_agg(to_jsonb(exceptions) ORDER BY updated_at DESC,id) FROM exceptions),'[]'::jsonb),'policies',coalesce((SELECT jsonb_agg(to_jsonb(policies) ORDER BY area,revision DESC,id) FROM policies),'[]'::jsonb))::text value) SELECT CASE WHEN octet_length(value)<=2097152 THEN value END FROM payload",
    )
    .bind(company_id)
    .bind(branch_id)
    .bind(department_id)
    .fetch_one(c)
    .await?;
    value.ok_or_else(|| read_limit("The Operations queue exceeds its bounded read.").into())
}

async fn history_image(c: &mut PgConnection, exception_id: &str) -> Result<String, Error> {
    let value: Option<String> = sqlx::query_scalar(
        "WITH events AS MATERIALIZED (SELECT * FROM operations_exception_events WHERE exception_id=$1 ORDER BY version,id),payload AS (SELECT coalesce(jsonb_agg(to_jsonb(events) ORDER BY version,id),'[]'::jsonb)::text value FROM events) SELECT CASE WHEN octet_length(value)<=2097152 THEN value END FROM payload",
    )
    .bind(exception_id)
    .fetch_one(c)
    .await?;
    value.ok_or_else(|| read_limit("The Operations history exceeds its bounded read.").into())
}

pub async fn read_operations_workspace(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<WorkspaceData, Error> {
    serializable(c).await?;
    lock_operations_read_sources(c).await?;
    let image = workspace_image(c, company_id, branch_id, department_id).await?;
    let mut data: WorkspaceData = serde_json::from_str(&image).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "OPERATIONS_READ_INVALID",
            "The Operations queue could not be read.",
        )
    })?;
    // TS parity: candidates truncate silently at 200 (the SQL LIMIT
    // above already bounds this image; truncate defensively rather
    // than failing). Policies carry no TS limit or count bound.
    data.exceptions.truncate(MAX_EXCEPTIONS);
    Ok(data)
}

fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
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

/// Inherent workspace recipient roster: executes the Identity Access
/// registered plan `pc_operations_workspace_candidates` verbatim on the
/// caller's serializable unit (the TS workspace
/// `readOperationsWorkspaceCandidatespoliciespeople3` read): DISTINCT
/// users with a currently-active assignment and principal and an active,
/// unmerged people row, `COALESCE(legal_name, user_id)`, ordered by
/// name. Binds `[company_id, now, now]` exactly as the TS application
/// sends. No assignment scope or role-permission filter is applied by
/// the plan itself (selection currency only), matching the oracle.
pub async fn read_operations_queue_people(
    c: &mut PgConnection,
    company_id: &str,
    now: i64,
) -> Result<Vec<PersonOption>, Error> {
    serializable(c).await?;
    let plan = erpx_identity_access_server::public::control_read_plan::plan(
        "pc_operations_workspace_candidates",
        &[
            Value::String(company_id.to_owned()),
            Value::from(now),
            Value::from(now),
        ],
    )
    .map_err(PgTransactionError::Business)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(plan.sql)));
    for value in &plan.values {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
            Value::Bool(flag) => query.bind(*flag),
            _ => query.bind(None::<String>),
        };
    }
    let rows = query.fetch_all(&mut *c).await?;
    rows.into_iter()
        .map(|row| {
            Ok(PersonOption {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
            })
        })
        .collect()
}

pub const EXCEPTION_BY_ID_SQL: &str = "WITH e AS MATERIALIZED (SELECT * FROM operations_exceptions WHERE id=$1 AND company_id=$2 AND source_kind<>'field_service_order' AND ($3::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR department_id=$4)),payload AS (SELECT to_jsonb(e)::text value FROM e) SELECT CASE WHEN octet_length(value)<=2097152 THEN value END FROM payload";

pub async fn read_operations_exception_by_id(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    exception_id: &str,
) -> Result<Option<QueueException>, Error> {
    serializable(c).await?;
    lock_operations_read_sources(c).await?;
    let image: Option<Option<String>> = sqlx::query_scalar(EXCEPTION_BY_ID_SQL)
        .bind(exception_id)
        .bind(company_id)
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(c)
        .await?;
    match image {
        Some(Some(raw)) => {
            let row: QueueException = serde_json::from_str(&raw).map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "OPERATIONS_READ_INVALID",
                    "The Operations exception could not be read.",
                )
            })?;
            Ok(Some(row))
        }
        Some(None) => {
            Err(read_limit("The Operations exception exceeds its bounded read.").into())
        }
        None => Ok(None),
    }
}

pub async fn read_operations_history(
    c: &mut PgConnection,
    exception_id: &str,
) -> Result<Vec<OperationsEventRow>, Error> {
    serializable(c).await?;
    lock_operations_read_sources(c).await?;
    let image = history_image(c, exception_id).await?;
    // TS parity: history reads carry no LIMIT or count bound; the
    // payload octet cap in history_image remains the bound.
    let rows: Vec<OperationsEventRow> = serde_json::from_str(&image).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "OPERATIONS_READ_INVALID",
            "The Operations history could not be read.",
        )
    })?;
    Ok(rows)
}

/// SQL repository adapter bound to the caller's retained serializable unit.
pub struct PgOperationsRead<'a> {
    connection: &'a mut PgConnection,
}
impl<'a> PgOperationsRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}
impl OperationsReadRepository for PgOperationsRead<'_> {
    type Error = Error;
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }
    fn workspace<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsReadFuture<'a, WorkspaceData, Self::Error> {
        Box::pin(async move {
            read_operations_workspace(self.connection, company_id, branch_id, department_id).await
        })
    }
    fn history<'a>(
        &'a mut self,
        exception_id: &'a str,
    ) -> OperationsReadFuture<'a, Vec<OperationsEventRow>, Self::Error> {
        Box::pin(async move { read_operations_history(self.connection, exception_id).await })
    }
    fn exception<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        exception_id: &'a str,
    ) -> OperationsReadFuture<'a, Option<QueueException>, Self::Error> {
        Box::pin(async move {
            read_operations_exception_by_id(
                self.connection,
                company_id,
                branch_id,
                department_id,
                exception_id,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exception_by_id_sql_is_scoped_and_unbounded_by_list_limit() {
        assert!(EXCEPTION_BY_ID_SQL.contains("id=$1"), "{}", EXCEPTION_BY_ID_SQL);
        assert!(
            EXCEPTION_BY_ID_SQL.contains("company_id=$2"),
            "{}",
            EXCEPTION_BY_ID_SQL
        );
        assert!(
            EXCEPTION_BY_ID_SQL.contains("source_kind<>'field_service_order'"),
            "{}",
            EXCEPTION_BY_ID_SQL
        );
        assert!(
            EXCEPTION_BY_ID_SQL.contains("branch_id=$3"),
            "{}",
            EXCEPTION_BY_ID_SQL
        );
        assert!(
            EXCEPTION_BY_ID_SQL.contains("department_id=$4"),
            "{}",
            EXCEPTION_BY_ID_SQL
        );
        assert!(!EXCEPTION_BY_ID_SQL.contains("LIMIT"));
    }
}
