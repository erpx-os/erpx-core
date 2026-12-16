//! Owner-local PG command port for the retained lifecycle IAM
//! review transition (`applyLifecycleReview` in
//! `application/people-lifecycle.ts`, invoked from the identity-
//! access review framework as `people.lifecycle.*` reviews).
//!
//! Census — end-to-end retained flow (caller owns the Holding
//! transaction; the TS wrapper also asserts the IAM-owner
//! transaction, a composition/transaction concern):
//!
//! 1. Lock the case row `status='pending_review'`
//!    (`PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW`, `FOR UPDATE`);
//!    no row fails `PEOPLE_CHANGED` "The lifecycle request was
//!    changed or cancelled." — the lock + status predicate is
//!    the version/CAS guard (no version bind is read).
//! 2. Reject: case → `blocked`/`ACCESS_REVIEW_REJECTED`
//!    (`people_lifecycle_stmt_23`), assignments granted by the
//!    case revoked (`w_lifecycle_revoke_case_pg`), pending
//!    `iam_reviews` for the case → `failed`
//!    (`w_569a11c3d974`); return.
//! 3. Approve self-checks (403s): reviewer is the case person
//!    (`RD_TECH_REVIEWER_IS_PERSON` → `SELF_ACCESS_CHANGE`),
//!    then reviewer is the case creator
//!    (`pc_same_person_query`/`iam_same_person` →
//!    `INDEPENDENT_REVIEW_REQUIRED`).
//! 4. Kind `people.lifecycle.grant` only: lock the grant row
//!    (`PP_LOCK_LIFECYCLE_GRANT_ROW`); missing/already-assigned
//!    fails "This access request was already processed.";
//!    expired definition (`validUntil <= max(now, effective_at)`)
//!    fails "Refresh the expired access request."; the grant
//!    user must still be the case person
//!    (`RD_TECH_GRANT_USER_IS_PERSON`) else "The verified account
//!    link changed."; IAM validation + assignment insertion run
//!    through the injected [`LifecycleReviewGrantPort`] (the
//!    identity-access `validateIamGrant`/`insertIamGrant` steps
//!    stay owner-side there); then the assignment's
//!    `valid_from` bumps to the case effective time
//!    (`w_5d80557e76ba`) and the grant links it
//!    (`people_lifecycle_stmt_24`).
//! 5. When no unassigned grants remain for the case
//!    (`RD_LIFECYCLE_GRANT_UNASSIGNED` empty), the case →
//!    `scheduled` (`people_lifecycle_stmt_25`); otherwise it
//!    stays `pending_review` for the remaining grants.
//!
//! Every statement above is a registered plan executed verbatim
//! (lock plans, `native_command_sql` statements, read plans), or
//! a byte-exact identity-access write carried with provenance
//! (this crate has no identity-access dependency — the
//! `expense_ports` precedent). The IAM grant validate/insert
//! pair is the one deliberate injection point: composition binds
//! it to the identity-access owner functions.
//!
//! Documented divergence: the TS `grantInput.parse` (zod) runs
//! before the expiry/link checks and throws on malformed
//! definitions; here only `userId`/`validUntil` are extracted
//! (missing values read as expired/unlinked, surfacing the
//! retained messages) and full definition strictness stays with
//! the injected validate port, which runs after those checks.
use crate::adapters::native_command_sql::statement as command_statement;
use crate::adapters::native_lock_sql::{
    PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW, PP_LOCK_LIFECYCLE_GRANT_ROW, lock_statement,
};
use crate::adapters::native_read_sql::{
    RD_LIFECYCLE_GRANT_UNASSIGNED, RD_TECH_GRANT_USER_IS_PERSON, RD_TECH_REVIEWER_IS_PERSON,
    read_statement,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// A caller-connection grant-port future (identity-access binds).
pub type LifecycleReviewFuture<'a, T> = Pin<Box<dyn Future<Output = TxResult<T>> + Send + 'a>>;

/// Contract version of this port.
pub const CONTRACT_VERSION: &str = "people-payroll.lifecycle-review.v1";

/// The IAM review kind that carries a per-grant IAM assignment.
pub const GRANT_KIND: &str = "people.lifecycle.grant";

/// The actor facts the retained review binds, projected by the
/// binding from its IAM actor context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LifecycleReviewActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
}

/// The retained review decision (`approve` default, `reject`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LifecycleReviewDecision {
    Approve,
    Reject,
}

/// The review payload the identity-access framework dispatches
/// (`p.caseId`, plus `grantId`/`parentId` for grant reviews).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LifecycleReviewInput {
    pub case_id: String,
    pub grant_id: Option<String>,
    pub parent_id: Option<String>,
}

/// Identity-access IAM grant validation/insertion, bound by
/// composition to `validateIamGrant`/`insertIamGrant` on the
/// caller's connection. `insert_grant` returns the new
/// assignment id. The fail-loud default refuses grant reviews
/// so an unbound composition never fabricates an assignment.
pub trait LifecycleReviewGrantPort: Send {
    fn validate_grant<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a LifecycleReviewActor,
        definition: &'a Value,
        parent_id: &'a str,
    ) -> LifecycleReviewFuture<'a, ()>;

    fn insert_grant<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        actor: &'a LifecycleReviewActor,
        definition: &'a Value,
        parent_id: &'a str,
        source: &'a str,
        grant_row_id: &'a str,
    ) -> LifecycleReviewFuture<'a, String>;
}

/// Fail-loud grant port for unbound compositions.
pub struct NoLifecycleReviewGrantPort;

impl LifecycleReviewGrantPort for NoLifecycleReviewGrantPort {
    fn validate_grant<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _actor: &'a LifecycleReviewActor,
        _definition: &'a Value,
        _parent_id: &'a str,
    ) -> LifecycleReviewFuture<'a, ()> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "LIFECYCLE_REVIEW_GRANT_PORT_UNAVAILABLE",
                "The lifecycle IAM grant port is unavailable.",
            )
            .into())
        })
    }

    fn insert_grant<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _actor: &'a LifecycleReviewActor,
        _definition: &'a Value,
        _parent_id: &'a str,
        _source: &'a str,
        _grant_row_id: &'a str,
    ) -> LifecycleReviewFuture<'a, String> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "LIFECYCLE_REVIEW_GRANT_PORT_UNAVAILABLE",
                "The lifecycle IAM grant port is unavailable.",
            )
            .into())
        })
    }
}

fn changed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "PEOPLE_CHANGED", message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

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

/// Identity-access write `w_lifecycle_revoke_case_pg`
/// (`identity_write_generated.rs`, byte-exact; binds case id, now).
const SQL_REVOKE_CASE_GRANTS: &str = "UPDATE assignments SET revoked_at=$2,version=version+1 WHERE id IN (SELECT assignment_id FROM (SELECT \"id\", \"company_id\", \"case_id\", \"user_id\", \"grant_index\", \"definition\", \"review_id\", \"assignment_id\" FROM people_lifecycle_grants) people_lifecycle_grants WHERE case_id=$1) AND revoked_at IS NULL";

/// Identity-access write `w_569a11c3d974` (byte-exact; binds
/// company, case id).
const SQL_FAIL_CASE_REVIEWS: &str = "UPDATE iam_reviews SET status='failed',version=version+1 WHERE company_id=$1 AND payload->>'caseId'=$2 AND status='pending'";

/// Identity-access write `w_5d80557e76ba` (byte-exact; binds
/// assignment id, effective_at).
const SQL_ASSIGNMENT_VALID_FROM: &str =
    "UPDATE assignments SET valid_from=GREATEST(valid_from,$2) WHERE id=$1";

/// Identity-access control plan `pc_same_person_query`
/// (`SQL_SAME_PERSON_QUERY`, byte-exact; binds user a, user b,
/// company).
const SQL_SAME_PERSON: &str = "SELECT iam_same_person($1,$2,$3) same";

struct CaseRow {
    id: String,
    person_id: String,
    created_by: String,
    effective_at: i64,
}

fn definition_value(row: &sqlx::postgres::PgRow) -> TxResult<Value> {
    match row.try_get::<Value, _>("definition") {
        Ok(value) => Ok(value),
        Err(_) => {
            let text: String = row.try_get("definition")?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        }
    }
}

/// The retained `applyLifecycleReview(actor, kind, p, decision)`
/// transaction body (see module docs for the exact order).
/// `kind` is the IAM review kind string; only
/// [`GRANT_KIND`] takes the grant branch. The caller owns the
/// transaction (the case/grant row locks release at its end).
pub async fn apply_lifecycle_review<G: LifecycleReviewGrantPort>(
    connection: &mut PgConnection,
    actor: &LifecycleReviewActor,
    kind: &str,
    input: &LifecycleReviewInput,
    decision: LifecycleReviewDecision,
    grants: &mut G,
    now: TimestampMillis,
) -> TxResult<()> {
    let now_ms = now.get();
    let lock = lock_statement(PP_LOCK_LIFECYCLE_CASE_PENDING_REVIEW)
        .expect("lifecycle case pending-review lock plan must be registered");
    let case_row = sqlx::query(sqlx::AssertSqlSafe(numbered(lock.sql).as_str()))
        .bind(&actor.company_id)
        .bind(&input.case_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(case_row) = case_row else {
        return Err(changed("The lifecycle request was changed or cancelled.").into());
    };
    let case = CaseRow {
        id: case_row.try_get("id")?,
        person_id: case_row.try_get("person_id")?,
        created_by: case_row.try_get("created_by")?,
        effective_at: case_row.try_get("effective_at")?,
    };

    if decision == LifecycleReviewDecision::Reject {
        let stmt = command_statement("people_lifecycle_stmt_23")
            .expect("lifecycle stmt 23 must be registered");
        sqlx::query(sqlx::AssertSqlSafe(numbered(stmt.sql).as_str()))
            .bind(&case.id)
            .bind(now_ms)
            .execute(&mut *connection)
            .await?;
        sqlx::query(sqlx::AssertSqlSafe(SQL_REVOKE_CASE_GRANTS))
            .bind(&case.id)
            .bind(now_ms)
            .execute(&mut *connection)
            .await?;
        sqlx::query(sqlx::AssertSqlSafe(SQL_FAIL_CASE_REVIEWS))
            .bind(&actor.company_id)
            .bind(&case.id)
            .execute(&mut *connection)
            .await?;
        return Ok(());
    }

    // effect4: reviewer is the case person (RD_TECH_REVIEWER_IS_PERSON).
    let same_plan = read_statement(RD_TECH_REVIEWER_IS_PERSON)
        .expect("reviewer-is-person plan must be registered");
    let same_person: bool =
        sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(same_plan.sql).as_str()))
            .bind(&actor.company_id)
            .bind(&case.person_id)
            .bind(&actor.user_id)
            .fetch_one(&mut *connection)
            .await?;
    if same_person {
        return Err(forbidden(
            "SELF_ACCESS_CHANGE",
            "You cannot approve your own employment access.",
        )
        .into());
    }
    // effect5: reviewer is the case creator (pc_same_person_query).
    let creator_same: bool = sqlx::query_scalar::<_, bool>(SQL_SAME_PERSON)
        .bind(&actor.user_id)
        .bind(&case.created_by)
        .bind(&actor.company_id)
        .fetch_one(&mut *connection)
        .await?;
    if creator_same {
        return Err(forbidden(
            "INDEPENDENT_REVIEW_REQUIRED",
            "An independent reviewer must approve this HR request.",
        )
        .into());
    }

    if kind == GRANT_KIND {
        let grant_lock = lock_statement(PP_LOCK_LIFECYCLE_GRANT_ROW)
            .expect("lifecycle grant lock plan must be registered");
        let grant_row = match input.grant_id.as_deref() {
            Some(grant_id) => {
                sqlx::query(sqlx::AssertSqlSafe(numbered(grant_lock.sql).as_str()))
                    .bind(grant_id)
                    .bind(&actor.company_id)
                    .bind(&case.id)
                    .fetch_optional(&mut *connection)
                    .await?
            }
            None => None,
        };
        let Some(grant_row) = grant_row else {
            return Err(changed("This access request was already processed.").into());
        };
        let grant_row_id: String = grant_row.try_get("id")?;
        let assigned: Option<String> = grant_row.try_get("assignment_id")?;
        if assigned.is_some() {
            return Err(changed("This access request was already processed.").into());
        }
        let definition = definition_value(&grant_row)?;
        let valid_until = definition
            .get("validUntil")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if valid_until <= now_ms.max(case.effective_at) {
            return Err(changed("Refresh the expired access request.").into());
        }
        let grant_user_id = definition
            .get("userId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // effect6: grant user is still the case person.
        let ok_plan = read_statement(RD_TECH_GRANT_USER_IS_PERSON)
            .expect("grant-user-is-person plan must be registered");
        let link_ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(ok_plan.sql).as_str()))
            .bind(&actor.company_id)
            .bind(&case.person_id)
            .bind(grant_user_id)
            .fetch_one(&mut *connection)
            .await?;
        if !link_ok {
            return Err(changed("The verified account link changed.").into());
        }
        let parent_id = input.parent_id.as_deref().unwrap_or_default();
        grants
            .validate_grant(connection, actor, &definition, parent_id)
            .await?;
        let assignment = grants
            .insert_grant(
                connection,
                actor,
                &definition,
                parent_id,
                "lifecycle",
                &grant_row_id,
            )
            .await?;
        sqlx::query(sqlx::AssertSqlSafe(SQL_ASSIGNMENT_VALID_FROM))
            .bind(&assignment)
            .bind(case.effective_at)
            .execute(&mut *connection)
            .await?;
        let stmt = command_statement("people_lifecycle_stmt_24")
            .expect("lifecycle stmt 24 must be registered");
        sqlx::query(sqlx::AssertSqlSafe(numbered(stmt.sql).as_str()))
            .bind(&grant_row_id)
            .bind(&assignment)
            .execute(&mut *connection)
            .await?;
    }

    // effect9/10: schedule only when no unassigned grants remain.
    let unassigned_plan = read_statement(RD_LIFECYCLE_GRANT_UNASSIGNED)
        .expect("lifecycle grant-unassigned plan must be registered");
    let remaining: Vec<i32> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(unassigned_plan.sql).as_str()))
            .bind(&case.id)
            .fetch_all(&mut *connection)
            .await?;
    if remaining.is_empty() {
        let stmt = command_statement("people_lifecycle_stmt_25")
            .expect("lifecycle stmt 25 must be registered");
        sqlx::query(sqlx::AssertSqlSafe(numbered(stmt.sql).as_str()))
            .bind(&case.id)
            .bind(now_ms)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z
    const EFFECTIVE: i64 = NOW + 86_400_000;

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(user: &str) -> LifecycleReviewActor {
        LifecycleReviewActor {
            user_id: user.into(),
            company_id: "company".into(),
            assignment_id: format!("a-{user}"),
        }
    }

    /// Fake IAM grant port: inserts one minimal assignment row
    /// (identity-access validation/insertion proper stays with
    /// the composition binding) and records its calls.
    struct FakeGrants {
        validated: Vec<String>,
        inserted: Vec<(String, String, String)>,
    }

    impl FakeGrants {
        fn new() -> Self {
            Self {
                validated: Vec::new(),
                inserted: Vec::new(),
            }
        }
    }

    impl LifecycleReviewGrantPort for FakeGrants {
        fn validate_grant<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            _actor: &'a LifecycleReviewActor,
            definition: &'a Value,
            parent_id: &'a str,
        ) -> LifecycleReviewFuture<'a, ()> {
            self.validated.push(format!(
                "{parent_id}:{}",
                definition["userId"].as_str().unwrap_or_default()
            ));
            Box::pin(async move { Ok(()) })
        }

        fn insert_grant<'a>(
            &'a mut self,
            connection: &'a mut PgConnection,
            actor: &'a LifecycleReviewActor,
            definition: &'a Value,
            _parent_id: &'a str,
            source: &'a str,
            grant_row_id: &'a str,
        ) -> LifecycleReviewFuture<'a, String> {
            let user_id = definition["userId"].as_str().unwrap_or_default().to_owned();
            let assignment_id = format!("assignment-{grant_row_id}");
            self.inserted
                .push((grant_row_id.to_owned(), source.to_owned(), user_id.clone()));
            let company_id = actor.company_id.clone();
            Box::pin(async move {
                sqlx::query(
                    "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES($1,$2,'employee','[]',$3,NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,$4,$5)",
                )
                .bind(&assignment_id)
                .bind(&user_id)
                .bind(&company_id)
                .bind(source)
                .bind(grant_row_id)
                .execute(connection)
                .await?;
                Ok(assignment_id)
            })
        }
    }

    fn err_case(error: &PgTransactionError<BusinessError>) -> (FailureKind, &'static str, String) {
        match error {
            PgTransactionError::Business(error) => {
                (error.kind.clone(), error.code, error.message.to_owned())
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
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
        // One person per inflight case (people_case_inflight unique
        // index over company+person for pending/scheduled rows).
        sqlx::raw_sql(
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-a','user-a','company','Person A','TH','active',1,'fixture',0,0),\
             ('p-b','user-b','company','Person B','TH','active',1,'fixture',0,0),\
             ('p-c','user-c','company','Person C','TH','active',1,'fixture',0,0),\
             ('p-d','user-d','company','Person D','TH','active',1,'fixture',0,0),\
             ('p-e','user-e','company','Person E','TH','active',1,'fixture',0,0),\
             ('p-f','user-f','company','Person F','TH','active',1,'fixture',0,0),\
             ('p-reviewer','reviewer-user','company','Reviewer Person','TH','active',1,'fixture',0,0),\
             ('p-creator','creator-user','company','Creator Person','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-a','p-a','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-b','p-b','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-c','p-c','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-d','p-d','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-e','p-e','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-f','p-f','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-reviewer','p-reviewer','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0),\
             ('e-creator','p-creator','company',NULL,NULL,'employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('assignment-old','user-b','employee','[]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'lifecycle','g-reject');\
             INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES \
             ('case-approve','company','p-a','e-a','onboarding','pending_review',1,1768564800000,'{}','creator-user',1),\
             ('case-scheduled','company','p-f','e-f','onboarding','scheduled',1,1768564800000,'{}','creator-user',1),\
             ('case-reject','company','p-b','e-b','onboarding','pending_review',3,1768564800000,'{}','creator-user',1),\
             ('case-grant','company','p-c','e-c','onboarding','pending_review',1,1768564800000,'{}','creator-user',1),\
             ('case-grant2','company','p-d','e-d','onboarding','pending_review',1,1768564800000,'{}','creator-user',1),\
             ('case-expired','company','p-e','e-e','onboarding','pending_review',1,1768564800000,'{}','creator-user',1);\
             INSERT INTO people_lifecycle_grants(id,company_id,case_id,user_id,grant_index,definition,assignment_id) VALUES \
             ('g-reject','company','case-reject','user-b',0,'{\"userId\":\"user-b\",\"validUntil\":9999999999999}','assignment-old'),\
             ('g1','company','case-grant','user-c',0,'{\"userId\":\"user-c\",\"validUntil\":1768700000000,\"role\":\"employee\"}',NULL),\
             ('g1-b','company','case-grant2','user-d',0,'{\"userId\":\"user-d\",\"validUntil\":1768700000000,\"role\":\"employee\"}',NULL),\
             ('g2-b','company','case-grant2','user-d',1,'{\"userId\":\"user-d\",\"validUntil\":1768700000000,\"role\":\"employee\"}',NULL),\
             ('g-expired','company','case-expired','user-e',0,'{\"userId\":\"user-e\",\"validUntil\":1000,\"role\":\"employee\"}',NULL);\
             INSERT INTO iam_reviews(id,company_id,kind,payload,created_by,created_person,created_at,status,reason) VALUES \
             ('review-reject','company','people.lifecycle.grant','{\"caseId\":\"case-reject\"}','creator-user','p-creator',1,'pending','Grant access')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn case_state(
        connection: &mut PgConnection,
        case_id: &str,
    ) -> (String, i64, Option<String>) {
        sqlx::query_as::<_, (String, i64, Option<String>)>(
            "SELECT status,version::bigint,last_error FROM people_lifecycle_cases WHERE id=$1",
        )
        .bind(case_id)
        .fetch_one(&mut *connection)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn lifecycle_review_transitions_guards_and_grants_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut grants = FakeGrants::new();
            let reviewer = actor("reviewer-user");
            let input = |case_id: &str| LifecycleReviewInput {
                case_id: case_id.into(),
                grant_id: None,
                parent_id: None,
            };

            // Approve (non-grant kind): no grants remain, case
            // schedules with version+1 at the review instant.
            apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                "people.lifecycle.review",
                &input("case-approve"),
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(
                case_state(&mut transaction, "case-approve").await,
                ("scheduled".into(), 2, None)
            );

            // Stale/non-pending case: the lock predicate changes
            // nothing and reports the retained changed message.
            let error = apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                "people.lifecycle.review",
                &input("case-scheduled"),
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_case(&error),
                (
                    FailureKind::Conflict,
                    "PEOPLE_CHANGED",
                    "The lifecycle request was changed or cancelled.".into()
                )
            );

            // Forbidden actors: the case person themself, then the
            // case creator (independent-review rule).
            let target = actor("user-b");
            let error = apply_lifecycle_review(
                &mut transaction,
                &target,
                "people.lifecycle.review",
                &input("case-reject"),
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_case(&error),
                (
                    FailureKind::Forbidden,
                    "SELF_ACCESS_CHANGE",
                    "You cannot approve your own employment access.".into()
                )
            );
            let creator = actor("creator-user");
            let error = apply_lifecycle_review(
                &mut transaction,
                &creator,
                "people.lifecycle.review",
                &input("case-reject"),
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(err_case(&error).1, "INDEPENDENT_REVIEW_REQUIRED");

            // Reject: case blocked, granted assignment revoked,
            // pending IAM review failed — all in retained order.
            apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                GRANT_KIND,
                &input("case-reject"),
                LifecycleReviewDecision::Reject,
                &mut grants,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(
                case_state(&mut transaction, "case-reject").await,
                ("blocked".into(), 4, Some("ACCESS_REVIEW_REJECTED".into()))
            );
            let revoked: Option<i64> =
                sqlx::query_scalar("SELECT revoked_at FROM assignments WHERE id='assignment-old'")
                    .fetch_one(&mut *transaction)
                    .await
                    .unwrap();
            assert_eq!(revoked, Some(NOW));
            let review_status: String =
                sqlx::query_scalar("SELECT status FROM iam_reviews WHERE id='review-reject'")
                    .fetch_one(&mut *transaction)
                    .await
                    .unwrap();
            assert_eq!(review_status, "failed");

            // Grant approve: validate+insert through the port,
            // valid_from bumps to effective_at, grant links the
            // assignment, and with none unassigned the case schedules.
            apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                GRANT_KIND,
                &LifecycleReviewInput {
                    case_id: "case-grant".into(),
                    grant_id: Some("g1".into()),
                    parent_id: Some("parent-1".into()),
                },
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(grants.validated, vec!["parent-1:user-c".to_owned()]);
            assert_eq!(
                grants.inserted,
                vec![("g1".to_owned(), "lifecycle".to_owned(), "user-c".to_owned())]
            );
            let linked: Option<String> = sqlx::query_scalar(
                "SELECT assignment_id FROM people_lifecycle_grants WHERE id='g1'",
            )
            .fetch_one(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(linked.as_deref(), Some("assignment-g1"));
            let valid_from: i64 =
                sqlx::query_scalar("SELECT valid_from FROM assignments WHERE id='assignment-g1'")
                    .fetch_one(&mut *transaction)
                    .await
                    .unwrap();
            assert_eq!(valid_from, EFFECTIVE);
            assert_eq!(
                case_state(&mut transaction, "case-grant").await,
                ("scheduled".into(), 2, None)
            );

            // Grant approve with another grant still unassigned:
            // the case stays pending_review, version untouched.
            apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                GRANT_KIND,
                &LifecycleReviewInput {
                    case_id: "case-grant2".into(),
                    grant_id: Some("g1-b".into()),
                    parent_id: Some("parent-1".into()),
                },
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(
                case_state(&mut transaction, "case-grant2").await,
                ("pending_review".into(), 1, None)
            );

            // Expired grant definition refuses before the port runs.
            let inserted_before = grants.inserted.len();
            let error = apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                GRANT_KIND,
                &LifecycleReviewInput {
                    case_id: "case-expired".into(),
                    grant_id: Some("g-expired".into()),
                    parent_id: Some("parent-1".into()),
                },
                LifecycleReviewDecision::Approve,
                &mut grants,
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_case(&error),
                (
                    FailureKind::Conflict,
                    "PEOPLE_CHANGED",
                    "Refresh the expired access request.".into()
                )
            );
            assert_eq!(grants.inserted.len(), inserted_before);

            // Unbound grant port fails loud on a grant review.
            let mut none_port = NoLifecycleReviewGrantPort;
            let error = apply_lifecycle_review(
                &mut transaction,
                &reviewer,
                GRANT_KIND,
                &LifecycleReviewInput {
                    case_id: "case-grant2".into(),
                    grant_id: Some("g2-b".into()),
                    parent_id: Some("parent-1".into()),
                },
                LifecycleReviewDecision::Approve,
                &mut none_port,
                now(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                err_case(&error).1,
                "LIFECYCLE_REVIEW_GRANT_PORT_UNAVAILABLE"
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
