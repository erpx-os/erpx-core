//! PostgreSQL execution for the Slice 1 calendar announcement commands,
//! the Slice 2 invitation-response commands, the Slice 3 appointment
//! lifecycle commands, and the manual purchase boundary plans they run
//! inside.
//!
//! Every statement here is byte-identical to the retained Work owner
//! port it replaces, re-executed on the Holding connection the calendar
//! backend opens (the same discipline as `calendar_read_pg`):
//! - row writes: `wp_cal_announcement_dates/upsert/status` and
//!   `wp_cal_history_insert` from
//!   `modules/work-projection/server/src/adapters/owner_write_postgres.rs`;
//! - receipt ledger: the `wp_cal_command_receipt` writer in the same
//!   file (receipt + audit + outbox in the caller's transaction);
//! - boundary plans: the `WP_RD_CALENDAR_*` / `WP_LOCK_CALENDAR_*` kinds
//!   from `modules/work-projection/server/src/domain/
//!   native_read_registry.rs`, the queued-authority share locks from
//!   identity-access / organization / people-payroll, and the
//!   scheduled-feature locks from PMS / platform-administration. `$n`
//!   is the only translation from their `?` placeholders.
//!
//! No SQL shape is invented here; the application service composes
//! these facts in the retained dispatch order.
use crate::application::calendar::{
    CalendarActor, CalendarNode, CalendarStoreError, CalendarWritePort,
    CalendarWritePortFuture, EligiblePerson, HistoryInsert, PreparationTaskRow,
    StoredReceipt,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};

pub(crate) type WriteError = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CALENDAR_COMMAND_UNAVAILABLE",
        "The native calendar command is not available.",
    )
}

// ---------------------------------------------------------------------------
// Announcement row writes (owner_write_postgres verbatim).
// ---------------------------------------------------------------------------

const ANNOUNCEMENT_DATES_SQL: &str = "UPDATE calendar_announcements SET start_date=$1,end_date=$2,version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5";
const ANNOUNCEMENT_UPSERT_SQL: &str = "INSERT INTO calendar_announcements(id,company_id,branch_id,department_id,title,content,start_date,end_date,status,version,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(id) DO UPDATE SET branch_id=excluded.branch_id,department_id=excluded.department_id,title=excluded.title,content=excluded.content,start_date=excluded.start_date,end_date=excluded.end_date,version=excluded.version,updated_at=excluded.updated_at";
const ANNOUNCEMENT_STATUS_SQL: &str = "UPDATE calendar_announcements SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4";
const HISTORY_INSERT_SQL: &str = "INSERT INTO calendar_history(id,company_id,source,record_id,action,actor_id,version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";

pub(crate) async fn announcement_dates(
    connection: &mut PgConnection,
    start_date: &str,
    end_date: &str,
    now: i64,
    id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(ANNOUNCEMENT_DATES_SQL)
        .bind(start_date)
        .bind(end_date)
        .bind(now)
        .bind(id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn announcement_upsert(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    title: &str,
    content: &str,
    start_date: &str,
    end_date: &str,
    status: &str,
    version: i64,
    created_by: &str,
    created_at: i64,
    now: i64,
) -> Result<(), WriteError> {
    sqlx::query(ANNOUNCEMENT_UPSERT_SQL)
        .bind(id)
        .bind(company_id)
        .bind(branch_id)
        .bind(department_id)
        .bind(title)
        .bind(content)
        .bind(start_date)
        .bind(end_date)
        .bind(status)
        .bind(version)
        .bind(created_by)
        .bind(created_at)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn announcement_status(
    connection: &mut PgConnection,
    status: &str,
    now: i64,
    id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(ANNOUNCEMENT_STATUS_SQL)
        .bind(status)
        .bind(now)
        .bind(id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn history_insert(
    connection: &mut PgConnection,
    insert: HistoryInsert<'_>,
) -> Result<(), WriteError> {
    let HistoryInsert {
        key,
        company_id,
        source,
        record_id,
        action,
        actor_id,
        version,
        now,
    } = insert;
    let digest =
        Sha256::digest(format!("{key}|calendar.{action}|{record_id}|{version}").as_bytes());
    let id = format!(
        "history-{}",
        digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    sqlx::query(HISTORY_INSERT_SQL)
        .bind(&id)
        .bind(company_id)
        .bind(source)
        .bind(record_id)
        .bind(action)
        .bind(actor_id)
        .bind(version)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Command receipt ledger (owner_write `wp_cal_command_receipt` verbatim).
// ---------------------------------------------------------------------------

fn receipt_company(authority_json: Option<&str>) -> Option<String> {
    authority_json
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|value| {
            value
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
}

/// The retained replay read: one receipt row by command key.
pub(crate) async fn replay_receipt(
    connection: &mut PgConnection,
    key: &str,
) -> Result<Option<StoredReceipt>, WriteError> {
    let row = sqlx::query(
        "SELECT request_hash,result_json,authority_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
    )
    .bind(key)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let request_hash: String = row.try_get(0)?;
    let authority_json: Option<String> = row.try_get(2)?;
    let company = receipt_company(authority_json.as_deref());
    if crate::adapters::command_ledger::legacy_receipt(&request_hash, company.as_deref()) {
        sqlx::query("DELETE FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        return Ok(None);
    }
    Ok(Some(StoredReceipt {
        request_hash,
        result_json: row.try_get(1)?,
    }))
}

/// The `WP_RD_CALENDAR_COMMAND_RECEIPT` probe the manual boundary uses
/// to pick the `history` purchase purpose on a replay.
pub(crate) async fn calendar_receipt_exists(
    connection: &mut PgConnection,
    key: &str,
    actor_id: &str,
    operation: &str,
    record_id: &str,
    company_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM command_receipts WHERE command_id=$1 AND actor_id=$2 AND operation=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(actor_id)
    .bind(operation)
    .bind(record_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(found.is_some())
}

/// The retained roster-boundary replay probe
/// (`people_payroll_rd_command_receipt_prior`): same literal and
/// `[command_id, operation, actor_id, company_id]` binds the TS
/// roster purchase transaction uses to pick the `history` purpose.
/// Unlike [`calendar_receipt_exists`] it carries no record id.
pub(crate) async fn command_receipt_prior(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *connection)
    .await?;
    Ok(found.is_some())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn write_command_receipt(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    assignment_id: &str,
    request_hash: &str,
    record_id: &str,
    result_json: &str,
    authority_json: &str,
    version: i64,
    now: i64,
) -> Result<(), WriteError> {
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result_json)
    .bind(now)
    .bind(authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("wp-cal-audit-{key}"))
    .bind(key)
    .bind(actor_id)
    .bind(assignment_id)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(version)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("wp-cal-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(version)
    .bind(result_json)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Manual purchase boundary plans (native_read_registry verbatim, $?->$n).
// ---------------------------------------------------------------------------

const ANNOUNCEMENT_AUTHORITY_SQL: &str = "SELECT company_id,branch_id,department_id,created_by FROM calendar_announcements WHERE id=$1 AND company_id=$2";
const ANNOUNCEMENT_VERSION_SQL: &str =
    "SELECT version FROM calendar_announcements WHERE id=$1 AND company_id=$2";
const ANNOUNCEMENT_IMAGE_SQL: &str = "SELECT to_jsonb(row)::text image FROM calendar_announcements row WHERE id=$1 AND company_id=$2";
const ROLE_PUBLISH_SQL: &str =
    "SELECT iam_role_allows($1,$2,'calendar.announcements.publish') allowed";
const MANUAL_RELEASE_SQL: &str =
    "SELECT TRUE allowed FROM (SELECT $1::text company_id) calendar_release";
const LOCK_MANUAL_SOURCES_SQL: &str = "LOCK TABLE calendar_appointments,calendar_announcements,calendar_appointment_participants,calendar_attendees,calendar_series,calendar_occurrence_exceptions,calendar_occurrence_responses,calendar_reminder_deliveries,calendar_history,calendar_reminder_execution_authorizations IN SHARE ROW EXCLUSIVE MODE";
const LOCK_QUEUED_IDENTITY_SQL: &str = "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE";
const LOCK_QUEUED_ORG_SQL: &str =
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE";
const LOCK_QUEUED_PEOPLE_SQL: &str = "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE";
const LOCK_SCHEDULED_FEATURE_SQL: &str = "LOCK TABLE company_feature_rollouts IN SHARE MODE";
const LOCK_SCHEDULED_RELEASE_SQL: &str = "LOCK TABLE company_release_acceptances,company_release_gate_reviews,company_release_revisions,company_legal_release_revisions,engineering_verification_contexts IN SHARE MODE";
const ORG_NODES_SQL: &str = "SELECT id,parent_id \"parentId\",display_name name,kind,branch_id \"branchId\" FROM organization_nodes WHERE company_id=$1 ORDER BY id LIMIT 5001";
const ROLE_ALLOWS_SQL: &str = "SELECT 1 WHERE iam_role_allows($1,$2,$3)";

const ROSTER_ASSIGNMENT_AUTHORITY_SQL: &str = "SELECT id FROM assignments WHERE id=$1 AND user_id=$2 AND role=$3 AND company_id=$4 AND valid_from<=$5 AND valid_until>$6 AND revoked_at IS NULL AND ($7::text IS NULL OR branch_id IS NULL OR branch_id=$8) FOR SHARE";
const ACTOR_SCOPE_SQL: &str = "SELECT 1 FROM (SELECT $1::text company_id,$2::text branch_id,$3::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=workforce_actor_scope.company_id AND ($7::integer IS NULL OR g.version=$8) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND ($9::integer IS NULL OR role.published_revision=$10))) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$11 AND company_id=$12 AND user_id=$13) AND ($14::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=$15 AND user_id=$16),0)=$17) AND ($18::bigint IS NULL OR $19::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const ACTOR_SCOPE_CONTEXT_SQL: &str = "SELECT 1 FROM (SELECT $1::text company_id,$2::text branch_id,$3::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=workforce_actor_scope.company_id AND ($7::integer IS NULL OR g.version=$8) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND ($9::integer IS NULL OR role.published_revision=$10))) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$11 AND company_id=$12 AND user_id=$13) AND ($14::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=$15 AND user_id=$16),0)=$17) AND ($18::bigint IS NULL OR $19::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=$20 AND c.company_id=$21 AND c.user_id=$22 AND c.assignment_id=$23 AND c.revision=$24 AND c.assignment_version=$25 AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";

/// The retained `calendarManualSourceReadLocks` set, in retained order:
/// Company purchase fence, the manual-source share locks, the queued
/// command authority locks, then the scheduled-feature locks (the
/// retained TS takes the scheduled locks only in production). The
/// Company fence's trailing grant-row share lock runs with the fence
/// itself in the native Commercial port
/// (`lock_company_purchase_read_sources`), before the manual locks
/// rather than after them; the acquired set is identical and every
/// lock precedes any snapshot read.
pub(crate) async fn lock_calendar_manual_sources(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<(), WriteError> {
    erpx_commercial_server::public::purchases::lock_purchase_read_sources(connection).await?;
    erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_read_sources(
        connection, company,
    )
    .await?;
    for sql in [
        LOCK_MANUAL_SOURCES_SQL,
        LOCK_QUEUED_IDENTITY_SQL,
        LOCK_QUEUED_ORG_SQL,
        LOCK_QUEUED_PEOPLE_SQL,
    ] {
        sqlx::query(sql).execute(&mut *connection).await?;
    }
    if std::env::var("NODE_ENV").as_deref() == Ok("production") {
        for sql in [LOCK_SCHEDULED_FEATURE_SQL, LOCK_SCHEDULED_RELEASE_SQL] {
            sqlx::query(sql).execute(&mut *connection).await?;
        }
    }
    Ok(())
}

/// The retained `current()` actor-scope plan
/// (`WP_RD_CALENDAR_ACTOR_SCOPE[_CONTEXT]`): the selected assignment
/// must still be current for the given company/branch/department
/// frame. The context variant runs when the actor carries verified
/// authority facts; missing context facts fail closed unavailable
/// instead of silently downgrading to the plain scope plan.
pub(crate) async fn require_actor_scope(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<(), WriteError> {
    let frame: [Option<&str>; 3] = [Some(company_id), branch_id, department_id];
    let assignment_version = actor.assignment_version;
    let role_revision = actor.role_revision;
    let identity_version = actor.identity_version;
    let emergency_until = actor.emergency_until;
    let query = if actor.authority {
        let (Some(session_id), Some(revision), Some(assignment_version)) = (
            actor.session_id.as_deref(),
            actor.revision,
            actor.assignment_version,
        ) else {
            return Err(unavailable().into());
        };
        sqlx::query_scalar::<_, i32>(ACTOR_SCOPE_CONTEXT_SQL)
            .bind(frame[0])
            .bind(frame[1])
            .bind(frame[2])
            .bind(actor.assignment_id.as_deref())
            .bind(&actor.user_id)
            .bind(actor.role.as_deref())
            .bind(assignment_version)
            .bind(assignment_version)
            .bind(role_revision)
            .bind(role_revision)
            .bind(session_id)
            .bind(frame[0])
            .bind(&actor.user_id)
            .bind(identity_version)
            .bind(frame[0])
            .bind(&actor.user_id)
            .bind(identity_version)
            .bind(emergency_until)
            .bind(emergency_until)
            .bind(session_id)
            .bind(frame[0])
            .bind(&actor.user_id)
            .bind(actor.assignment_id.as_deref())
            .bind(revision)
            .bind(assignment_version)
    } else {
        sqlx::query_scalar::<_, i32>(ACTOR_SCOPE_SQL)
            .bind(frame[0])
            .bind(frame[1])
            .bind(frame[2])
            .bind(actor.assignment_id.as_deref())
            .bind(&actor.user_id)
            .bind(actor.role.as_deref())
            .bind(assignment_version)
            .bind(assignment_version)
            .bind(role_revision)
            .bind(role_revision)
            .bind(actor.session_id.as_deref())
            .bind(frame[0])
            .bind(&actor.user_id)
            .bind(identity_version)
            .bind(frame[0])
            .bind(&actor.user_id)
            .bind(identity_version)
            .bind(emergency_until)
            .bind(emergency_until)
    };
    let found: Option<i32> = query.fetch_optional(&mut *connection).await?;
    if found.is_none() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "CALENDAR_AUTHORITY_CHANGED",
            "Choose a current Calendar account, Company and role.",
        )
        .into());
    }
    Ok(())
}

/// The retained `ready()` manual-release plan. The plan currently
/// answers TRUE for every Company, but it executes verbatim so a
/// future release gate applies without a code change.
pub(crate) async fn require_manual_release(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<(), WriteError> {
    let allowed: bool = sqlx::query_scalar(MANUAL_RELEASE_SQL)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?
        .unwrap_or(false);
    if !allowed {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FEATURE_COMING_SOON",
            "Manual Work Calendar is not released for this Company.",
        )
        .into());
    }
    Ok(())
}

/// The retained roster current-authority lock-read
/// (`pp_lock_roster_assignment_authority`, native_lock_sql.rs
/// verbatim, `?`->$n): the selected assignment must still be valid
/// for the actor's user, role, Company and Branch frame at `now`;
/// the `FOR SHARE` lock pins the row for the unit. The retained
/// guard batch that follows the lock-read in TS
/// (`workContextGuards`, `iamMutationGuards`,
/// `clearWorkflowCommandAssertions`) has no native writer; the
/// lock-read executes verbatim, exactly as the manual boundary
/// runs its scope plan (see `run_manual_boundary`).
pub(crate) async fn require_roster_assignment_authority(
    connection: &mut PgConnection,
    actor: &CalendarActor,
    company_id: &str,
    now: i64,
) -> Result<(), WriteError> {
    let found = sqlx::query(ROSTER_ASSIGNMENT_AUTHORITY_SQL)
        .bind(actor.assignment_id.as_deref())
        .bind(&actor.user_id)
        .bind(actor.role.as_deref())
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(actor.branch_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
    if found.is_none() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ROSTER_ACCESS_CHANGED",
            "Choose a current roster assignment.",
        )
        .into());
    }
    Ok(())
}

/// The retained post-dispatch `pp_tx_constraints_immediate` step:
/// deferred constraints settle before the authority recheck.
pub(crate) async fn set_constraints_immediate(
    connection: &mut PgConnection,
) -> Result<(), WriteError> {
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// The retained announcement record-authority row, or `None` outside
/// the actor's Company.
pub(crate) async fn announcement_authority(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<(String, Option<String>, Option<String>)>, WriteError> {
    let row = sqlx::query(ANNOUNCEMENT_AUTHORITY_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok((
            row.try_get("company_id")?,
            row.try_get("branch_id")?,
            row.try_get("department_id")?,
        ))
    })
    .transpose()
}

/// The retained role-publish plan (`WP_RD_CALENDAR_ROLE_PUBLISH`).
pub(crate) async fn role_publish_allowed(
    connection: &mut PgConnection,
    role: Option<&str>,
    company_id: &str,
) -> Result<bool, WriteError> {
    let allowed: bool = sqlx::query_scalar(ROLE_PUBLISH_SQL)
        .bind(role)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?
        .unwrap_or(false);
    Ok(allowed)
}

/// The retained `needPermission` database half
/// (`pc_role_allows_query`): the actor's current role must allow the
/// permission in IAM policy.
pub(crate) async fn role_allows(
    connection: &mut PgConnection,
    role: Option<&str>,
    company_id: &str,
    permission: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(ROLE_ALLOWS_SQL)
        .bind(role)
        .bind(company_id)
        .bind(permission)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// The retained boundary version re-read (`WP_RD_CALENDAR_
/// ANNOUNCEMENT_VERSION`): the stored version after the command ran.
pub(crate) async fn announcement_version(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<i64>, WriteError> {
    let version: Option<i32> = sqlx::query_scalar(ANNOUNCEMENT_VERSION_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(version.map(i64::from))
}

/// The retained boundary image re-read (`WP_RD_CALENDAR_
/// ANNOUNCEMENT_IMAGE`): the full stored row image as text.
pub(crate) async fn announcement_image(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<String>, WriteError> {
    let image: Option<String> = sqlx::query_scalar(ANNOUNCEMENT_IMAGE_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(image)
}

/// The retained calendar-access organization node list
/// (`calendar_access_organization_nodes`, LIMIT 5001 behind the
/// caller's 5000-node calendar limit).
pub(crate) async fn organization_nodes(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<Vec<CalendarNode>, WriteError> {
    let rows = sqlx::query(ORG_NODES_SQL)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut nodes = Vec::with_capacity(rows.len());
    for row in &rows {
        nodes.push(CalendarNode {
            id: row.try_get("id")?,
            parent_id: row.try_get("parentId")?,
            name: row.try_get("name")?,
            kind: row.try_get("kind")?,
            branch_id: row.try_get("branchId")?,
        });
    }
    Ok(nodes)
}

// ---------------------------------------------------------------------------
// Slice 2 invitation-response writes (owner_write_postgres verbatim).
// ---------------------------------------------------------------------------

const OCCURRENCE_RESPONSE_UPSERT_SQL: &str = "INSERT INTO calendar_occurrence_responses(company_id,appointment_id,occurrence_key,user_id,response,responded_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(appointment_id,occurrence_key,user_id) DO UPDATE SET response=excluded.response,responded_at=excluded.responded_at";
const ATTENDEE_RESPONSE_UPDATE_SQL: &str = "UPDATE calendar_attendees SET response=$1,response_at=$2 WHERE company_id=$3 AND appointment_id=$4 AND user_id=$5";
const ATTENDEE_REMINDER_UPDATE_SQL: &str = "UPDATE calendar_attendees SET reminder_minutes=$1 WHERE company_id=$2 AND appointment_id=$3 AND user_id=$4 RETURNING user_id";
const REMINDER_DELIVERY_DELETE_SQL: &str = "DELETE FROM calendar_reminder_deliveries WHERE company_id=$1 AND appointment_id=$2 AND user_id=$3 AND delivered_at IS NULL";
const APPOINTMENT_VERSION_BUMP_SQL: &str = "UPDATE calendar_appointments SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3";

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) async fn occurrence_response_upsert(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    occurrence_key: &str,
    user_id: &str,
    response: &str,
    now: i64,
) -> Result<(), WriteError> {
    sqlx::query(OCCURRENCE_RESPONSE_UPSERT_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(occurrence_key)
        .bind(user_id)
        .bind(response)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn attendee_response_update(
    connection: &mut PgConnection,
    response: &str,
    now: i64,
    company_id: &str,
    appointment_id: &str,
    user_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(ATTENDEE_RESPONSE_UPDATE_SQL)
        .bind(response)
        .bind(now)
        .bind(company_id)
        .bind(appointment_id)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// The retained reminder update returning the attendee row's user id:
/// `None` is the dispatch 403 gate (actor is not an attendee).
pub(crate) async fn attendee_reminder_update(
    connection: &mut PgConnection,
    minutes: Option<i64>,
    company_id: &str,
    appointment_id: &str,
    user_id: &str,
) -> Result<Option<String>, WriteError> {
    let row = sqlx::query(ATTENDEE_REMINDER_UPDATE_SQL)
        .bind(minutes)
        .bind(company_id)
        .bind(appointment_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(Some(row.try_get::<String, _>("user_id")?)),
        None => Ok(None),
    }
}

pub(crate) async fn reminder_delivery_delete(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    user_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(REMINDER_DELIVERY_DELETE_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(user_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn appointment_version_bump(
    connection: &mut PgConnection,
    now: i64,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(APPOINTMENT_VERSION_BUMP_SQL)
        .bind(now)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Slice 2 boundary plans (native_read_registry verbatim, $?->$n).
// ---------------------------------------------------------------------------

const APPOINTMENT_AUTHORITY_SQL: &str = "SELECT company_id,branch_id,department_id,created_by,organizer_person_id FROM calendar_appointments WHERE id=$1 AND company_id=$2";
const INVITED_ATTENDEE_SQL: &str = "SELECT 1 FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3";
const APPOINTMENT_VERSION_SQL: &str =
    "SELECT version FROM calendar_appointments WHERE id=$1 AND company_id=$2";
const APPOINTMENT_IMAGE_SQL: &str = r#"SELECT jsonb_build_object('record',to_jsonb(row),
 'attendees',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.user_id) FROM calendar_attendees a WHERE a.appointment_id=row.id AND a.company_id=row.company_id),
 'participants',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.person_id) FROM calendar_appointment_participants p WHERE p.appointment_id=row.id AND p.company_id=row.company_id),
 'series',(SELECT to_jsonb(s) FROM calendar_series s WHERE s.appointment_id=row.id AND s.company_id=row.company_id),
 'exceptions',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.occurrence_key) FROM calendar_occurrence_exceptions e WHERE e.appointment_id=row.id AND e.company_id=row.company_id),
 'responses',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.occurrence_key,r.user_id) FROM calendar_occurrence_responses r WHERE r.appointment_id=row.id AND r.company_id=row.company_id))::text image FROM calendar_appointments row WHERE id=$1 AND company_id=$2"#;
const REMINDER_RECIPIENT_SQL: &str = "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL AND t.user_id=$3";
const REMINDER_AUTHORIZATION_INSERT_SQL: &str = "INSERT INTO calendar_reminder_execution_authorizations(command_id,appointment_id,recipient_id,company_id,actor_id,assignment_id,action,authority_json,source_hash,source_version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)";

/// The retained appointment record-authority row:
/// `(company_id, branch_id, department_id, created_by, organizer_person_id)`.
pub(crate) async fn appointment_authority(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<(String, Option<String>, Option<String>, String, Option<String>)>, WriteError>
{
    let row = sqlx::query(APPOINTMENT_AUTHORITY_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok((
            row.try_get("company_id")?,
            row.try_get("branch_id")?,
            row.try_get("department_id")?,
            row.try_get("created_by")?,
            row.try_get("organizer_person_id")?,
        ))
    })
    .transpose()
}

/// The retained invited-attendee probe (`WP_RD_CALENDAR_INVITED_ATTENDEE`).
pub(crate) async fn invited_attendee_exists(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(INVITED_ATTENDEE_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// The retained boundary version re-read (`WP_RD_CALENDAR_APPOINTMENT_VERSION`).
pub(crate) async fn appointment_version(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<i64>, WriteError> {
    let version: Option<i32> = sqlx::query_scalar(APPOINTMENT_VERSION_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(version.map(i64::from))
}

/// The retained boundary image re-read (`WP_RD_CALENDAR_APPOINTMENT_IMAGE`).
pub(crate) async fn appointment_image(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<String>, WriteError> {
    let image: Option<String> = sqlx::query_scalar(APPOINTMENT_IMAGE_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(image)
}

/// The single-recipient reminder capture row
/// (`WP_RD_CALENDAR_REMINDER_RECIPIENT`): `(user_id, version)` for the
/// actor's own scheduled attendee row with a reminder set.
pub(crate) async fn reminder_recipient(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
    user_id: &str,
) -> Result<Option<(String, i64)>, WriteError> {
    let row = sqlx::query(REMINDER_RECIPIENT_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok((
            row.try_get::<String, _>("user_id")?,
            i64::from(row.try_get::<i32, _>("version")?),
        ))
    })
    .transpose()
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn reminder_authorization_insert(
    connection: &mut PgConnection,
    command_id: &str,
    appointment_id: &str,
    recipient_id: &str,
    company_id: &str,
    actor_id: &str,
    assignment_id: &str,
    action: &str,
    authority_json: &str,
    source_hash: &str,
    source_version: i64,
    created_at: i64,
) -> Result<(), WriteError> {
    sqlx::query(REMINDER_AUTHORIZATION_INSERT_SQL)
        .bind(command_id)
        .bind(appointment_id)
        .bind(recipient_id)
        .bind(company_id)
        .bind(actor_id)
        .bind(assignment_id)
        .bind(action)
        .bind(authority_json)
        .bind(source_hash)
        .bind(source_version)
        .bind(created_at)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Calendar inbox notice publish (`inbox_write.rs` literals verbatim).
// ---------------------------------------------------------------------------

const INBOX_EVENT_INSERT_SQL: &str = "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING";
const INBOX_EVENT_BY_KEY_SQL: &str = "SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2";
const INBOX_DELIVERY_INSERT_SQL: &str = "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING";

/// Generalized `publishInboxEvent` for a calendar notice: insert the
/// event (`ON CONFLICT(company_id,event_key) DO NOTHING`, so a retried
/// transaction converges), read it back by key, then insert one
/// delivery per distinct recipient. The existing Rust inbox publisher
/// hardcodes `notice`/`1`, so these caller binds are used instead:
/// `source_type='calendar_appointment'`, `category='calendar'`, the
/// real source version. Event and delivery ids are derived
/// deterministically from the event key (the `history_insert`
/// precedent) instead of retained random UUIDs.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn publish_calendar_notice(
    connection: &mut PgConnection,
    company_id: &str,
    event_key: &str,
    source_id: &str,
    source_version: i64,
    actor_user_id: &str,
    preview: &str,
    recipient_ids: &[String],
    source_type: &str,
    now: i64,
) -> Result<(), WriteError> {
    let event_id = format!(
        "calendar-inbox-event-{}",
        sha256_hex(&format!("{event_key}|inbox-event"))
    );
    sqlx::query(INBOX_EVENT_INSERT_SQL)
        .bind(&event_id)
        .bind(company_id)
        .bind(event_key)
        .bind(source_type)
        .bind(source_id)
        .bind(source_version)
        .bind(actor_user_id)
        .bind("calendar")
        .bind(preview)
        .bind(now)
        .execute(&mut *connection)
        .await?;
    let stored: Option<String> = sqlx::query_scalar(INBOX_EVENT_BY_KEY_SQL)
        .bind(company_id)
        .bind(event_key)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(stored) = stored else {
        return Err(unavailable().into());
    };
    let mut delivered: Vec<&str> = Vec::new();
    for recipient in recipient_ids {
        if delivered.contains(&recipient.as_str()) {
            continue;
        }
        delivered.push(recipient.as_str());
        let delivery_id = format!(
            "calendar-inbox-delivery-{}",
            sha256_hex(&format!("{event_key}|inbox-delivery|{recipient}"))
        );
        sqlx::query(INBOX_DELIVERY_INSERT_SQL)
            .bind(&delivery_id)
            .bind(&stored)
            .bind(company_id)
            .bind(recipient.as_str())
            .bind(now)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Slice 3 appointment-lifecycle writes (owner_write_postgres verbatim).
// ---------------------------------------------------------------------------

const OCCURRENCE_EXCEPTION_UPSERT_SQL: &str = "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,start_local,end_local) VALUES($1,$2,$3,$4,$5) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET start_local=excluded.start_local,end_local=excluded.end_local,cancelled=false,version=calendar_occurrence_exceptions.version+1";
const SERIES_UNTIL_SQL: &str = "UPDATE calendar_series SET end_kind='until',until_date=$1,occurrence_count=NULL,version=version+1 WHERE appointment_id=$2";
const APPOINTMENT_CLONE_SQL: &str = "INSERT INTO calendar_appointments(id,company_id,branch_id,department_id,organizer_person_id,title,description,starts_at,ends_at,timezone,location,meeting_url,private,guests,status,version,created_by,created_at,updated_at,all_day,start_date,end_date) SELECT $1,company_id,branch_id,department_id,organizer_person_id,title,description,$2,$3,$4,location,meeting_url,private,guests,status,1,created_by,$5,$6,$7,$8,$9 FROM calendar_appointments WHERE id=$10 AND company_id=$11";
const SERIES_INSERT_SQL: &str = "INSERT INTO calendar_series(appointment_id,company_id,frequency,interval_count,weekdays,end_kind,occurrence_count,until_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
const ATTENDEE_CLONE_SQL: &str = "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes) SELECT company_id,$1,user_id,person_id,attendance,CASE WHEN attendance='organizer' THEN 'accepted' ELSE 'pending' END,reminder_minutes FROM calendar_attendees WHERE appointment_id=$2 AND company_id=$3";
const PARTICIPANT_CLONE_SQL: &str = "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) SELECT company_id,$1,person_id FROM calendar_appointment_participants WHERE appointment_id=$2 AND company_id=$3";
const APPOINTMENT_UPDATE_SQL: &str = "UPDATE calendar_appointments SET starts_at=$1,ends_at=$2,timezone=$3,start_date=$4,end_date=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8";
const APPOINTMENT_UPSERT_SQL: &str = "INSERT INTO calendar_appointments(id,company_id,branch_id,department_id,organizer_person_id,title,description,starts_at,ends_at,timezone,location,meeting_url,private,guests,status,version,created_by,created_at,updated_at,all_day,start_date,end_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14::jsonb,'scheduled',$15,$16,$17,$18,$19,$20,$21) ON CONFLICT(id) DO UPDATE SET branch_id=excluded.branch_id,department_id=excluded.department_id,organizer_person_id=excluded.organizer_person_id,title=excluded.title,description=excluded.description,starts_at=excluded.starts_at,ends_at=excluded.ends_at,timezone=excluded.timezone,location=excluded.location,meeting_url=excluded.meeting_url,private=excluded.private,guests=excluded.guests,version=excluded.version,updated_at=excluded.updated_at,all_day=excluded.all_day,start_date=excluded.start_date,end_date=excluded.end_date";
const ATTENDEE_DELETE_SQL: &str = "DELETE FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2";
const ATTENDEE_INSERT_SQL: &str = "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes,response_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
const PARTICIPANT_DELETE_SQL: &str = "DELETE FROM calendar_appointment_participants WHERE appointment_id=$1 AND company_id=$2";
const PARTICIPANT_INSERT_SQL: &str = "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) VALUES($1,$2,$3)";
const SERIES_DELETE_SQL: &str = "DELETE FROM calendar_series WHERE appointment_id=$1 AND company_id=$2";
const SERIES_UPSERT_SQL: &str = "INSERT INTO calendar_series(appointment_id,company_id,frequency,interval_count,weekdays,end_kind,occurrence_count,until_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(appointment_id) DO UPDATE SET frequency=excluded.frequency,interval_count=excluded.interval_count,weekdays=excluded.weekdays,end_kind=excluded.end_kind,occurrence_count=excluded.occurrence_count,until_date=excluded.until_date,version=calendar_series.version+1";
const OCCURRENCE_EXCEPTION_CANCEL_SQL: &str = "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,cancelled) VALUES($1,$2,$3,true) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET cancelled=true,version=calendar_occurrence_exceptions.version+1";
const APPOINTMENT_STATUS_SQL: &str = "UPDATE calendar_appointments SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4";

pub(crate) async fn occurrence_exception_upsert(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    occurrence_key: &str,
    start_local: &str,
    end_local: &str,
) -> Result<(), WriteError> {
    sqlx::query(OCCURRENCE_EXCEPTION_UPSERT_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(occurrence_key)
        .bind(start_local)
        .bind(end_local)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn series_until(
    connection: &mut PgConnection,
    until_date: &str,
    appointment_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(SERIES_UNTIL_SQL)
        .bind(until_date)
        .bind(appointment_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn appointment_clone(
    connection: &mut PgConnection,
    new_id: &str,
    starts_at: i64,
    ends_at: i64,
    timezone: &str,
    now: i64,
    all_day: bool,
    start_date: Option<&str>,
    end_date: Option<&str>,
    source_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(APPOINTMENT_CLONE_SQL)
        .bind(new_id)
        .bind(starts_at)
        .bind(ends_at)
        .bind(timezone)
        .bind(now)
        .bind(now)
        .bind(all_day)
        .bind(start_date)
        .bind(end_date)
        .bind(source_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn series_insert(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
    frequency: &str,
    interval_count: i64,
    weekdays: &str,
    end_kind: &str,
    occurrence_count: Option<i64>,
    until_date: Option<&str>,
) -> Result<(), WriteError> {
    sqlx::query(SERIES_INSERT_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .bind(frequency)
        .bind(interval_count)
        .bind(weekdays)
        .bind(end_kind)
        .bind(occurrence_count)
        .bind(until_date)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn attendee_clone(
    connection: &mut PgConnection,
    new_id: &str,
    source_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(ATTENDEE_CLONE_SQL)
        .bind(new_id)
        .bind(source_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn participant_clone(
    connection: &mut PgConnection,
    new_id: &str,
    source_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(PARTICIPANT_CLONE_SQL)
        .bind(new_id)
        .bind(source_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn appointment_update(
    connection: &mut PgConnection,
    starts_at: i64,
    ends_at: i64,
    timezone: &str,
    start_date: Option<&str>,
    end_date: Option<&str>,
    now: i64,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(APPOINTMENT_UPDATE_SQL)
        .bind(starts_at)
        .bind(ends_at)
        .bind(timezone)
        .bind(start_date)
        .bind(end_date)
        .bind(now)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn appointment_upsert(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    organizer_person_id: Option<&str>,
    title: &str,
    description: &str,
    starts_at: i64,
    ends_at: i64,
    timezone: &str,
    location: &str,
    meeting_url: &str,
    private: bool,
    guests_json: &str,
    version: i64,
    created_by: &str,
    created_at: i64,
    now: i64,
    all_day: bool,
    start_date: Option<&str>,
    end_date: Option<&str>,
) -> Result<(), WriteError> {
    sqlx::query(APPOINTMENT_UPSERT_SQL)
        .bind(id)
        .bind(company_id)
        .bind(branch_id)
        .bind(department_id)
        .bind(organizer_person_id)
        .bind(title)
        .bind(description)
        .bind(starts_at)
        .bind(ends_at)
        .bind(timezone)
        .bind(location)
        .bind(meeting_url)
        .bind(private)
        .bind(guests_json)
        .bind(version)
        .bind(created_by)
        .bind(created_at)
        .bind(now)
        .bind(all_day)
        .bind(start_date)
        .bind(end_date)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn attendee_delete(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(ATTENDEE_DELETE_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn attendee_insert(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    user_id: &str,
    person_id: Option<&str>,
    attendance: &str,
    response: &str,
    reminder_minutes: Option<i64>,
    response_at: Option<i64>,
) -> Result<(), WriteError> {
    sqlx::query(ATTENDEE_INSERT_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(user_id)
        .bind(person_id)
        .bind(attendance)
        .bind(response)
        .bind(reminder_minutes)
        .bind(response_at)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn participant_delete(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(PARTICIPANT_DELETE_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn participant_insert(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    person_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(PARTICIPANT_INSERT_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(person_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn series_delete(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(SERIES_DELETE_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn series_upsert(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
    frequency: &str,
    interval_count: i64,
    weekdays: &str,
    end_kind: &str,
    occurrence_count: Option<i64>,
    until_date: Option<&str>,
) -> Result<(), WriteError> {
    sqlx::query(SERIES_UPSERT_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .bind(frequency)
        .bind(interval_count)
        .bind(weekdays)
        .bind(end_kind)
        .bind(occurrence_count)
        .bind(until_date)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn occurrence_exception_cancel(
    connection: &mut PgConnection,
    company_id: &str,
    appointment_id: &str,
    occurrence_key: &str,
) -> Result<(), WriteError> {
    sqlx::query(OCCURRENCE_EXCEPTION_CANCEL_SQL)
        .bind(company_id)
        .bind(appointment_id)
        .bind(occurrence_key)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

pub(crate) async fn appointment_status_write(
    connection: &mut PgConnection,
    status: &str,
    now: i64,
    appointment_id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(APPOINTMENT_STATUS_SQL)
        .bind(status)
        .bind(now)
        .bind(appointment_id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Slice 3 boundary plans (native_read_registry verbatim, $?->$n).
// ---------------------------------------------------------------------------

const ROLE_MANAGE_SQL: &str =
    "SELECT iam_role_allows($1,$2,'calendar.appointments.manage') allowed";
const ORGANIZER_PERSON_SQL: &str = "SELECT 1 FROM (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) person WHERE person.id=$1 AND person.company_id=$2 AND iam_same_person(person.user_id,$3,person.company_id)";
const APPOINTMENT_EXISTS_SQL: &str =
    "SELECT 1 FROM calendar_appointments WHERE id=$1 AND company_id=$2";
const REMINDER_RECIPIENTS_SQL: &str = "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL";

/// The retained role-manage plan (`WP_RD_CALENDAR_ROLE_MANAGE`).
pub(crate) async fn role_manage_allowed(
    connection: &mut PgConnection,
    role: Option<&str>,
    company_id: &str,
) -> Result<bool, WriteError> {
    let allowed: bool = sqlx::query_scalar(ROLE_MANAGE_SQL)
        .bind(role)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?
        .unwrap_or(false);
    Ok(allowed)
}

/// The retained organizer-person probe (`WP_RD_CALENDAR_ORGANIZER_PERSON`).
pub(crate) async fn organizer_person_exists(
    connection: &mut PgConnection,
    organizer_person_id: Option<&str>,
    company_id: &str,
    user_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(ORGANIZER_PERSON_SQL)
        .bind(organizer_person_id)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// The retained future-split child probe
/// (`WP_RD_CALENDAR_APPOINTMENT_EXISTS`).
pub(crate) async fn appointment_exists(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(APPOINTMENT_EXISTS_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// Every scheduled reminder recipient of one appointment with its
/// version (`WP_RD_CALENDAR_REMINDER_RECIPIENTS`), in stored order.
pub(crate) async fn reminder_recipients(
    connection: &mut PgConnection,
    appointment_id: &str,
    company_id: &str,
) -> Result<Vec<(String, i64)>, WriteError> {
    let rows = sqlx::query(REMINDER_RECIPIENTS_SQL)
        .bind(appointment_id)
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut recipients = Vec::with_capacity(rows.len());
    for row in &rows {
        recipients.push((
            row.try_get::<String, _>("user_id")?,
            i64::from(row.try_get::<i32, _>("version")?),
        ));
    }
    Ok(recipients)
}

// ---------------------------------------------------------------------------
// Slice 3 lifecycle people/conflict facts (owner native successors
// verbatim, $?->$n; binds in retained order).
// ---------------------------------------------------------------------------

const ELIGIBLE_PERSON_SQL: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND p.id=$4"#;

const ACTOR_STAFF_SQL: &str = r#"SELECT p.id person_id,p.user_id,p.legal_name,e.id engagement_id,e.version engagement_version,
  e.company_id,e.branch_id,e.department_id,e.worker_type,e.start_date,e.end_date,e.manager_person_id,e.level_id,l.name level_name,l.rank level_rank,l.level_number,e.position_id,pos.is_ceo,pos.roster_required,e.self_service_top_level
  FROM (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) p JOIN (SELECT "id","person_id","company_id","branch_id","department_id","worker_type","employment_type","status","start_date","end_date","manager_person_id","job_title","currency","version","created_by","created_at","updated_at","pay_group_id","level_id","position_id","self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
  LEFT JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
  LEFT JOIN (SELECT "id","company_id","branch_id","department_id","title","level_id","reports_to_position_id","is_ceo","active","version","created_by","created_at","updated_at","requirements","roster_required" FROM organization_positions) pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1
  WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL
  AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
  AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
    AND a.revoked_at IS NULL AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)"#;

const UNLINKED_USER_SQL: &str =
    "SELECT id FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL LIMIT 1";
const ACTIVE_RECIPIENTS_SQL: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND user_id = ANY(string_to_array($2::text,',')) AND revoked_at IS NULL AND iam_assignment_active(id,$3) AND iam_principal_active(user_id,company_id,$4)";
const CONFLICT_PARTICIPANT_SQL: &str = "SELECT 1 FROM calendar_appointments a JOIN calendar_appointment_participants p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.person_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1";
const CONFLICT_ATTENDEE_SQL: &str = "SELECT 1 FROM calendar_appointments a JOIN calendar_attendees p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.response!='declined' AND p.user_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1";
const ABSENCE_WITNESS_SQL: &str = "SELECT 1 FROM leave_requests l LEFT JOIN employees e ON e.id=l.employee_id AND e.company_id=l.company_id WHERE l.company_id=$1 AND l.state='approved' AND coalesce(l.person_id,e.person_id) IN (SELECT jsonb_array_elements_text($2::jsonb)) AND EXISTS(SELECT 1 FROM ( SELECT s.leave_date::date absence_date FROM leave_day_segments s WHERE s.request_id=l.id AND s.company_id=l.company_id UNION ALL SELECT generate_series(l.start_date::date,coalesce(l.end_date::date,l.start_date::date+l.days::int-1),interval '1 day')::date WHERE NOT EXISTS(SELECT 1 FROM leave_day_segments s WHERE s.request_id=l.id) ) absence WHERE absence_date<=(to_timestamp(($3::bigint-1)/1000.0) AT TIME ZONE $4)::date AND absence_date>=(to_timestamp($5::bigint/1000.0) AT TIME ZONE $6)::date) LIMIT 1";

pub(crate) async fn eligible_persons(
    connection: &mut PgConnection,
    company_id: &str,
    now: i64,
    person_id: &str,
) -> Result<Vec<EligiblePerson>, WriteError> {
    let rows = sqlx::query(ELIGIBLE_PERSON_SQL)
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(person_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut found = Vec::with_capacity(rows.len());
    for row in &rows {
        found.push(EligiblePerson {
            person_id: row.try_get("person_id")?,
            user_id: row.try_get("user_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
        });
    }
    Ok(found)
}

/// The actor's own active-staff person ids (`pc_staff_active_person`):
/// the retained access keeps a staff row only when exactly one
/// engagement resolves, else null.
pub(crate) async fn actor_staff_persons(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Result<Vec<String>, WriteError> {
    let rows = sqlx::query(ACTOR_STAFF_SQL)
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(user_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut found = Vec::with_capacity(rows.len());
    for row in &rows {
        found.push(row.try_get::<String, _>("person_id")?);
    }
    Ok(found)
}

/// The unlinked person id for a user id (`read27`), if any.
pub(crate) async fn unlinked_user_person(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Option<String>, WriteError> {
    let found: Option<String> = sqlx::query_scalar(UNLINKED_USER_SQL)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found)
}

/// Active recipient user ids among `user_ids` (`read28`): the caller
/// compares the count against its chosen set.
pub(crate) async fn active_recipient_ids(
    connection: &mut PgConnection,
    company_id: &str,
    user_ids: &[String],
    now: i64,
) -> Result<Vec<String>, WriteError> {
    let joined = user_ids.join(",");
    let rows = sqlx::query_scalar::<_, String>(ACTIVE_RECIPIENTS_SQL)
        .bind(company_id)
        .bind(joined)
        .bind(now)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

fn json_id_list(ids: &[String]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned())
}

/// Participant overlap probe (warnings `read6`): a scheduled
/// appointment other than `exclude_id` covering any listed person.
pub(crate) async fn participant_conflict(
    connection: &mut PgConnection,
    company_id: &str,
    exclude_id: &str,
    ends_at: i64,
    starts_at: i64,
    person_ids: &[String],
) -> Result<bool, WriteError> {
    let ids = json_id_list(person_ids);
    let found: Option<i32> = sqlx::query_scalar(CONFLICT_PARTICIPANT_SQL)
        .bind(company_id)
        .bind(exclude_id)
        .bind(ends_at)
        .bind(starts_at)
        .bind(ids)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// Attendee overlap probe (warnings `read8`): as the participant
/// probe, over non-declined attendee rows for the listed users.
pub(crate) async fn attendee_conflict(
    connection: &mut PgConnection,
    company_id: &str,
    exclude_id: &str,
    ends_at: i64,
    starts_at: i64,
    user_ids: &[String],
) -> Result<bool, WriteError> {
    let ids = json_id_list(user_ids);
    let found: Option<i32> = sqlx::query_scalar(CONFLICT_ATTENDEE_SQL)
        .bind(company_id)
        .bind(exclude_id)
        .bind(ends_at)
        .bind(starts_at)
        .bind(ids)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// Approved-absence witness probe (warnings `read7`): any listed
/// person absent on a local date inside `[starts_at, ends_at)`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn absence_witness(
    connection: &mut PgConnection,
    company_id: &str,
    person_ids: &[String],
    ends_at: i64,
    timezone: &str,
    starts_at: i64,
) -> Result<bool, WriteError> {
    let ids = json_id_list(person_ids);
    let found: Option<i32> = sqlx::query_scalar(ABSENCE_WITNESS_SQL)
        .bind(company_id)
        .bind(ids)
        .bind(ends_at)
        .bind(timezone)
        .bind(starts_at)
        .bind(timezone)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

// ---------------------------------------------------------------------------
// Slice 4 preparation-task facts and writes (owner statements verbatim,
// $?->$n; reads from the people-payroll native-read registry, writes
// from the collaboration notification-statement bridge TS delegates to).
// ---------------------------------------------------------------------------

const TASK_ROW_SQL: &str = "SELECT t.*,coalesce(e.branch_id,p.branch_id) branch_id,coalesce(e.department_id,p.department_id) department_id FROM people_preparation_tasks t LEFT JOIN people_lifecycle_cases c ON c.id=t.case_id AND c.company_id=t.company_id LEFT JOIN hr_engagements e ON e.id=c.engagement_id AND e.company_id=c.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"title\",\"level_id\",\"reports_to_position_id\",\"is_ceo\",\"active\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"requirements\",\"roster_required\" FROM organization_positions) p ON p.id=t.position_id AND p.company_id=t.company_id WHERE t.id=$1 AND t.company_id=$2";
const TASK_ASSIGNEE_SQL: &str =
    "SELECT assignee_id,responsibility FROM people_preparation_tasks WHERE id=$1 AND company_id=$2";
const PERSON_ID_BY_USER_SQL: &str =
    "SELECT id FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL";
const COMMAND_AUTHORITY_SQL: &str = "SELECT 1 FROM assignments WHERE company_id=$1 AND user_id=$2 AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,$3) LIMIT 1";
const SAME_PERSON_SQL: &str = "SELECT 1 WHERE iam_same_person($1,$2,$3)";
const PREP_TASK_RESCHEDULE_SQL: &str = "UPDATE people_preparation_tasks SET due_date=$1,assignee_id=$2,responsibility=$3,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6";
const PREP_TASK_COMPLETE_SQL: &str = "UPDATE people_preparation_tasks SET status=$1,completion_reason=$2,document_references=$3::jsonb,completed_by=$4,completed_at=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8";

pub(crate) async fn task_row(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<PreparationTaskRow>, WriteError> {
    let row = sqlx::query(TASK_ROW_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok(PreparationTaskRow {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            status: row.try_get("status")?,
            version: i64::from(row.try_get::<i32, _>("version")?),
            privileged: row.try_get("privileged")?,
            assignee_id: row.try_get("assignee_id")?,
            clearance_type: row.try_get("clearance_type")?,
            title: row.try_get("title")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
        })
    })
    .transpose()
}

/// The retained `task.reschedule` assignee read
/// (`people_payroll_rd_calendar_task_assignee`): the current
/// `(assignee_id, responsibility)` the plan delegation replays.
pub(crate) async fn task_assignee(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> Result<Option<(Option<String>, String)>, WriteError> {
    let row = sqlx::query(TASK_ASSIGNEE_SQL)
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok((
            row.try_get("assignee_id")?,
            row.try_get("responsibility")?,
        ))
    })
    .transpose()
}

/// The plan assignee person read (`people_payroll_rd_calendar_person_id`):
/// one unmerged person by Company and user id, if any.
pub(crate) async fn person_id_by_user(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Option<String>, WriteError> {
    let id: Option<String> = sqlx::query_scalar(PERSON_ID_BY_USER_SQL)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(id)
}

/// The Company-IT authority probe (`pc_calendar_command_authority`):
/// a holding-scope active assignment whose role may manage directory.
pub(crate) async fn command_authority_exists(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(COMMAND_AUTHORITY_SQL)
        .bind(company_id)
        .bind(user_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// The same-person probe (`pc_calendar_same_person`): whether the
/// task assignee id and the actor user id resolve to one person.
pub(crate) async fn same_person(
    connection: &mut PgConnection,
    assignee_id: Option<&str>,
    user_id: &str,
    company_id: &str,
) -> Result<bool, WriteError> {
    let found: Option<i32> = sqlx::query_scalar(SAME_PERSON_SQL)
        .bind(assignee_id)
        .bind(user_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// Retained `write8` (`people_prep_task_reschedule`).
pub(crate) async fn prep_task_reschedule(
    connection: &mut PgConnection,
    due_date: Option<&str>,
    assignee_id: Option<&str>,
    responsibility: &str,
    now: i64,
    id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(PREP_TASK_RESCHEDULE_SQL)
        .bind(due_date)
        .bind(assignee_id)
        .bind(responsibility)
        .bind(now)
        .bind(id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Retained `write11` (`people_prep_task_complete`): the retained
/// bridge binds `now` for both `completed_at` and `updated_at`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn prep_task_complete(
    connection: &mut PgConnection,
    status: &str,
    reason: &str,
    references_json: &str,
    completed_by: &str,
    now: i64,
    id: &str,
    company_id: &str,
) -> Result<(), WriteError> {
    sqlx::query(PREP_TASK_COMPLETE_SQL)
        .bind(status)
        .bind(reason)
        .bind(references_json)
        .bind(completed_by)
        .bind(now)
        .bind(now)
        .bind(id)
        .bind(company_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

fn store_err(error: WriteError) -> CalendarStoreError {
    match error {
        PgTransactionError::Business(business) => CalendarStoreError::Business(business),
        PgTransactionError::Persistence(_) => CalendarStoreError::Unavailable,
    }
}

pub(crate) struct CalendarWritePg;

impl CalendarWritePort for CalendarWritePg {
    fn absence_witness<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_ids: &'a [String],
        ends_at: i64,
        timezone: &'a str,
        starts_at: i64,
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { absence_witness(connection, company_id, person_ids, ends_at, timezone, starts_at).await.map_err(store_err) })
    }

    fn active_recipient_ids<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_ids: &'a [String],
        now: i64,
    ) -> CalendarWritePortFuture<'a, Vec<String>> {
        Box::pin(async move { active_recipient_ids(connection, company_id, user_ids, now).await.map_err(store_err) })
    }

    fn actor_staff_persons<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, Vec<String>> {
        Box::pin(async move { actor_staff_persons(connection, company_id, user_id, now).await.map_err(store_err) })
    }

    fn announcement_dates<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        start_date: &'a str,
        end_date: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { announcement_dates(connection, start_date, end_date, now, id, company_id).await.map_err(store_err) })
    }

    fn announcement_status<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { announcement_status(connection, status, now, id, company_id).await.map_err(store_err) })
    }

    fn announcement_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        title: &'a str,
        content: &'a str,
        start_date: &'a str,
        end_date: &'a str,
        status: &'a str,
        version: i64,
        created_by: &'a str,
        created_at: i64,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { announcement_upsert(connection, id, company_id, branch_id, department_id, title, content, start_date, end_date, status, version, created_by, created_at, now).await.map_err(store_err) })
    }

    fn appointment_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        now: i64,
        all_day: bool,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { appointment_clone(connection, new_id, starts_at, ends_at, timezone, now, all_day, start_date, end_date, source_id, company_id).await.map_err(store_err) })
    }

    fn appointment_status_write<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { appointment_status_write(connection, status, now, appointment_id, company_id).await.map_err(store_err) })
    }

    fn appointment_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { appointment_update(connection, starts_at, ends_at, timezone, start_date, end_date, now, appointment_id, company_id).await.map_err(store_err) })
    }

    fn appointment_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        organizer_person_id: Option<&'a str>,
        title: &'a str,
        description: &'a str,
        starts_at: i64,
        ends_at: i64,
        timezone: &'a str,
        location: &'a str,
        meeting_url: &'a str,
        private: bool,
        guests_json: &'a str,
        version: i64,
        created_by: &'a str,
        created_at: i64,
        now: i64,
        all_day: bool,
        start_date: Option<&'a str>,
        end_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { appointment_upsert(connection, id, company_id, branch_id, department_id, organizer_person_id, title, description, starts_at, ends_at, timezone, location, meeting_url, private, guests_json, version, created_by, created_at, now, all_day, start_date, end_date).await.map_err(store_err) })
    }

    fn appointment_version_bump<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { appointment_version_bump(connection, now, appointment_id, company_id).await.map_err(store_err) })
    }

    fn attendee_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { attendee_clone(connection, new_id, source_id, company_id).await.map_err(store_err) })
    }

    fn attendee_conflict<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        exclude_id: &'a str,
        ends_at: i64,
        starts_at: i64,
        user_ids: &'a [String],
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { attendee_conflict(connection, company_id, exclude_id, ends_at, starts_at, user_ids).await.map_err(store_err) })
    }

    fn attendee_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { attendee_delete(connection, appointment_id, company_id).await.map_err(store_err) })
    }

    fn attendee_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
        person_id: Option<&'a str>,
        attendance: &'a str,
        response: &'a str,
        reminder_minutes: Option<i64>,
        response_at: Option<i64>,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { attendee_insert(connection, company_id, appointment_id, user_id, person_id, attendance, response, reminder_minutes, response_at).await.map_err(store_err) })
    }

    fn attendee_reminder_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        minutes: Option<i64>,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>> {
        Box::pin(async move { attendee_reminder_update(connection, minutes, company_id, appointment_id, user_id).await.map_err(store_err) })
    }

    fn attendee_response_update<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        response: &'a str,
        now: i64,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { attendee_response_update(connection, response, now, company_id, appointment_id, user_id).await.map_err(store_err) })
    }

    fn command_authority_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { command_authority_exists(connection, company_id, user_id, now).await.map_err(store_err) })
    }

    fn eligible_persons<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        now: i64,
        person_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Vec<EligiblePerson>> {
        Box::pin(async move { eligible_persons(connection, company_id, now, person_id).await.map_err(store_err) })
    }

    fn history_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        insert: HistoryInsert<'a>,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { history_insert(connection, insert).await.map_err(store_err) })
    }

    fn occurrence_exception_cancel<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { occurrence_exception_cancel(connection, company_id, appointment_id, occurrence_key).await.map_err(store_err) })
    }

    fn occurrence_exception_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
        start_local: &'a str,
        end_local: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { occurrence_exception_upsert(connection, company_id, appointment_id, occurrence_key, start_local, end_local).await.map_err(store_err) })
    }

    fn occurrence_response_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        occurrence_key: &'a str,
        user_id: &'a str,
        response: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { occurrence_response_upsert(connection, company_id, appointment_id, occurrence_key, user_id, response, now).await.map_err(store_err) })
    }

    fn participant_clone<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        new_id: &'a str,
        source_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { participant_clone(connection, new_id, source_id, company_id).await.map_err(store_err) })
    }

    fn participant_conflict<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        exclude_id: &'a str,
        ends_at: i64,
        starts_at: i64,
        person_ids: &'a [String],
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { participant_conflict(connection, company_id, exclude_id, ends_at, starts_at, person_ids).await.map_err(store_err) })
    }

    fn participant_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { participant_delete(connection, appointment_id, company_id).await.map_err(store_err) })
    }

    fn participant_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        person_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { participant_insert(connection, company_id, appointment_id, person_id).await.map_err(store_err) })
    }

    fn person_id_by_user<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>> {
        Box::pin(async move { person_id_by_user(connection, company_id, user_id).await.map_err(store_err) })
    }

    fn prep_task_complete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        status: &'a str,
        reason: &'a str,
        references_json: &'a str,
        completed_by: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { prep_task_complete(connection, status, reason, references_json, completed_by, now, id, company_id).await.map_err(store_err) })
    }

    fn prep_task_reschedule<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        due_date: Option<&'a str>,
        assignee_id: Option<&'a str>,
        responsibility: &'a str,
        now: i64,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { prep_task_reschedule(connection, due_date, assignee_id, responsibility, now, id, company_id).await.map_err(store_err) })
    }

    fn publish_calendar_notice<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        event_key: &'a str,
        source_id: &'a str,
        source_version: i64,
        actor_user_id: &'a str,
        preview: &'a str,
        recipient_ids: &'a [String],
        source_type: &'a str,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { publish_calendar_notice(connection, company_id, event_key, source_id, source_version, actor_user_id, preview, recipient_ids, source_type, now).await.map_err(store_err) })
    }

    fn reminder_delivery_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        appointment_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { reminder_delivery_delete(connection, company_id, appointment_id, user_id).await.map_err(store_err) })
    }

    fn replay_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<StoredReceipt>> {
        Box::pin(async move { replay_receipt(connection, key).await.map_err(store_err) })
    }

    fn role_allows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        role: Option<&'a str>,
        company_id: &'a str,
        permission: &'a str,
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { role_allows(connection, role, company_id, permission).await.map_err(store_err) })
    }

    fn same_person<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        assignee_id: Option<&'a str>,
        user_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, bool> {
        Box::pin(async move { same_person(connection, assignee_id, user_id, company_id).await.map_err(store_err) })
    }

    fn series_delete<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { series_delete(connection, appointment_id, company_id).await.map_err(store_err) })
    }

    fn series_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
        frequency: &'a str,
        interval_count: i64,
        weekdays: &'a str,
        end_kind: &'a str,
        occurrence_count: Option<i64>,
        until_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { series_insert(connection, appointment_id, company_id, frequency, interval_count, weekdays, end_kind, occurrence_count, until_date).await.map_err(store_err) })
    }

    fn series_until<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        until_date: &'a str,
        appointment_id: &'a str,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { series_until(connection, until_date, appointment_id).await.map_err(store_err) })
    }

    fn series_upsert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        appointment_id: &'a str,
        company_id: &'a str,
        frequency: &'a str,
        interval_count: i64,
        weekdays: &'a str,
        end_kind: &'a str,
        occurrence_count: Option<i64>,
        until_date: Option<&'a str>,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { series_upsert(connection, appointment_id, company_id, frequency, interval_count, weekdays, end_kind, occurrence_count, until_date).await.map_err(store_err) })
    }

    fn task_assignee<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<(Option<String>, String)>> {
        Box::pin(async move { task_assignee(connection, id, company_id).await.map_err(store_err) })
    }

    fn task_row<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        id: &'a str,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<PreparationTaskRow>> {
        Box::pin(async move { task_row(connection, id, company_id).await.map_err(store_err) })
    }

    fn unlinked_user_person<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Option<String>> {
        Box::pin(async move { unlinked_user_person(connection, company_id, user_id).await.map_err(store_err) })
    }

    fn write_command_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
        operation: &'a str,
        actor_id: &'a str,
        assignment_id: &'a str,
        request_hash: &'a str,
        record_id: &'a str,
        result_json: &'a str,
        authority_json: &'a str,
        version: i64,
        now: i64,
    ) -> CalendarWritePortFuture<'a, ()> {
        Box::pin(async move { write_command_receipt(connection, key, operation, actor_id, assignment_id, request_hash, record_id, result_json, authority_json, version, now).await.map_err(store_err) })
    }

    fn organization_nodes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> CalendarWritePortFuture<'a, Vec<CalendarNode>> {
        Box::pin(async move { organization_nodes(connection, company_id).await.map_err(store_err) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(sql: &str) -> String {
        Sha256::digest(sql.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn announcement_write_sql_matches_the_owner_write_bridge() {
        // Hashes pin the literals copied from owner_write_postgres.rs;
        // a drift in either copy fails here instead of at runtime.
        assert_eq!(
            hash(ANNOUNCEMENT_DATES_SQL),
            hash(
                "UPDATE calendar_announcements SET start_date=$1,end_date=$2,version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5"
            )
        );
        assert_eq!(
            hash(ANNOUNCEMENT_STATUS_SQL),
            hash(
                "UPDATE calendar_announcements SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4"
            )
        );
        assert!(ANNOUNCEMENT_UPSERT_SQL.starts_with("INSERT INTO calendar_announcements"));
        assert!(ANNOUNCEMENT_UPSERT_SQL.contains("ON CONFLICT(id) DO UPDATE"));
        assert_eq!(ANNOUNCEMENT_UPSERT_SQL.matches('$').count(), 13);
        assert_eq!(
            hash(HISTORY_INSERT_SQL),
            hash(
                "INSERT INTO calendar_history(id,company_id,source,record_id,action,actor_id,version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            )
        );
    }

    #[test]
    fn boundary_plan_sql_keeps_the_registered_shapes() {
        assert!(MANUAL_RELEASE_SQL.contains("SELECT TRUE allowed"));
        assert!(
            ROLE_PUBLISH_SQL.contains("iam_role_allows($1,$2,'calendar.announcements.publish')")
        );
        assert!(LOCK_MANUAL_SOURCES_SQL.starts_with("LOCK TABLE calendar_appointments"));
        assert!(LOCK_MANUAL_SOURCES_SQL.contains("calendar_announcements"));
        assert!(ROLE_ALLOWS_SQL.starts_with("SELECT 1 WHERE iam_role_allows"));
        assert!(ORG_NODES_SQL.contains("ORDER BY id LIMIT 5001"));
        // 19-bind scope plan, 25-bind context plan: placeholders are the
        // highest numbered bind in each statement.
        assert!(ACTOR_SCOPE_SQL.contains("$19::bigint"));
        assert!(!ACTOR_SCOPE_SQL.contains("$20"));
        assert!(ACTOR_SCOPE_CONTEXT_SQL.contains("$25"));
        assert!(ACTOR_SCOPE_CONTEXT_SQL.contains("active_work_contexts"));
        assert_eq!(ACTOR_SCOPE_SQL.matches('$').count(), 19);
    }

    #[test]
    fn invitation_write_sql_matches_the_owner_write_bridge() {
        assert_eq!(
            hash(OCCURRENCE_RESPONSE_UPSERT_SQL),
            hash(
                "INSERT INTO calendar_occurrence_responses(company_id,appointment_id,occurrence_key,user_id,response,responded_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(appointment_id,occurrence_key,user_id) DO UPDATE SET response=excluded.response,responded_at=excluded.responded_at"
            )
        );
        assert_eq!(
            hash(ATTENDEE_RESPONSE_UPDATE_SQL),
            hash(
                "UPDATE calendar_attendees SET response=$1,response_at=$2 WHERE company_id=$3 AND appointment_id=$4 AND user_id=$5"
            )
        );
        assert_eq!(
            hash(ATTENDEE_REMINDER_UPDATE_SQL),
            hash(
                "UPDATE calendar_attendees SET reminder_minutes=$1 WHERE company_id=$2 AND appointment_id=$3 AND user_id=$4 RETURNING user_id"
            )
        );
        assert_eq!(
            hash(REMINDER_DELIVERY_DELETE_SQL),
            hash(
                "DELETE FROM calendar_reminder_deliveries WHERE company_id=$1 AND appointment_id=$2 AND user_id=$3 AND delivered_at IS NULL"
            )
        );
        assert_eq!(
            hash(APPOINTMENT_VERSION_BUMP_SQL),
            hash(
                "UPDATE calendar_appointments SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3"
            )
        );
        assert_eq!(
            hash(REMINDER_AUTHORIZATION_INSERT_SQL),
            hash(
                "INSERT INTO calendar_reminder_execution_authorizations(command_id,appointment_id,recipient_id,company_id,actor_id,assignment_id,action,authority_json,source_hash,source_version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"
            )
        );
        assert_eq!(REMINDER_AUTHORIZATION_INSERT_SQL.matches('$').count(), 11);
    }

    #[test]
    fn appointment_boundary_and_inbox_sql_keep_the_registered_shapes() {
        assert_eq!(
            hash(APPOINTMENT_AUTHORITY_SQL),
            hash(
                "SELECT company_id,branch_id,department_id,created_by,organizer_person_id FROM calendar_appointments WHERE id=$1 AND company_id=$2"
            )
        );
        assert_eq!(
            hash(INVITED_ATTENDEE_SQL),
            hash(
                "SELECT 1 FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3"
            )
        );
        assert_eq!(
            hash(APPOINTMENT_VERSION_SQL),
            hash("SELECT version FROM calendar_appointments WHERE id=$1 AND company_id=$2")
        );
        assert!(APPOINTMENT_IMAGE_SQL.starts_with("SELECT jsonb_build_object('record',to_jsonb(row),"));
        assert!(APPOINTMENT_IMAGE_SQL.contains("'attendees'"));
        assert!(APPOINTMENT_IMAGE_SQL.contains("'participants'"));
        assert!(APPOINTMENT_IMAGE_SQL.contains("'series'"));
        assert!(APPOINTMENT_IMAGE_SQL.contains("'exceptions'"));
        assert!(APPOINTMENT_IMAGE_SQL.contains("'responses'"));
        assert!(APPOINTMENT_IMAGE_SQL.ends_with("WHERE id=$1 AND company_id=$2"));
        assert_eq!(
            hash(REMINDER_RECIPIENT_SQL),
            hash(
                "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL AND t.user_id=$3"
            )
        );
        // Inbox publish literals are byte-identical to `inbox_write.rs`.
        assert_eq!(
            hash(INBOX_EVENT_INSERT_SQL),
            hash(
                "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING"
            )
        );
        assert_eq!(
            hash(INBOX_EVENT_BY_KEY_SQL),
            hash("SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2")
        );
        assert_eq!(
            hash(INBOX_DELIVERY_INSERT_SQL),
            hash(
                "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING"
            )
        );
    }

    #[test]
    fn lifecycle_write_sql_matches_the_owner_write_bridge() {
        assert_eq!(
            hash(OCCURRENCE_EXCEPTION_UPSERT_SQL),
            hash(
                "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,start_local,end_local) VALUES($1,$2,$3,$4,$5) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET start_local=excluded.start_local,end_local=excluded.end_local,cancelled=false,version=calendar_occurrence_exceptions.version+1"
            )
        );
        assert_eq!(
            hash(SERIES_UNTIL_SQL),
            hash(
                "UPDATE calendar_series SET end_kind='until',until_date=$1,occurrence_count=NULL,version=version+1 WHERE appointment_id=$2"
            )
        );
        assert!(APPOINTMENT_CLONE_SQL.starts_with("INSERT INTO calendar_appointments"));
        assert!(APPOINTMENT_CLONE_SQL.contains("SELECT $1,company_id"));
        assert!(APPOINTMENT_CLONE_SQL.ends_with("WHERE id=$10 AND company_id=$11"));
        assert_eq!(APPOINTMENT_CLONE_SQL.matches('$').count(), 11);
        assert_eq!(
            hash(SERIES_INSERT_SQL),
            hash(
                "INSERT INTO calendar_series(appointment_id,company_id,frequency,interval_count,weekdays,end_kind,occurrence_count,until_date) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            )
        );
        assert_eq!(
            hash(ATTENDEE_CLONE_SQL),
            hash(
                "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes) SELECT company_id,$1,user_id,person_id,attendance,CASE WHEN attendance='organizer' THEN 'accepted' ELSE 'pending' END,reminder_minutes FROM calendar_attendees WHERE appointment_id=$2 AND company_id=$3"
            )
        );
        assert_eq!(
            hash(PARTICIPANT_CLONE_SQL),
            hash(
                "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) SELECT company_id,$1,person_id FROM calendar_appointment_participants WHERE appointment_id=$2 AND company_id=$3"
            )
        );
        assert_eq!(
            hash(APPOINTMENT_UPDATE_SQL),
            hash(
                "UPDATE calendar_appointments SET starts_at=$1,ends_at=$2,timezone=$3,start_date=$4,end_date=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8"
            )
        );
        assert!(APPOINTMENT_UPSERT_SQL.contains("VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14::jsonb,'scheduled',$15"));
        assert!(APPOINTMENT_UPSERT_SQL.contains("ON CONFLICT(id) DO UPDATE"));
        assert_eq!(APPOINTMENT_UPSERT_SQL.matches('$').count(), 21);
        assert_eq!(
            hash(ATTENDEE_DELETE_SQL),
            hash("DELETE FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2")
        );
        assert_eq!(
            hash(ATTENDEE_INSERT_SQL),
            hash(
                "INSERT INTO calendar_attendees(company_id,appointment_id,user_id,person_id,attendance,response,reminder_minutes,response_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"
            )
        );
        assert_eq!(
            hash(PARTICIPANT_DELETE_SQL),
            hash(
                "DELETE FROM calendar_appointment_participants WHERE appointment_id=$1 AND company_id=$2"
            )
        );
        assert_eq!(
            hash(PARTICIPANT_INSERT_SQL),
            hash(
                "INSERT INTO calendar_appointment_participants(company_id,appointment_id,person_id) VALUES($1,$2,$3)"
            )
        );
        assert_eq!(
            hash(SERIES_DELETE_SQL),
            hash("DELETE FROM calendar_series WHERE appointment_id=$1 AND company_id=$2")
        );
        assert!(SERIES_UPSERT_SQL.contains("ON CONFLICT(appointment_id) DO UPDATE"));
        assert_eq!(
            hash(OCCURRENCE_EXCEPTION_CANCEL_SQL),
            hash(
                "INSERT INTO calendar_occurrence_exceptions(company_id,appointment_id,occurrence_key,cancelled) VALUES($1,$2,$3,true) ON CONFLICT(appointment_id,occurrence_key) DO UPDATE SET cancelled=true,version=calendar_occurrence_exceptions.version+1"
            )
        );
        assert_eq!(
            hash(APPOINTMENT_STATUS_SQL),
            hash(
                "UPDATE calendar_appointments SET status=$1,version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4"
            )
        );
    }

    #[test]
    fn lifecycle_boundary_and_fact_sql_keep_the_registered_shapes() {
        assert_eq!(
            hash(ROLE_MANAGE_SQL),
            hash(
                "SELECT iam_role_allows($1,$2,'calendar.appointments.manage') allowed"
            )
        );
        assert_eq!(
            hash(ORGANIZER_PERSON_SQL),
            hash(
                "SELECT 1 FROM (SELECT id,user_id,company_id,legal_name,merged_into_id FROM hr_people) person WHERE person.id=$1 AND person.company_id=$2 AND iam_same_person(person.user_id,$3,person.company_id)"
            )
        );
        assert_eq!(
            hash(APPOINTMENT_EXISTS_SQL),
            hash("SELECT 1 FROM calendar_appointments WHERE id=$1 AND company_id=$2")
        );
        assert_eq!(
            hash(REMINDER_RECIPIENTS_SQL),
            hash(
                "SELECT t.user_id,a.version FROM calendar_appointments a JOIN calendar_attendees t ON t.appointment_id=a.id AND t.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.status='scheduled' AND t.reminder_minutes IS NOT NULL"
            )
        );
        assert_eq!(
            hash(UNLINKED_USER_SQL),
            hash(
                "SELECT id FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL LIMIT 1"
            )
        );
        assert_eq!(
            hash(ACTIVE_RECIPIENTS_SQL),
            hash(
                "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND user_id = ANY(string_to_array($2::text,',')) AND revoked_at IS NULL AND iam_assignment_active(id,$3) AND iam_principal_active(user_id,company_id,$4)"
            )
        );
        assert_eq!(
            hash(CONFLICT_PARTICIPANT_SQL),
            hash(
                "SELECT 1 FROM calendar_appointments a JOIN calendar_appointment_participants p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.person_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1"
            )
        );
        assert_eq!(
            hash(CONFLICT_ATTENDEE_SQL),
            hash(
                "SELECT 1 FROM calendar_appointments a JOIN calendar_attendees p ON p.appointment_id=a.id WHERE a.company_id=$1 AND a.status='scheduled' AND a.id!=$2 AND a.starts_at<$3 AND a.ends_at>$4 AND p.response!='declined' AND p.user_id IN (SELECT jsonb_array_elements_text($5::jsonb)) LIMIT 1"
            )
        );
        // The two staff-select literals differ only in the final
        // person predicate (by id vs by same-person user).
        assert!(ELIGIBLE_PERSON_SQL.ends_with("AND p.id=$4"));
        assert!(ACTOR_STAFF_SQL.ends_with("AND iam_same_person(p.user_id,$4,p.company_id)"));
        assert_eq!(ELIGIBLE_PERSON_SQL.matches('$').count(), 4);
        assert_eq!(ACTOR_STAFF_SQL.matches('$').count(), 4);
        assert!(ABSENCE_WITNESS_SQL.contains("l.state='approved'"));
        assert!(ABSENCE_WITNESS_SQL.contains("absence_date<=(to_timestamp(($3::bigint-1)/1000.0) AT TIME ZONE $4)::date"));
        assert!(ABSENCE_WITNESS_SQL.contains("absence_date>=(to_timestamp($5::bigint/1000.0) AT TIME ZONE $6)::date) LIMIT 1"));
    }

    #[test]
    fn task_sql_matches_the_owner_statement_shapes() {
        assert_eq!(
            hash(TASK_ASSIGNEE_SQL),
            hash(
                "SELECT assignee_id,responsibility FROM people_preparation_tasks WHERE id=$1 AND company_id=$2"
            )
        );
        assert_eq!(
            hash(PERSON_ID_BY_USER_SQL),
            hash(
                "SELECT id FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL"
            )
        );
        assert_eq!(
            hash(COMMAND_AUTHORITY_SQL),
            hash(
                "SELECT 1 FROM assignments WHERE company_id=$1 AND user_id=$2 AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,$3) LIMIT 1"
            )
        );
        assert_eq!(
            hash(SAME_PERSON_SQL),
            hash("SELECT 1 WHERE iam_same_person($1,$2,$3)")
        );
        assert_eq!(
            hash(PREP_TASK_RESCHEDULE_SQL),
            hash(
                "UPDATE people_preparation_tasks SET due_date=$1,assignee_id=$2,responsibility=$3,version=version+1,updated_at=$4 WHERE id=$5 AND company_id=$6"
            )
        );
        assert_eq!(
            hash(PREP_TASK_COMPLETE_SQL),
            hash(
                "UPDATE people_preparation_tasks SET status=$1,completion_reason=$2,document_references=$3::jsonb,completed_by=$4,completed_at=$5,version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8"
            )
        );
        assert!(TASK_ROW_SQL.starts_with("SELECT t.*,coalesce(e.branch_id,p.branch_id) branch_id"));
        assert!(TASK_ROW_SQL.ends_with("WHERE t.id=$1 AND t.company_id=$2"));
    }

    #[test]
    fn calendar_receipt_replay_keeps_bound_rows_and_evicts_legacy_rows() {
        let valid_hash = "a".repeat(64);
        let authority = r#"{"role":"manager","assignmentId":"assign-1","companyId":"acme"}"#;
        assert_eq!(receipt_company(Some(authority)).as_deref(), Some("acme"));
        assert!(!crate::adapters::command_ledger::legacy_receipt(
            &valid_hash,
            receipt_company(Some(authority)).as_deref()
        ));
        for legacy_authority in [None, Some("{}"), Some(r#"{"companyId":7}"#), Some("not-json")] {
            assert_eq!(receipt_company(legacy_authority), None);
            assert!(crate::adapters::command_ledger::legacy_receipt(
                &valid_hash,
                receipt_company(legacy_authority).as_deref()
            ));
        }
        assert!(crate::adapters::command_ledger::legacy_receipt(
            "calendar-key-1",
            receipt_company(Some(authority)).as_deref()
        ));
    }
}
