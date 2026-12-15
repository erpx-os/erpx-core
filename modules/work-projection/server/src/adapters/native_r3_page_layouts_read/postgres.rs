//! sqlx execution for the R3 page-layout read. The statement is the
//! byte-identical retained TypeScript projection with `?` replaced by sqlx's
//! `$n`; it is owned by this crate and never crosses the transport.

use crate::adapters::account_switcher_launcher::{plan_args, positional_sql};
use crate::adapters::native_r3_page_layouts_read::application::{
    PageLayoutsCommandPort, PageLayoutsReadPort, ReadFuture,
};
use crate::adapters::native_r3_page_layouts_read::domain::{
    CommandQuery, ReadQuery, guard_denied, idempotency_conflict, layout_json, project_snapshot,
    publish_authority_changed, replay_snapshot, version_conflict,
};
use crate::adapters::page_layouts_read::{PageLayoutRow, read_page_layout_rows, select_layouts};
use crate::domain::page_layouts::PageLayoutAction;
use erpx_collaboration_server::public::notification_statement::WORKFLOW_ASSERTION_CLEAR_SQL;
use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_identity_access_server::public::iam_mutation_guards::{
    IamGuardActor, IamGuardFacts, iam_mutation_guards,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use erpx_workflow_server::public::command_guards::work_context_guards;
use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_LAYOUT_UNAVAILABLE",
        "The native Work layout is unavailable.",
    )
}

fn transaction(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pg-backed owner reader. Composition injects one Holding-scoped pool; the
/// shared unit gives the read the same serializable snapshot as other Work
/// owner adapters. No authority is granted here.
pub struct PgPageLayoutRead {
    pool: DatabasePool,
}

impl PgPageLayoutRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PageLayoutsReadPort for PgPageLayoutRead {
    fn read(&self, query: ReadQuery) -> ReadFuture<'_, Vec<PageLayoutRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = query.company;
        let page_key = query.page_key;
        let user = query.user;
        let base = query.base;
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let page_key = page_key.clone();
                let user = user.clone();
                let base = base.clone();
                Box::pin(async move {
                    read_page_layout_rows(&mut *connection, &company, &page_key, &user, &base).await
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

/// Retained `wp_lock_page_layout` plan (`LOCK_PAGE_LAYOUT` in
/// `domain/native_read_registry.rs`) with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_LOCK_SQL: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";

/// Retained `wp_rd_page_layout_receipt` plan with `?` rewritten to `$1`.
pub const PAGE_LAYOUT_RECEIPT_SQL: &str =
    "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1";

/// Retained `wp_page_layout_save` statement (`adapters/owner_write_postgres.rs`
/// `WP_PAGE_LAYOUT_SAVE`), including its conflict target.
pub const PAGE_LAYOUT_SAVE_SQL: &str = "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at";

/// Retained `wp_page_layout_receipt_save` statement
/// (`WP_PAGE_LAYOUT_RECEIPT_SAVE` in the owner-write adapter).
pub const PAGE_LAYOUT_RECEIPT_SAVE_SQL: &str = "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

fn action_str(action: PageLayoutAction) -> &'static str {
    match action {
        PageLayoutAction::Save => "save",
        PageLayoutAction::Reset => "reset",
        PageLayoutAction::Publish => "publish",
    }
}

fn read_query(query: &CommandQuery) -> ReadQuery {
    ReadQuery {
        company: query.company.clone(),
        page_key: query.page_key.clone(),
        user: query.user.clone(),
        base: query.base.clone(),
        allowed_widget_ids: query.allowed_widget_ids.clone(),
        can_publish: query.can_publish,
    }
}

/// Retained `?` placeholders renumbered to sqlx `$n`, exactly as the landed
/// guided-intake/flow guard staging does for owner statements.
fn renumber(sql: &str) -> String {
    let placeholders = sql.matches('?').count();
    if placeholders == 0 {
        return sql.to_owned();
    }
    let mut rendered = String::with_capacity(sql.len() + placeholders * 3);
    let mut parts = sql.split('?');
    rendered.push_str(parts.next().unwrap_or_default());
    for index in 1..=placeholders {
        rendered.push('$');
        rendered.push_str(&index.to_string());
        rendered.push_str(parts.next().unwrap_or_default());
    }
    rendered
}

fn bind_values<'q>(
    mut query: sqlx::query::Query<
        'q,
        sqlx::Postgres,
        <sqlx::Postgres as sqlx::Database>::Arguments,
    >,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, <sqlx::Postgres as sqlx::Database>::Arguments> {
    for value in values {
        query = match value {
            Value::Null => query.bind(Option::<String>::None),
            Value::Bool(value) => query.bind(*value),
            Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
            Value::Number(number) if number.is_u64() => {
                query.bind(number.as_u64().unwrap_or(0) as i64)
            }
            Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
            Value::String(value) => query.bind(value.clone()),
            other => query.bind(other.to_string()),
        };
    }
    query
}

/// Whether a database error code is the retained guard denial (the
/// `command_assertions` trigger raises `23514` on a false predicate).
fn is_guard_denial(code: Option<&str>) -> bool {
    code == Some("23514")
}

fn stage_error(error: sqlx::Error) -> PgTransactionError<BusinessError> {
    let code = error
        .as_database_error()
        .and_then(|db| db.code().map(|code| code.into_owned()));
    if is_guard_denial(code.as_deref()) {
        PgTransactionError::Business(guard_denied())
    } else {
        error.into()
    }
}

/// Execute one owner guard statement (`?` binds) on the command
/// transaction. A denied assertion aborts the unit before any layout or
/// receipt write, exactly as the retained in-transaction batch.
async fn stage_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<(), PgTransactionError<BusinessError>> {
    if sql.matches('?').count() != values.len() {
        return Err(PgTransactionError::Business(unavailable()));
    }
    let rendered = renumber(sql);
    bind_values(sqlx::query(sqlx::AssertSqlSafe(rendered.as_str())), values)
        .execute(&mut *connection)
        .await
        .map_err(stage_error)?;
    Ok(())
}

async fn plan_row_exists(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<bool, PgTransactionError<BusinessError>> {
    let planned = identity_plan(kind, values)?;
    let row = sqlx::query_with(
        sqlx::AssertSqlSafe(positional_sql(planned.sql)),
        plan_args(&planned.values)?,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(row.is_some())
}

/// Pure guard-actor construction from the captured binds. Mirrors the
/// retained TS actors: work authority always present on this branch, IAM
/// facts carried verbatim (absent versions bind null downstream).
fn guard_actors(query: &CommandQuery) -> Result<(CommandActor, IamGuardActor), BusinessError> {
    let guards = &query.guards;
    let assignment_id = query.assignment.clone().unwrap_or_default();
    let scope_kind = if guards.department_id.is_some() {
        "department"
    } else if guards.branch_id.is_some() {
        "branch"
    } else {
        "holding"
    };
    let command_actor = CommandActor {
        user_id: UserId::new(query.user.clone())?,
        assignment_id: AssignmentId::new(assignment_id.clone())?,
        role: guards.role.clone(),
        company_id: CompanyId::new(query.company.clone())?,
        branch_id: guards
            .branch_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
        department_id: guards
            .department_id
            .clone()
            .map(CommandField::Value)
            .unwrap_or(CommandField::Null),
        authority: CommandField::Value(WorkAuthority {
            session_id: guards.session_id.clone(),
            revision: guards.revision,
            assignment_version: guards.assignment_version,
        }),
        iam: CommandField::Omitted,
        assignment_scope_kind: scope_kind.to_owned(),
        assignment_scope_node_id: guards
            .department_id
            .clone()
            .or_else(|| guards.branch_id.clone()),
    };
    let iam_actor = IamGuardActor {
        user_id: query.user.clone(),
        company_id: query.company.clone(),
        assignment_id,
        role: guards.role.clone(),
        session_id: Some(guards.session_id.clone()),
        iam: Some(IamGuardFacts {
            queued_assignment_version: guards.queued_assignment_version,
            identity_version: guards.identity_version,
            emergency_until: guards.emergency_until,
            role_revision: guards.role_revision,
            hr_appointment_version: guards.hr_appointment_version,
        }),
    };
    Ok((command_actor, iam_actor))
}

/// Stage the retained holdings-branch effects in TS order inside the
/// command transaction: work guards, IAM guards, assertion clear, then
/// (publish only) the company-authority recheck. Any failure returns
/// before the receipt read, so the unit rolls back with no write.
async fn stage_holdings_guards(
    connection: &mut PgConnection,
    query: &CommandQuery,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let (command_actor, iam_actor) = guard_actors(query).map_err(PgTransactionError::Business)?;
    let work = work_context_guards(connection, &command_actor, &query.key)
        .map_err(PgTransactionError::Business)?;
    for statement in &work {
        stage_statement(connection, &statement.sql, &statement.values).await?;
    }
    let iam = iam_mutation_guards(connection, &iam_actor, &query.key)
        .map_err(PgTransactionError::Business)?;
    for statement in &iam {
        stage_statement(connection, &statement.sql, &statement.values).await?;
    }
    stage_statement(
        connection,
        WORKFLOW_ASSERTION_CLEAR_SQL,
        &[Value::String(query.key.clone())],
    )
    .await?;
    if query.input.action == PageLayoutAction::Publish {
        let assignment = query.assignment.as_deref().unwrap_or_default();
        let authorized = plan_row_exists(
            connection,
            "pc_staff_company_authority",
            &[
                json!(assignment),
                json!(query.company),
                json!("organization.manage"),
                json!(now),
                json!(now),
            ],
        )
        .await?;
        if !authorized {
            return Err(publish_authority_changed().into());
        }
    }
    Ok(())
}

/// Pg-backed owner writer. One transaction proves the retained holding
/// command sequence: advisory lock on `company:base:pageKey`, in-tx guard
/// staging (work/IAM guards, assertion clear, publish recheck), receipt
/// replay/conflict, expected-version fence, layout upsert, re-read and
/// receipt insert. `run_once` keeps the admitted transaction single-shot,
/// matching the retained `db.transaction` call. No authority is granted
/// here: composition resolved the verified context (and its guard binds)
/// before dispatch; the guards revalidate them on this connection.
pub struct PgPageLayoutCommand {
    pool: DatabasePool,
}

impl PgPageLayoutCommand {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PageLayoutsCommandPort for PgPageLayoutCommand {
    fn command(
        &self,
        query: CommandQuery,
        request_hash: String,
        now: i64,
    ) -> ReadFuture<'_, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let query = query.clone();
                let request_hash = request_hash.clone();
                Box::pin(async move {
                    let scope = format!("{}:{}:{}", query.company, query.base, query.page_key);
                    sqlx::query(PAGE_LAYOUT_LOCK_SQL)
                        .bind(scope)
                        .execute(&mut *connection)
                        .await?;
                    // Retained order: guards + clear (+ publish recheck)
                    // stage before the receipt read, inside this same unit.
                    stage_holdings_guards(&mut *connection, &query, now).await?;
                    let prior = sqlx::query(PAGE_LAYOUT_RECEIPT_SQL)
                        .bind(&query.key)
                        .fetch_optional(&mut *connection)
                        .await?;
                    if let Some(prior) = prior {
                        let prior_hash: String = prior.try_get("request_hash")?;
                        if prior_hash != request_hash {
                            return Err(idempotency_conflict().into());
                        }
                        let result_json: String = prior.try_get("result_json")?;
                        return replay_snapshot(
                            &result_json,
                            &query.allowed_widget_ids,
                            query.can_publish,
                        )
                        .map_err(PgTransactionError::from);
                    }
                    let before_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let (personal_row, organization_row) =
                        select_layouts(&before_rows, &query.user);
                    let publish = query.input.action == PageLayoutAction::Publish;
                    let current = if publish {
                        organization_row.map_or(0, |row| row.version)
                    } else {
                        personal_row.map_or(0, |row| row.version)
                    };
                    if current != query.input.expected_version {
                        return Err(version_conflict().into());
                    }
                    let value = if query.input.action == PageLayoutAction::Reset {
                        None
                    } else {
                        query.input.layout.as_ref().map(layout_json)
                    };
                    let owner = if publish {
                        "organization"
                    } else {
                        query.user.as_str()
                    };
                    let owner_base = if publish { "*" } else { query.base.as_str() };
                    sqlx::query(PAGE_LAYOUT_SAVE_SQL)
                        .bind(&query.company)
                        .bind(owner)
                        .bind(owner_base)
                        .bind(&query.page_key)
                        .bind(value)
                        .bind(current + 1)
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    let after_rows = read_page_layout_rows(
                        &mut *connection,
                        &query.company,
                        &query.page_key,
                        &query.user,
                        &query.base,
                    )
                    .await?;
                    let after = project_snapshot(&after_rows, &read_query(&query))?;
                    sqlx::query(PAGE_LAYOUT_RECEIPT_SAVE_SQL)
                        .bind(&query.key)
                        .bind(&request_hash)
                        .bind(serde_json::to_string(&after).unwrap_or_default())
                        .bind(&query.user)
                        .bind(&query.company)
                        .bind(&query.base)
                        .bind(&query.page_key)
                        .bind(action_str(query.input.action))
                        .bind(now)
                        .execute(&mut *connection)
                        .await?;
                    Ok(after)
                })
            })
            .await
            .map_err(transaction)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::page_layouts_read::PAGE_LAYOUTS_READ_SQL;

    #[test]
    fn owner_statement_is_the_retained_predicate_and_projection() {
        // The pinned literal is the TypeScript statement with `?` -> `$n`.
        assert_eq!(
            PAGE_LAYOUTS_READ_SQL,
            "SELECT owner_id,layout_json,version FROM page_layouts WHERE company_id=$1 AND page_key=$2 AND ((owner_id=$3 AND workspace_base=$4) OR (owner_id=$5 AND workspace_base=$6))"
        );
        assert_eq!(PAGE_LAYOUTS_READ_SQL.matches('$').count(), 6);
    }

    #[test]
    fn persistence_failures_are_unavailable_not_leaked_details() {
        let error = transaction(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "pool_unavailable",
            ),
        ));
        assert_eq!(error.code, "WORK_LAYOUT_UNAVAILABLE");
    }

    #[test]
    fn command_statements_are_the_retained_owner_sql() {
        assert_eq!(
            PAGE_LAYOUT_LOCK_SQL,
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SQL,
            "SELECT request_hash,result_json FROM page_layout_receipts WHERE id=$1"
        );
        assert_eq!(
            PAGE_LAYOUT_SAVE_SQL,
            "INSERT INTO page_layouts(company_id,owner_id,workspace_base,page_key,layout_json,version,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,owner_id,workspace_base,page_key) DO UPDATE SET layout_json=excluded.layout_json,version=excluded.version,updated_at=excluded.updated_at"
        );
        assert_eq!(
            PAGE_LAYOUT_RECEIPT_SAVE_SQL,
            "INSERT INTO page_layout_receipts(id,request_hash,result_json,actor_id,company_id,workspace_base,page_key,action,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"
        );
    }

    #[test]
    fn conflicts_keep_their_retained_codes() {
        assert_eq!(idempotency_conflict().code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(version_conflict().code, "VERSION_CONFLICT");
        let business = transaction(PgTransactionError::Business(version_conflict()));
        assert_eq!(business.code, "VERSION_CONFLICT");
    }

    fn guard_query() -> CommandQuery {
        use crate::adapters::native_r3_page_layouts_read::domain::HoldingsGuardBinds;
        use crate::domain::page_layouts::PageLayoutInput;
        CommandQuery {
            company: "acme-co".into(),
            page_key: "people-directory".into(),
            user: "user-1".into(),
            base: "/holdings/acme/people".into(),
            assignment: Some("assignment-1".into()),
            allowed_widget_ids: std::collections::BTreeSet::from(["w1".to_owned()]),
            can_publish: true,
            guards: HoldingsGuardBinds {
                session_id: "session-1".into(),
                revision: 2,
                assignment_version: 3,
                role: "hr_admin".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                queued_assignment_version: Some(3),
                identity_version: Some(9),
                emergency_until: Some(11),
                role_revision: Some(13),
                hr_appointment_version: None,
            },
            key: "wp-layout:save:1".into(),
            input: PageLayoutInput {
                action: crate::domain::page_layouts::PageLayoutAction::Save,
                expected_version: 0,
                layout: None,
            },
        }
    }

    #[test]
    fn guard_actors_carry_the_captured_binds_verbatim() {
        let (command, iam) = guard_actors(&guard_query()).unwrap();
        assert_eq!(command.user_id.as_str(), "user-1");
        assert_eq!(command.assignment_id.as_str(), "assignment-1");
        assert_eq!(command.company_id.as_str(), "acme-co");
        assert_eq!(command.role, "hr_admin");
        assert_eq!(
            command.branch_id,
            CommandField::Value("branch-1".to_owned())
        );
        assert_eq!(command.department_id, CommandField::Null);
        let CommandField::Value(authority) = &command.authority else {
            panic!("holdings branch always carries work authority");
        };
        assert_eq!(authority.session_id, "session-1");
        assert_eq!(authority.revision, 2);
        assert_eq!(authority.assignment_version, 3);
        assert_eq!(command.assignment_scope_kind, "branch");
        assert_eq!(iam.session_id.as_deref(), Some("session-1"));
        assert_eq!(iam.role, "hr_admin");
        let facts = iam.iam.expect("iam facts present");
        assert_eq!(facts.queued_assignment_version, Some(3));
        assert_eq!(facts.identity_version, Some(9));
        assert_eq!(facts.emergency_until, Some(11));
        assert_eq!(facts.role_revision, Some(13));
        assert_eq!(facts.hr_appointment_version, None);
    }

    #[test]
    fn guard_staging_renumbers_and_classifies_denials() {
        assert_eq!(renumber("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(renumber("SELECT 1"), "SELECT 1");
        assert_eq!(
            WORKFLOW_ASSERTION_CLEAR_SQL,
            "DELETE FROM command_assertions WHERE command_id=?"
        );
        assert!(is_guard_denial(Some("23514")));
        assert!(!is_guard_denial(Some("23505")));
        assert!(!is_guard_denial(None));
        assert_eq!(guard_denied().code, "WORK_CONTEXT_CHANGED");
        assert_eq!(publish_authority_changed().code, "LAYOUT_PUBLISH_FORBIDDEN");
        assert_eq!(
            publish_authority_changed().message,
            "Your organization authority changed."
        );
    }
}
