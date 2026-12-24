use crate::adapters::command_ledger::require_serializable;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use sqlx::{Connection, PgConnection, Row};

pub type Error = PgTransactionError<BusinessError>;

pub const SCHEMA_SQL: &str = "\
CREATE TABLE IF NOT EXISTS pair_outcome_inbox_cases (\
command_id TEXT PRIMARY KEY CHECK (command_id <> '' AND char_length(command_id) <= 200),\
company_id TEXT NOT NULL CHECK (company_id <> ''),\
pair_id TEXT NOT NULL CHECK (pair_id <> ''),\
branch_id TEXT CHECK (branch_id IS NULL OR branch_id <> ''),\
package_id TEXT NOT NULL CHECK (package_id <> ''),\
kind TEXT NOT NULL CHECK (kind <> ''),\
payload TEXT NOT NULL CHECK (payload <> ''),\
sent_at BIGINT NOT NULL CHECK (sent_at > 0),\
latest_query_at BIGINT NOT NULL CHECK (latest_query_at > 0),\
assignee_user_id TEXT NOT NULL CHECK (assignee_user_id <> ''),\
status TEXT NOT NULL DEFAULT 'open' CHECK (status = 'open'),\
receipt_outcome TEXT CHECK (receipt_outcome IS NULL OR receipt_outcome IN ('confirmed','denied','partial','conflicted')),\
receipt_reason TEXT CHECK (receipt_reason IS NULL OR receipt_reason <> ''),\
receipt_at BIGINT CHECK (receipt_at IS NULL OR receipt_at > 0),\
CHECK (latest_query_at >= sent_at),\
CHECK ((receipt_outcome IS NULL) = (receipt_at IS NULL)));\
CREATE INDEX IF NOT EXISTS pair_outcome_inbox_cases_queue \
ON pair_outcome_inbox_cases(company_id,sent_at,command_id);\
CREATE INDEX IF NOT EXISTS pair_outcome_inbox_cases_assignee \
ON pair_outcome_inbox_cases(company_id,assignee_user_id,sent_at,command_id)";

const SQL_ACTOR_CURRENT: &str = "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.revoked_at IS NULL AND a.valid_from<=$4 AND a.valid_until>$4 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4))";
const SQL_ASSIGNEE_CURRENT: &str = "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3))";
const SQL_ASSIGNEE_ID: &str = "SELECT a.id FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3) LIMIT 2";
const SQL_INSERT_CASE: &str = "INSERT INTO pair_outcome_inbox_cases(command_id,company_id,pair_id,branch_id,package_id,kind,payload,sent_at,latest_query_at,assignee_user_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT (command_id) DO NOTHING";
const SQL_SELECT_CASE_TENANT: &str = "SELECT command_id,company_id,pair_id,branch_id,package_id,kind,payload,sent_at,latest_query_at,assignee_user_id,status,receipt_outcome,receipt_reason,receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1 AND company_id=$2";
const SQL_SELECT_CASE_TENANT_FOR_UPDATE: &str = "SELECT command_id,company_id,pair_id,branch_id,package_id,kind,payload,sent_at,latest_query_at,assignee_user_id,status,receipt_outcome,receipt_reason,receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1 AND company_id=$2 FOR UPDATE";
const SQL_TOUCH_QUERY: &str = "UPDATE pair_outcome_inbox_cases SET latest_query_at=GREATEST(latest_query_at,$2) WHERE command_id=$1 AND company_id=$3";
const SQL_RECORD_RECEIPT: &str = "UPDATE pair_outcome_inbox_cases SET receipt_outcome=$2,receipt_reason=$3,receipt_at=$4,latest_query_at=GREATEST(latest_query_at,$4) WHERE command_id=$1 AND company_id=$5 AND receipt_outcome IS NULL";
const SQL_LIST_CASES: &str = "SELECT command_id,company_id,pair_id,branch_id,package_id,kind,payload,sent_at,latest_query_at,assignee_user_id,status,receipt_outcome,receipt_reason,receipt_at FROM pair_outcome_inbox_cases WHERE company_id=$1 AND ($2::text IS NULL OR assignee_user_id=$2) ORDER BY sent_at,command_id LIMIT 100";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Actor {
    pub user: UserId,
    pub company: CompanyId,
    pub assignment: AssignmentId,
    pub now: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenCase {
    pub command_id: String,
    pub pair_id: String,
    pub branch_id: Option<String>,
    pub package_id: String,
    pub kind: String,
    pub payload: String,
    pub sent_at: i64,
    pub queried_at: i64,
    pub assignee: UserId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Case {
    pub command_id: String,
    pub company_id: String,
    pub pair_id: String,
    pub branch_id: Option<String>,
    pub package_id: String,
    pub kind: String,
    pub payload: String,
    pub sent_at: i64,
    pub latest_query_at: i64,
    pub assignee: String,
    pub status: String,
    pub receipt_outcome: Option<String>,
    pub receipt_reason: Option<String>,
    pub receipt_at: Option<i64>,
}

fn invalid() -> Error {
    BusinessError::invalid(
        "PAIR_OUTCOME_CASE_INVALID",
        "This pair outcome case is incomplete or inconsistent.",
    )
    .into()
}

fn case_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_OUTCOME_CASE_CONFLICT",
        "This command ID already has a different Inbox case.",
    )
    .into()
}

fn receipt_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_OUTCOME_RECEIPT_CONFLICT",
        "This case already carries different receipt evidence.",
    )
    .into()
}

fn not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "PAIR_OUTCOME_CASE_NOT_FOUND",
        "This pair outcome case is unavailable.",
    )
    .into()
}

fn membership_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "MEMBERSHIP_REQUIRED",
        "Current Company membership is required.",
    )
    .into()
}

fn assignee_inactive() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_OUTCOME_ASSIGNEE_INACTIVE",
        "The review assignee must hold current Company membership.",
    )
    .into()
}

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max_chars
        && !value.chars().any(char::is_control)
}

fn validate_actor(actor: &Actor) -> Result<(), Error> {
    if actor.now <= 0 {
        return Err(invalid());
    }
    Ok(())
}

fn validate_open(input: &OpenCase) -> Result<(), Error> {
    if !valid_text(&input.command_id, 200)
        || !valid_text(&input.pair_id, 200)
        || !valid_text(&input.package_id, 200)
        || !valid_text(&input.kind, 200)
        || input.branch_id.as_deref().is_some_and(|b| !valid_text(b, 200))
        || input.sent_at <= 0
        || input.queried_at < input.sent_at
        || input.payload.is_empty()
        || input.payload.len() > 65_536
        || serde_json::from_str::<serde_json::Value>(&input.payload).is_err()
    {
        return Err(invalid());
    }
    Ok(())
}

fn validate_receipt(outcome: &str, reason: Option<&str>, at: i64) -> Result<(), Error> {
    if !matches!(outcome, "confirmed" | "denied" | "partial" | "conflicted")
        || at <= 0
        || reason.is_some_and(|r| !valid_text(r, 500))
    {
        return Err(invalid());
    }
    Ok(())
}

fn conflicts(stored: &Case, company: &str, input: &OpenCase) -> bool {
    stored.company_id != company
        || stored.pair_id != input.pair_id
        || stored.branch_id != input.branch_id
        || stored.package_id != input.package_id
        || stored.kind != input.kind
        || stored.payload != input.payload
        || stored.sent_at != input.sent_at
        || stored.assignee != input.assignee.as_str()
}

fn case(row: &sqlx::postgres::PgRow) -> Result<Case, Error> {
    Ok(Case {
        command_id: row.try_get("command_id")?,
        company_id: row.try_get("company_id")?,
        pair_id: row.try_get("pair_id")?,
        branch_id: row.try_get("branch_id")?,
        package_id: row.try_get("package_id")?,
        kind: row.try_get("kind")?,
        payload: row.try_get("payload")?,
        sent_at: row.try_get("sent_at")?,
        latest_query_at: row.try_get("latest_query_at")?,
        assignee: row.try_get("assignee_user_id")?,
        status: row.try_get("status")?,
        receipt_outcome: row.try_get("receipt_outcome")?,
        receipt_reason: row.try_get("receipt_reason")?,
        receipt_at: row.try_get("receipt_at")?,
    })
}

async fn require_transaction(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PAIR_OUTCOME_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

async fn verify_actor(c: &mut PgConnection, actor: &Actor) -> Result<(), Error> {
    let current: bool = sqlx::query_scalar(SQL_ACTOR_CURRENT)
        .bind(actor.assignment.as_str())
        .bind(actor.company.as_str())
        .bind(actor.user.as_str())
        .bind(actor.now)
        .fetch_one(&mut *c)
        .await?;
    if !current {
        return Err(membership_required());
    }
    Ok(())
}

fn only_assignment(rows: Vec<String>) -> Result<Option<AssignmentId>, Error> {
    match rows.as_slice() {
        [] => Ok(None),
        [id] => match AssignmentId::new(id.clone()) {
            Ok(value) => Ok(Some(value)),
            Err(error) => Err(error.into()),
        },
        _ => Ok(None),
    }
}

pub async fn current_assignment_id(
    c: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    now: i64,
) -> Result<Option<AssignmentId>, Error> {
    let rows: Vec<String> = sqlx::query_scalar(SQL_ASSIGNEE_ID)
        .bind(company.as_str())
        .bind(user.as_str())
        .bind(now)
        .fetch_all(&mut *c)
        .await?;
    only_assignment(rows)
}

async fn verify_assignee(c: &mut PgConnection, actor: &Actor, assignee: &UserId) -> Result<(), Error> {
    let current: bool = sqlx::query_scalar(SQL_ASSIGNEE_CURRENT)
        .bind(actor.company.as_str())
        .bind(assignee.as_str())
        .bind(actor.now)
        .fetch_one(&mut *c)
        .await?;
    if !current {
        return Err(assignee_inactive());
    }
    Ok(())
}

pub async fn ensure_schema(c: &mut PgConnection) -> Result<(), Error> {
    sqlx::raw_sql(SCHEMA_SQL).execute(&mut *c).await?;
    Ok(())
}

pub async fn open_case(
    c: &mut PgConnection,
    actor: &Actor,
    input: &OpenCase,
) -> Result<Case, Error> {
    validate_actor(actor)?;
    validate_open(input)?;
    require_serializable(c, "PAIR_OUTCOME_SERIALIZABLE_REQUIRED").await?;
    verify_actor(c, actor).await?;
    verify_assignee(c, actor, &input.assignee).await?;
    let inserted = sqlx::query(SQL_INSERT_CASE)
        .bind(&input.command_id)
        .bind(actor.company.as_str())
        .bind(&input.pair_id)
        .bind(&input.branch_id)
        .bind(&input.package_id)
        .bind(&input.kind)
        .bind(&input.payload)
        .bind(input.sent_at)
        .bind(input.queried_at)
        .bind(input.assignee.as_str())
        .execute(&mut *c)
        .await?
        .rows_affected();
    let row = sqlx::query(SQL_SELECT_CASE_TENANT_FOR_UPDATE)
        .bind(&input.command_id)
        .bind(actor.company.as_str())
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Err(case_conflict());
    };
    let stored = case(&row)?;
    if conflicts(&stored, actor.company.as_str(), input) {
        return Err(case_conflict());
    }
    if inserted == 0 {
        sqlx::query(SQL_TOUCH_QUERY)
            .bind(&input.command_id)
            .bind(input.queried_at)
            .bind(actor.company.as_str())
            .execute(&mut *c)
            .await?;
        let row = sqlx::query(SQL_SELECT_CASE_TENANT)
            .bind(&input.command_id)
            .bind(actor.company.as_str())
            .fetch_one(&mut *c)
            .await?;
        return case(&row);
    }
    Ok(stored)
}

pub async fn record_receipt(
    c: &mut PgConnection,
    actor: &Actor,
    command_id: &str,
    outcome: &str,
    reason: Option<&str>,
    at: i64,
) -> Result<Case, Error> {
    validate_actor(actor)?;
    if !valid_text(command_id, 200) {
        return Err(invalid());
    }
    validate_receipt(outcome, reason, at)?;
    require_serializable(c, "PAIR_OUTCOME_SERIALIZABLE_REQUIRED").await?;
    verify_actor(c, actor).await?;
    let row = sqlx::query(SQL_SELECT_CASE_TENANT_FOR_UPDATE)
        .bind(command_id)
        .bind(actor.company.as_str())
        .fetch_optional(&mut *c)
        .await?;
    let Some(row) = row else {
        return Err(not_found());
    };
    let stored = case(&row)?;
    if at < stored.sent_at {
        return Err(invalid());
    }
    if stored.receipt_outcome.is_some()
        && (stored.receipt_outcome.as_deref() != Some(outcome)
            || stored.receipt_reason.as_deref() != reason
            || stored.receipt_at != Some(at))
    {
        return Err(receipt_conflict());
    }
    if stored.receipt_outcome.is_none() {
        sqlx::query(SQL_RECORD_RECEIPT)
            .bind(command_id)
            .bind(outcome)
            .bind(reason)
            .bind(at)
            .bind(actor.company.as_str())
            .execute(&mut *c)
            .await?;
        let row = sqlx::query(SQL_SELECT_CASE_TENANT)
            .bind(command_id)
            .bind(actor.company.as_str())
            .fetch_one(&mut *c)
            .await?;
        return case(&row);
    }
    Ok(stored)
}

pub async fn read_case(
    c: &mut PgConnection,
    actor: &Actor,
    command_id: &str,
) -> Result<Option<Case>, Error> {
    validate_actor(actor)?;
    if !valid_text(command_id, 200) {
        return Err(invalid());
    }
    require_transaction(c).await?;
    verify_actor(c, actor).await?;
    let row = sqlx::query(SQL_SELECT_CASE_TENANT)
        .bind(command_id)
        .bind(actor.company.as_str())
        .fetch_optional(&mut *c)
        .await?;
    row.as_ref().map(case).transpose()
}

pub async fn list_cases(
    c: &mut PgConnection,
    actor: &Actor,
    assignee: Option<&UserId>,
) -> Result<Vec<Case>, Error> {
    validate_actor(actor)?;
    require_transaction(c).await?;
    verify_actor(c, actor).await?;
    let rows = sqlx::query(SQL_LIST_CASES)
        .bind(actor.company.as_str())
        .bind(assignee.map(|user| user.as_str()))
        .fetch_all(&mut *c)
        .await?;
    rows.iter().map(case).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> OpenCase {
        OpenCase {
            command_id: "cmd-1".into(),
            pair_id: "pair-1".into(),
            branch_id: Some("branch-1".into()),
            package_id: "pos".into(),
            kind: "charge_to_room".into(),
            payload: "{\"amount\":1500,\"room\":\"101\"}".into(),
            sent_at: 100,
            queried_at: 160,
            assignee: UserId::new("reviewer-1").unwrap(),
        }
    }

    fn stored() -> Case {
        Case {
            command_id: "cmd-1".into(),
            company_id: "company-1".into(),
            pair_id: "pair-1".into(),
            branch_id: Some("branch-1".into()),
            package_id: "pos".into(),
            kind: "charge_to_room".into(),
            payload: "{\"amount\":1500,\"room\":\"101\"}".into(),
            sent_at: 100,
            latest_query_at: 160,
            assignee: "reviewer-1".into(),
            status: "open".into(),
            receipt_outcome: None,
            receipt_reason: None,
            receipt_at: None,
        }
    }

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            other => panic!("expected business error, got {other:?}"),
        }
    }

    #[test]
    fn open_case_validation_accepts_exact_unknown_outcome() {
        assert!(validate_open(&open()).is_ok());
        let mut no_branch = open();
        no_branch.branch_id = None;
        no_branch.queried_at = no_branch.sent_at;
        assert!(validate_open(&no_branch).is_ok());
    }

    #[test]
    fn open_case_validation_rejects_identity_payload_and_time_drift() {
        let mut bad = open();
        bad.command_id = String::new();
        assert_eq!(business(validate_open(&bad).unwrap_err()).code, "PAIR_OUTCOME_CASE_INVALID");
        let mut bad = open();
        bad.payload = "not json".into();
        assert!(validate_open(&bad).is_err());
        let mut bad = open();
        bad.payload = String::new();
        assert!(validate_open(&bad).is_err());
        let mut bad = open();
        bad.sent_at = 0;
        assert!(validate_open(&bad).is_err());
        let mut bad = open();
        bad.queried_at = bad.sent_at - 1;
        assert!(validate_open(&bad).is_err());
        let mut bad = open();
        bad.branch_id = Some(String::new());
        assert!(validate_open(&bad).is_err());
        let mut bad = open();
        bad.command_id = "x".repeat(201);
        assert!(validate_open(&bad).is_err());
    }

    #[test]
    fn receipt_validation_accepts_only_receipt_outcomes() {
        for outcome in ["confirmed", "denied", "partial", "conflicted"] {
            assert!(validate_receipt(outcome, None, 200).is_ok());
            assert!(validate_receipt(outcome, Some("peer receipt"), 200).is_ok());
        }
        for outcome in ["awaiting_outcome", "open", "succeeded", ""] {
            assert!(validate_receipt(outcome, None, 200).is_err());
        }
        assert!(validate_receipt("confirmed", Some(""), 200).is_err());
        assert!(validate_receipt("confirmed", None, 0).is_err());
    }

    #[test]
    fn conflicts_pin_one_case_per_command_identity() {
        assert!(!conflicts(&stored(), "company-1", &open()));
        let mut other = stored();
        other.company_id = "company-2".into();
        assert!(conflicts(&other, "company-1", &open()));
        let mut other = stored();
        other.payload = "{\"amount\":1400,\"room\":\"101\"}".into();
        assert!(conflicts(&other, "company-1", &open()));
        let mut other = stored();
        other.pair_id = "pair-2".into();
        assert!(conflicts(&other, "company-1", &open()));
        let mut other = stored();
        other.branch_id = None;
        assert!(conflicts(&other, "company-1", &open()));
        let mut other = stored();
        other.sent_at = 101;
        assert!(conflicts(&other, "company-1", &open()));
        let mut other = stored();
        other.assignee = "reviewer-2".into();
        assert!(conflicts(&other, "company-1", &open()));
    }

    #[test]
    fn error_shapes_are_exact() {
        let error = business(case_conflict());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_OUTCOME_CASE_CONFLICT");
        assert_eq!(error.message, "This command ID already has a different Inbox case.");
        let error = business(receipt_conflict());
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_OUTCOME_RECEIPT_CONFLICT");
        let error = business(not_found());
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "PAIR_OUTCOME_CASE_NOT_FOUND");
        let error = business(membership_required());
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "MEMBERSHIP_REQUIRED");
        let error = business(assignee_inactive());
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PAIR_OUTCOME_ASSIGNEE_INACTIVE");
        let error = business(invalid());
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PAIR_OUTCOME_CASE_INVALID");
    }

    #[test]
    fn only_assignment_requires_exactly_one_current_row() {
        assert!(only_assignment(vec![]).unwrap().is_none());
        let only = only_assignment(vec!["assignment-1".to_owned()]).unwrap();
        assert_eq!(only.map(|value| value.as_str().to_owned()), Some("assignment-1".to_owned()));
        assert!(
            only_assignment(vec!["assignment-1".to_owned(), "assignment-2".to_owned()])
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn sql_pins_one_case_tenant_reads_and_no_auto_decision() {
        assert!(SQL_INSERT_CASE.contains("ON CONFLICT (command_id) DO NOTHING"));
        assert!(SQL_SELECT_CASE_TENANT.contains("company_id=$2"));
        assert!(SQL_LIST_CASES.contains("company_id=$1"));
        assert!(SQL_LIST_CASES.contains("ORDER BY sent_at,command_id"));
        assert!(SQL_TOUCH_QUERY.contains("GREATEST(latest_query_at,$2)"));
        assert!(!SQL_RECORD_RECEIPT.contains("status="));
        assert!(!SQL_RECORD_RECEIPT.contains("decided"));
        assert!(!SQL_RECORD_RECEIPT.contains("closed"));
        assert!(!SQL_TOUCH_QUERY.contains("receipt_outcome"));
        assert!(SCHEMA_SQL.contains("command_id TEXT PRIMARY KEY"));
        assert!(SCHEMA_SQL.contains("status = 'open'"));
        assert!(SCHEMA_SQL.contains("latest_query_at >= sent_at"));
    }

    #[test]
    fn tenant_scoped_updates_do_not_reopen_resolved_case() {
        assert!(SQL_TOUCH_QUERY.contains("WHERE command_id=$1 AND company_id=$3"));
        assert!(SQL_RECORD_RECEIPT.contains("WHERE command_id=$1 AND company_id=$5"));
        assert!(SQL_TOUCH_QUERY.contains("GREATEST(latest_query_at,$2)"));
        assert!(!SQL_TOUCH_QUERY.contains("receipt_outcome="));
        assert!(!SQL_TOUCH_QUERY.contains("receipt_at="));
        assert!(!SQL_TOUCH_QUERY.contains("status="));
        assert!(!SQL_RECORD_RECEIPT.contains("status="));
        assert!(SQL_SELECT_CASE_TENANT.contains("company_id=$2"));
    }

    #[test]
    fn upsert_never_drops_conflicted_receipt_or_reopens_completed_case() {
        assert!(SQL_RECORD_RECEIPT.contains("receipt_outcome IS NULL"));
        assert!(SQL_SELECT_CASE_TENANT_FOR_UPDATE.contains("company_id=$2"));
        assert!(SQL_SELECT_CASE_TENANT_FOR_UPDATE.contains("FOR UPDATE"));
        assert!(SQL_TOUCH_QUERY.contains("GREATEST(latest_query_at,$2)"));
        assert!(!SQL_TOUCH_QUERY.contains("receipt_outcome="));
        assert!(!SQL_TOUCH_QUERY.contains("status="));
        let mut completed = stored();
        completed.receipt_outcome = Some("conflicted".into());
        completed.receipt_reason = Some("peer conflict".into());
        completed.receipt_at = Some(400);
        assert!(!conflicts(&completed, "company-1", &open()));
    }
}
