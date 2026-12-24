//! PostgreSQL adapter for the customer follow-up work read.
//!
//! Executes the registered follow-up `list` plans
//! ([`RD_FOLLOWUP_LIST_TRUE`], [`RD_FOLLOWUP_LIST_PURCHASE_READ`],
//! [`RD_FOLLOWUP_LIST_PURCHASE_DENY`]) and, for the enforced purchase
//! filter, the `sales_rd_followup_filter_*` plans on the caller's
//! already-open serializable Holding transaction — the same statements
//! the retained TypeScript `customerFollowupWork` ran through the
//! native owner-read transport. No SQL is duplicated here: each
//! statement is resolved through [`read_statement`] and only its `?`
//! markers are converted to Postgres positional binds. The caller owns
//! the transaction; this adapter never commits. Purchase facts are
//! read on the same connection through the Commercial capability
//! reader after the retained current-assignment authority re-check
//! ([`RD_FOLLOWUP_AUTHORITY`]), exactly as `followupPurchasedAccess`
//! did for the work source (no source-row target). Rows return in the
//! retained list order (`due_date, id`).

use crate::adapters::native_sales_read_sql::{
    RD_FOLLOWUP_AUTHORITY, RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES,
    RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES, RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES,
    RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES, RD_FOLLOWUP_LIST_PURCHASE_DENY,
    RD_FOLLOWUP_LIST_PURCHASE_READ, RD_FOLLOWUP_LIST_TRUE, read_statement,
};
use crate::application::customer_followup_work::{
    CustomerFollowupWorkFuture, CustomerFollowupWorkRead,
};
use crate::domain::customer_followup_work::{
    CAPABILITY_ORDERS, CAPABILITY_QUOTES, CustomerFollowupPurchaseFilterFact,
    CustomerFollowupWorkPurchases, CustomerFollowupWorkRow, FollowupCapabilityPurchase,
    source_invalid_work,
};
use crate::domain::followups::{FollowupActor, access_changed};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Convert a registered plan's `?` markers to Postgres `$n` binds, in
/// placeholder order. No follow-up work statement contains a literal
/// `?` beyond these markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn bind<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(None::<&str>),
            Value::Bool(flag) => query.bind(*flag),
            Value::Number(number) => query.bind(number.as_i64()),
            other => panic!("unsupported follow-up work bind: {other:?}"),
        };
    }
    query
}

fn text(value: Option<&str>) -> Value {
    value.map_or(Value::Null, |value| Value::String(value.to_owned()))
}

/// The retained `list` plan for this mode/permission pair: the TRUE
/// variant whenever enforcement is not active, otherwise the enforced
/// projection variant matching `commerce.read`.
fn list_plan(mode: PackageEnforcementMode, can_read: bool) -> &'static str {
    match mode {
        PackageEnforcementMode::Enforced if can_read => RD_FOLLOWUP_LIST_PURCHASE_READ,
        PackageEnforcementMode::Enforced => RD_FOLLOWUP_LIST_PURCHASE_DENY,
        _ => RD_FOLLOWUP_LIST_TRUE,
    }
}

/// Page size for the caller-unit list read, mirroring the TypeScript
/// Shape-A adapters: each execute is bounded by `LIMIT ?` at this size
/// and `rows` loops on the `(due_date,id)` cursor until a short page.
const LIST_PAGE: usize = 500;

/// Bind values for [`list_plan`] in exact placeholder order: the scope
/// tuple `[company, branch, branch, department, department]`, then —
/// only under enforcement — the purchase-projection tuple
/// `[branch, branch, department, department, assignment, user, role]`,
/// then the unbounded id/order pair `[null, null, null, null]` the
/// retained work read binds (no single-row or single-order filter),
/// then the Shape-A cursor tail `[cursorDue, cursorDue, cursorId,
/// limit]` (first page binds `''` sentinels).
fn list_values(
    actor: &FollowupActor,
    mode: PackageEnforcementMode,
    order: Option<&str>,
    due: &str,
    cursor: &str,
) -> Vec<Value> {
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let mut values = vec![
        Value::String(actor.company_id.clone()),
        text(branch),
        text(branch),
        text(department),
        text(department),
    ];
    if mode == PackageEnforcementMode::Enforced {
        values.extend([
            text(branch),
            text(branch),
            text(department),
            text(department),
            Value::String(actor.assignment_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.role.clone()),
        ]);
    }
    values.extend([Value::Null, Value::Null, text(order), text(order)]);
    values.extend([
        Value::String(due.to_owned()),
        Value::String(due.to_owned()),
        Value::String(cursor.to_owned()),
        Value::Number((LIST_PAGE as i64).into()),
    ]);
    values
}

/// The retained filter plan for this permission pair.
fn filter_plan(can_read: bool, can_sell: bool) -> &'static str {
    match (can_read, can_sell) {
        (true, true) => RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES,
        (true, false) => RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES,
        (false, true) => RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES,
        (false, false) => RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES,
    }
}

/// Bind values for [`filter_plan`] in exact placeholder order:
/// `[assignment, user, role, user, company, joined_ids]` then the
/// purchase-projection tuple, as `filterFollowupPurchasedWork` bound.
fn filter_values(actor: &FollowupActor, ids: &[String]) -> Vec<Value> {
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    vec![
        Value::String(actor.assignment_id.clone()),
        Value::String(actor.user_id.clone()),
        Value::String(actor.role.clone()),
        Value::String(actor.user_id.clone()),
        Value::String(actor.company_id.clone()),
        Value::String(ids.join(",")),
        text(branch),
        text(branch),
        text(department),
        text(department),
        Value::String(actor.assignment_id.clone()),
        Value::String(actor.user_id.clone()),
        Value::String(actor.role.clone()),
    ]
}

fn eligible(value: i64) -> Result<bool, BusinessError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(source_invalid_work()),
    }
}

fn purchase(
    access: &erpx_commercial_server::public::capability_decision::PurchasedAccess,
) -> FollowupCapabilityPurchase {
    FollowupCapabilityPurchase {
        new_work: access.new_work,
        settle_existing: access.settle_existing,
        history: access.history,
    }
}

pub struct PgCustomerFollowupWork<'c> {
    connection: &'c mut PgConnection,
    mode: PackageEnforcementMode,
}

impl<'c> PgCustomerFollowupWork<'c> {
    pub fn new(connection: &'c mut PgConnection, mode: PackageEnforcementMode) -> Self {
        Self { connection, mode }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("CUSTOMER_FOLLOWUP_WORK_TRANSACTION_REQUIRED").into(),
            );
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(
                PersistenceError::new("CUSTOMER_FOLLOWUP_WORK_SERIALIZABLE_REQUIRED").into(),
            );
        }
        Ok(())
    }

    async fn fetch(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
        let statement = read_statement(kind).ok_or_else(|| Error::from(source_invalid_work()))?;
        if statement.bind_count != values.len() {
            return Err(source_invalid_work().into());
        }
        bind(
            sqlx::query(AssertSqlSafe(positional(statement.sql))),
            &values,
        )
        .fetch_all(&mut *self.connection)
        .await
        .map_err(Error::from)
    }

    async fn accesses(
        &mut self,
        actor: &FollowupActor,
        now: TimestampMillis,
    ) -> Result<Option<CustomerFollowupWorkPurchases>, Error> {
        if self.mode == PackageEnforcementMode::Disabled {
            return Ok(None);
        }
        self.ready().await?;
        // Retained `followupPurchasedAccess` authority re-check for the
        // work source: no source-row target, so the actor's selected
        // branch/department scope is the witness.
        let allowed: bool = {
            let statement = read_statement(RD_FOLLOWUP_AUTHORITY)
                .ok_or_else(|| Error::from(source_invalid_work()))?;
            let values = vec![
                Value::String(actor.assignment_id.clone()),
                Value::String(actor.user_id.clone()),
                Value::String(actor.role.clone()),
                Value::String(actor.company_id.clone()),
                text(actor.branch_id.as_deref()),
                text(actor.department_id.as_deref()),
            ];
            let rows = bind(
                sqlx::query(AssertSqlSafe(positional(statement.sql))),
                &values,
            )
            .fetch_one(&mut *self.connection)
            .await?;
            rows.try_get("allowed")?
        };
        if !allowed {
            return Err(access_changed().into());
        }
        let catalogue = current_package_catalogue()?;
        let company = CompanyId::new(actor.company_id.clone())?;
        let capabilities = [CAPABILITY_QUOTES.to_owned(), CAPABILITY_ORDERS.to_owned()];
        let read = PgCapabilityDecisionReader::new(company, &mut *self.connection, &catalogue)
            .accesses(&capabilities, self.mode, now)
            .await?;
        let quotes = read
            .get(CAPABILITY_QUOTES)
            .map(purchase)
            .ok_or_else(|| Error::from(source_invalid_work()))?;
        let orders = read
            .get(CAPABILITY_ORDERS)
            .map(purchase)
            .ok_or_else(|| Error::from(source_invalid_work()))?;
        Ok(Some(CustomerFollowupWorkPurchases { quotes, orders }))
    }

    async fn rows(&mut self, actor: &FollowupActor) -> Result<Vec<CustomerFollowupWorkRow>, Error> {
        self.ready().await?;
        let kind = list_plan(self.mode, actor.can("commerce.read"));
        // Shape-A paging on the caller's serializable unit: pages share
        // one snapshot, so the loop preserves the complete set exactly
        // (no straddle). First page binds '' sentinels.
        let mut out = Vec::new();
        let (mut due, mut cursor) = (String::new(), String::new());
        loop {
            let raw = self
                .fetch(kind, list_values(actor, self.mode, None, &due, &cursor))
                .await?;
            let full = raw.len() == LIST_PAGE;
            if full {
                let last = raw.last().expect("full page has a last row");
                due = last.try_get("due_date")?;
                cursor = last.try_get("id")?;
            }
            for raw in raw {
                let row = CustomerFollowupWorkRow {
                    id: raw.try_get("id")?,
                    customer_name: raw.try_get("customer_name")?,
                    next_action: raw.try_get("next_action")?,
                    status: raw.try_get("status")?,
                    updated_at: raw.try_get("updated_at")?,
                    due_date: raw.try_get("due_date")?,
                    owner_id: raw.try_get("owner_id")?,
                    owner_name: raw.try_get("owner_name")?,
                    // The CASE flag is INT4; widen after the 0/1 check.
                    owner_eligible: eligible(i64::from(raw.try_get::<i32, _>("owner_eligible")?))?,
                    created_by: raw.try_get("created_by")?,
                };
                out.push(row);
            }
            if !full {
                break;
            }
        }
        for row in &out {
            row.validate_source().map_err(Error::from)?;
        }
        Ok(out)
    }

    async fn ids(&mut self, actor: &FollowupActor, order_id: &str) -> Result<Vec<String>, Error> {
        self.ready().await?;
        let kind = list_plan(self.mode, actor.can("commerce.read"));
        let mut out = Vec::new();
        let (mut due, mut cursor) = (String::new(), String::new());
        loop {
            let raw = self
                .fetch(
                    kind,
                    list_values(actor, self.mode, Some(order_id), &due, &cursor),
                )
                .await?;
            let full = raw.len() == LIST_PAGE;
            if full {
                let last = raw.last().expect("full page has a last row");
                due = last.try_get("due_date")?;
                cursor = last.try_get("id")?;
            }
            for raw in raw {
                out.push(raw.try_get("id")?);
            }
            if !full {
                break;
            }
        }
        Ok(out)
    }

    pub async fn followup_ids(
        &mut self,
        actor: &FollowupActor,
        order_id: &str,
    ) -> Result<Vec<String>, BusinessError> {
        match self.ids(actor, order_id).await {
            Ok(ids) => Ok(ids),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
        }
    }

    async fn filter(
        &mut self,
        actor: &FollowupActor,
        ids: &[String],
    ) -> Result<Vec<CustomerFollowupPurchaseFilterFact>, Error> {
        self.ready().await?;
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let kind = filter_plan(actor.can("commerce.read"), actor.can("commerce.sales"));
        let raw = self.fetch(kind, filter_values(actor, ids)).await?;
        let mut out = Vec::with_capacity(raw.len());
        for raw in raw {
            out.push(CustomerFollowupPurchaseFilterFact {
                id: raw.try_get("id")?,
                order_kind: raw.try_get("order_kind")?,
                can_act: raw.try_get("can_act")?,
            });
        }
        for fact in &out {
            fact.validate_source().map_err(Error::from)?;
        }
        Ok(out)
    }
}

impl CustomerFollowupWorkRead for PgCustomerFollowupWork<'_> {
    fn purchase_accesses<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
        now: TimestampMillis,
    ) -> CustomerFollowupWorkFuture<'a, Option<CustomerFollowupWorkPurchases>> {
        Box::pin(async move {
            match self.accesses(actor, now).await {
                Ok(found) => Ok(found),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
            }
        })
    }

    fn work_rows<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupWorkRow>> {
        Box::pin(async move {
            match self.rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
            }
        })
    }

    fn purchase_filter<'a>(
        &'a mut self,
        actor: &'a FollowupActor,
        ids: &'a [String],
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupPurchaseFilterFact>> {
        Box::pin(async move {
            match self.filter(actor, ids).await {
                Ok(facts) => Ok(facts),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(
        branch: Option<&str>,
        department: Option<&str>,
        permissions: &[&str],
    ) -> FollowupActor {
        FollowupActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: branch.map(|value| value.to_owned()),
            department_id: department.map(|value| value.to_owned()),
            assignment_id: "assignment-owner".into(),
            role: "sales_manager".into(),
            session_id: None,
            assignment_version: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[test]
    fn registered_plans_are_the_exact_work_reads() {
        for (kind, binds) in [
            (RD_FOLLOWUP_LIST_TRUE, 13usize),
            (RD_FOLLOWUP_LIST_PURCHASE_READ, 20),
            (RD_FOLLOWUP_LIST_PURCHASE_DENY, 20),
            (RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES, 13),
            (RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES, 13),
            (RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES, 13),
            (RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES, 13),
            (RD_FOLLOWUP_AUTHORITY, 6),
        ] {
            let statement =
                read_statement(kind).unwrap_or_else(|| panic!("registered plan: {kind}"));
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(statement.scope, "holding", "{kind}");
        }
        assert!(
            read_statement(RD_FOLLOWUP_LIST_TRUE)
                .unwrap()
                .sql
                .starts_with("SELECT c.*,(SELECT legal_name")
        );
        assert!(read_statement("sales_rd_followup_list_missing").is_none());
    }

    #[test]
    fn plan_selection_matches_the_retained_list_and_filter_choices() {
        use PackageEnforcementMode::{Disabled, Enforced, Shadow};
        assert_eq!(list_plan(Disabled, true), RD_FOLLOWUP_LIST_TRUE);
        assert_eq!(list_plan(Disabled, false), RD_FOLLOWUP_LIST_TRUE);
        assert_eq!(list_plan(Shadow, true), RD_FOLLOWUP_LIST_TRUE);
        assert_eq!(list_plan(Enforced, true), RD_FOLLOWUP_LIST_PURCHASE_READ);
        assert_eq!(list_plan(Enforced, false), RD_FOLLOWUP_LIST_PURCHASE_DENY);
        assert_eq!(
            filter_plan(true, true),
            RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES
        );
        assert_eq!(
            filter_plan(true, false),
            RD_FOLLOWUP_FILTER_PURCHASE_READ_NOSALES
        );
        assert_eq!(
            filter_plan(false, true),
            RD_FOLLOWUP_FILTER_PURCHASE_DENY_SALES
        );
        assert_eq!(
            filter_plan(false, false),
            RD_FOLLOWUP_FILTER_PURCHASE_DENY_NOSALES
        );
    }

    #[test]
    fn list_values_bind_scope_then_projection_then_unbounded_pair() {
        let scoped = actor(Some("branch"), Some("dept"), &["commerce.read"]);
        assert_eq!(
            list_values(&scoped, PackageEnforcementMode::Disabled, None, "", ""),
            vec![
                Value::String("company".into()),
                Value::String("branch".into()),
                Value::String("branch".into()),
                Value::String("dept".into()),
                Value::String("dept".into()),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::String("".into()),
                Value::String("".into()),
                Value::String("".into()),
                Value::Number(500.into()),
            ]
        );
        let enforced = list_values(
            &scoped,
            PackageEnforcementMode::Enforced,
            None,
            "2026-01-02",
            "followup-9",
        );
        assert_eq!(enforced.len(), 20);
        assert_eq!(
            enforced[5..12],
            [
                Value::String("branch".into()),
                Value::String("branch".into()),
                Value::String("dept".into()),
                Value::String("dept".into()),
                Value::String("assignment-owner".into()),
                Value::String("owner".into()),
                Value::String("sales_manager".into()),
            ]
        );
        assert!(enforced[12..16].iter().all(|value| value.is_null()));
        assert_eq!(
            enforced[16..],
            [
                Value::String("2026-01-02".into()),
                Value::String("2026-01-02".into()),
                Value::String("followup-9".into()),
                Value::Number(500.into()),
            ]
        );
        let wide = actor(None, None, &["commerce.read"]);
        let values = list_values(&wide, PackageEnforcementMode::Enforced, None, "", "");
        assert!(values[1..5].iter().all(|value| value.is_null()));
        assert!(values[5..9].iter().all(|value| value.is_null()));
    }

    #[test]
    fn list_values_bind_the_order_pair_for_ids_reads() {
        let scoped = actor(Some("branch"), Some("dept"), &["commerce.read"]);
        let values = list_values(
            &scoped,
            PackageEnforcementMode::Disabled,
            Some("order-1"),
            "",
            "",
        );
        assert_eq!(values.len(), 13);
        assert_eq!(values[5], Value::Null);
        assert_eq!(values[6], Value::Null);
        assert_eq!(values[7], Value::String("order-1".into()));
        assert_eq!(values[8], Value::String("order-1".into()));
        let enforced = list_values(
            &scoped,
            PackageEnforcementMode::Enforced,
            Some("order-1"),
            "2026-01-02",
            "followup-9",
        );
        assert_eq!(enforced.len(), 20);
        assert_eq!(enforced[12], Value::Null);
        assert_eq!(enforced[13], Value::Null);
        assert_eq!(enforced[14], Value::String("order-1".into()));
        assert_eq!(enforced[15], Value::String("order-1".into()));
        assert_eq!(enforced[16], Value::String("2026-01-02".into()));
        assert_eq!(enforced[18], Value::String("followup-9".into()));
    }

    #[test]
    fn filter_values_bind_assignment_then_joined_ids_then_projection() {
        let scoped = actor(Some("branch"), None, &["commerce.read", "commerce.sales"]);
        let ids = ["followup-1".to_owned(), "followup-2".to_owned()];
        assert_eq!(
            filter_values(&scoped, &ids),
            vec![
                Value::String("assignment-owner".into()),
                Value::String("owner".into()),
                Value::String("sales_manager".into()),
                Value::String("owner".into()),
                Value::String("company".into()),
                Value::String("followup-1,followup-2".into()),
                Value::String("branch".into()),
                Value::String("branch".into()),
                Value::Null,
                Value::Null,
                Value::String("assignment-owner".into()),
                Value::String("owner".into()),
                Value::String("sales_manager".into()),
            ]
        );
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        assert_eq!(
            positional(
                "SELECT * FROM c WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?)"
            ),
            "SELECT * FROM c WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3)"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(positional("?"), "$1");
    }

    #[test]
    fn owner_eligibility_accepts_only_the_case_flags() {
        assert_eq!(eligible(0), Ok(false));
        assert_eq!(eligible(1), Ok(true));
        assert_eq!(eligible(2), Err(source_invalid_work()));
        assert_eq!(eligible(-1), Err(source_invalid_work()));
    }
}

/// Disposable-PostgreSQL coverage, gated on the isolated-test admin URL
/// the verify lane provides. Mirrors
/// `tests/integration/sales/rust-sales-followup-workspace-postgres.test.rs`
/// seeding; register the external suite alongside this one.
#[cfg(test)]
mod db_tests {
    use crate::adapters::followup_work_db_fixture as fixture;

    use super::*;
    use crate::adapters::followups::PgFollowups;
    use crate::application::customer_followup_work::customer_followup_work;
    use crate::application::followups::change_customer_followup;
    use crate::domain::followups::{ChangeFollowup, FollowupAction};
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    const NOW: i64 = 1_800_000_000_000;

    fn db_actor(branch: Option<&str>, permissions: &[&str]) -> FollowupActor {
        FollowupActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: branch.map(|value| value.to_owned()),
            department_id: None,
            assignment_id: "assignment-owner".into(),
            role: "sales_manager".into(),
            session_id: None,
            assignment_version: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    async fn migrate(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
    }

    async fn seed(pool: &DatabasePool) {
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
             VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
             ('branch-other','branch','branch-other','Other',NULL,'company',NULL,'active',1);\
             INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
             VALUES('company','owner','local:owner','active','local',1),\
             ('company','manager','local:manager','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) \
             VALUES('assignment-owner','owner','sales_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual'),\
             ('assignment-manager','manager','sales_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual');\
             INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id) \
             VALUES('person-owner','company','owner','Person owner','TH','active',1,'fixture',1,1,NULL),\
             ('person-manager','company','manager','Person manager','TH','active',1,'fixture',1,1,NULL);\
             INSERT INTO hr_engagements(id,company_id,person_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) \
             VALUES('engagement-owner','company','person-owner','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1),\
             ('engagement-manager','company','person-manager','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) \
             VALUES('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) \
             VALUES('warehouse-1','company','branch','WH1','Main warehouse','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) \
             VALUES('order-1','company','branch',NULL,'quote','Q-1','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300),\
             ('sale-1','company','branch',NULL,'sales','S-1','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300),\
             ('other-branch','company','branch-other',NULL,'quote','Q-2','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300);\
             INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) \
             VALUES('quote-followup','company','order-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
             ('sale-followup','company','sale-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
             ('hidden-followup','company','other-branch','owner','2026-10-01','Call customer','open',1,'owner',1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn grant(pool: &DatabasePool, state: &str) {
        let mut transaction = pool.raw().begin().await.unwrap();
        sqlx::query(
            "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
             VALUES('company','sales',1,$1,0,NULL,1,'Isolated Sales follow-up purchase','test:followup-work',$2)",
        )
        .bind(state)
        .bind(NOW)
        .execute(&mut *transaction)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
             SELECT 'grant-event',company_id,package_id,'fixture','synthetic-followup-work-grant',NULL,\
             jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,\
               'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
             FROM company_package_grants WHERE company_id='company' AND package_id='sales'",
        )
        .bind(NOW)
        .execute(&mut *transaction)
        .await
        .unwrap();
        transaction.commit().await.unwrap();
    }

    async fn run(
        pool: &DatabasePool,
        actor: &FollowupActor,
        mode: PackageEnforcementMode,
    ) -> Vec<crate::application::customer_followup_work::CustomerFollowupWorkItem> {
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut pg = PgCustomerFollowupWork::new(&mut tx, mode);
        let items = customer_followup_work(&mut pg, actor, mode, TimestampMillis::new(NOW))
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        items
    }

    async fn run_ids(
        pool: &DatabasePool,
        actor: &FollowupActor,
        mode: PackageEnforcementMode,
        order_id: &str,
    ) -> Vec<String> {
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut pg = PgCustomerFollowupWork::new(&mut tx, mode);
        let ids = pg.followup_ids(actor, order_id).await.unwrap();
        tx.rollback().await.unwrap();
        ids
    }

    #[tokio::test]
    async fn followup_work_reads_scope_purchase_and_eligibility_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            migrate(&pool).await;
            seed(&pool).await;
            let owner = db_actor(Some("branch"), &["commerce.read", "commerce.sales"]);

            // Disabled enforcement: branch scope, exact presentation.
            let items = run(&pool, &owner, PackageEnforcementMode::Disabled).await;
            let ids: Vec<&str> = items
                .iter()
                .map(|item| item.presentation.id.as_str())
                .collect();
            assert_eq!(ids, vec!["quote-followup", "sale-followup"]);
            for item in &items {
                assert_eq!(item.presentation.queue, "todo");
                assert!(item.presentation.can_act);
                assert_eq!(item.presentation.relationships, vec!["assigned"]);
                assert_eq!(item.presentation.responsible_queue, "Person owner");
                assert_eq!(item.presentation.title, "Customer follow-up · Customer");
                assert_eq!(item.presentation.due_at, Some(1_790_812_800_000));
            }

            // Denial without `commerce.read` is empty, never an error.
            let denied = db_actor(Some("branch"), &["commerce.sales"]);
            assert!(
                run(&pool, &denied, PackageEnforcementMode::Disabled)
                    .await
                    .is_empty()
            );

            // Other-branch scope sees only its own follow-up.
            let other = db_actor(Some("branch-other"), &["commerce.read", "commerce.sales"]);
            let items = run(&pool, &other, PackageEnforcementMode::Disabled).await;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].presentation.id, "hidden-followup");

            // Enforced without any purchase history: empty.
            assert!(
                run(&pool, &owner, PackageEnforcementMode::Enforced)
                    .await
                    .is_empty()
            );

            // Enforced with an active purchase: presented unchanged.
            grant(&pool, "active").await;
            let items = run(&pool, &owner, PackageEnforcementMode::Enforced).await;
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|item| item.presentation.can_act));
            assert!(items.iter().all(|item| item.presentation.queue == "todo"));

            // (The draining-purchase redaction is pinned by the
            // application/domain unit tests; the grant guard trigger
            // forbids raw state rewrites here.)

            // Revoked owner eligibility waits with the retained blocker.
            sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='assignment-owner'")
                .execute(pool.raw())
                .await
                .unwrap();
            let items = run(&pool, &owner, PackageEnforcementMode::Disabled).await;
            assert_eq!(items.len(), 2);
            assert!(items.iter().all(|item| !item.presentation.can_act));
            assert!(items.iter().all(|item| item.presentation.blocker
                == Some(crate::domain::customer_followup_work::OWNER_INELIGIBLE_BLOCKER)));
        })
        .await;
    }

    #[tokio::test]
    async fn followup_work_department_scope_and_terminal_statuses_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            migrate(&pool).await;
            seed(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
                 VALUES('dept','department','dept','Dept','branch','company','branch','active',1);\
                 INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) \
                 VALUES('dept-order','company','branch','dept','quote','Q-DEPT','party-1','warehouse-1','THB','2026-09-02','2026-09-03','','confirmed',1000,0,NULL,3,'owner','owner',100,300);\
                 INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) \
                 VALUES('dept-followup','company','dept-order','owner','2026-09-30','Dept call','open',1,'owner',1,1),\
                 ('done-followup','company','order-1','owner','2026-09-25','Wrapped up','completed',1,'owner',1,1),\
                 ('cancelled-followup','company','sale-1','owner','2026-09-26','Dropped','cancelled',1,'owner',1,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            // Branch actor with no department sees every department's
            // rows in due-date order, with terminal statuses completed.
            let branch_actor = db_actor(Some("branch"), &["commerce.read", "commerce.sales"]);
            let items = run(&pool, &branch_actor, PackageEnforcementMode::Disabled).await;
            let ids: Vec<&str> = items
                .iter()
                .map(|item| item.presentation.id.as_str())
                .collect();
            assert_eq!(
                ids,
                [
                    "done-followup",
                    "cancelled-followup",
                    "dept-followup",
                    "quote-followup",
                    "sale-followup"
                ]
            );
            for terminal in ["done-followup", "cancelled-followup"] {
                let shown = items
                    .iter()
                    .find(|item| item.presentation.id == terminal)
                    .unwrap()
                    .presentation
                    .clone();
                assert_eq!(shown.queue, "completed", "{terminal}");
                assert!(!shown.can_act, "{terminal}");
                assert_eq!(shown.next_action, "Contact outcome recorded", "{terminal}");
                assert_eq!(shown.blocker, None, "{terminal}");
            }
            assert_eq!(
                items
                    .iter()
                    .find(|item| item.presentation.id == "done-followup")
                    .unwrap()
                    .presentation
                    .detail,
                "Wrapped up"
            );

            // Department scope narrows to the department's own rows.
            let mut dept_actor = db_actor(Some("branch"), &["commerce.read", "commerce.sales"]);
            dept_actor.department_id = Some("dept".to_owned());
            let items = run(&pool, &dept_actor, PackageEnforcementMode::Disabled).await;
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].presentation.id, "dept-followup");
            assert_eq!(items[0].presentation.queue, "todo");
        })
        .await;
    }

    #[tokio::test]
    async fn followup_work_enforced_redaction_and_shadow_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            migrate(&pool).await;
            seed(&pool).await;
            grant(&pool, "active").await;
            // Read-only actor (no commerce.sales): the enforced filter
            // plan variant redacts every row it returns.
            let reader = db_actor(Some("branch"), &["commerce.read"]);
            let items = run(&pool, &reader, PackageEnforcementMode::Enforced).await;
            assert_eq!(items.len(), 2);
            for item in &items {
                assert!(!item.presentation.can_act);
                assert_eq!(item.presentation.action_kind, Some("work"));
                assert_eq!(item.presentation.queue, "waiting");
                assert_eq!(
                    item.presentation.next_action,
                    "Review retained customer follow-up"
                );
                assert!(item.presentation.relationships.is_empty());
                assert_eq!(item.presentation.due_at, Some(1_790_812_800_000));
            }

            // Shadow mode never applies the filter: the same actor
            // gets the base presentation (waiting only because the
            // base canAct requires commerce.sales).
            let items = run(&pool, &reader, PackageEnforcementMode::Shadow).await;
            assert_eq!(items.len(), 2);
            for item in &items {
                assert!(!item.presentation.can_act);
                assert_eq!(item.presentation.action_kind, None);
                assert_eq!(item.presentation.queue, "waiting");
                assert_eq!(item.presentation.next_action, "Call customer");
                assert_eq!(item.presentation.relationships, vec!["assigned"]);
            }
        })
        .await;
    }

    #[tokio::test]
    async fn followup_ids_read_only_the_linked_order_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            migrate(&pool).await;
            seed(&pool).await;
            let owner = db_actor(Some("branch"), &["commerce.read", "commerce.sales"]);
            assert_eq!(
                run_ids(&pool, &owner, PackageEnforcementMode::Disabled, "order-1").await,
                vec!["quote-followup".to_owned()]
            );
            assert_eq!(
                run_ids(&pool, &owner, PackageEnforcementMode::Disabled, "sale-1").await,
                vec!["sale-followup".to_owned()]
            );
            assert!(
                run_ids(
                    &pool,
                    &owner,
                    PackageEnforcementMode::Disabled,
                    "missing-order"
                )
                .await
                .is_empty()
            );
            let other = db_actor(Some("branch-other"), &["commerce.read", "commerce.sales"]);
            assert_eq!(
                run_ids(
                    &pool,
                    &other,
                    PackageEnforcementMode::Disabled,
                    "other-branch"
                )
                .await,
                vec!["hidden-followup".to_owned()]
            );
            assert!(
                run_ids(&pool, &other, PackageEnforcementMode::Disabled, "order-1")
                    .await
                    .is_empty()
            );
        })
        .await;
    }

    #[tokio::test]
    async fn reassign_to_owner_in_another_company_is_refused_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            migrate(&pool).await;
            seed(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) \
                 VALUES('company-other','company','company-other','Company other',NULL,'company-other',NULL,'active',1),\
                 ('branch-other-company','branch','branch-other-company','Branch other',NULL,'company-other',NULL,'active',1);\
                 INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
                 VALUES('company-other','outsider','local:outsider','active','local',1);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) \
                 VALUES('assignment-outsider','outsider','sales_manager','[]','company-other','branch-other-company',0,9000000000000,NULL,'holding',NULL,'manual');\
                 INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id) \
                 VALUES('person-outsider','company-other','outsider','Person outsider','TH','active',1,'fixture',1,1,NULL);\
                 INSERT INTO hr_engagements(id,company_id,person_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) \
                 VALUES('engagement-outsider','company-other','person-outsider','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let mut manager = db_actor(
                Some("branch"),
                &["commerce.read", "commerce.sales", "commerce.approve"],
            );
            manager.user_id = "manager".into();
            manager.assignment_id = "assignment-manager".into();
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let mut pg = PgFollowups::new(&mut tx, PackageEnforcementMode::Disabled);
            let attempt = change_customer_followup(
                &manager,
                "quote-followup",
                ChangeFollowup {
                    action: FollowupAction::Reassign,
                    expected_version: 1,
                    owner_id: Some("outsider".into()),
                    due_date: Some("2026-10-02".into()),
                    reason: "Customer asked another company to take over".into(),
                },
                "cross-company-reassign-0001",
                &mut pg,
                NOW,
            )
            .await;
            tx.rollback().await.unwrap();
            match attempt {
                Ok(_) => panic!("cross-company reassign must be refused"),
                Err(PgTransactionError::Business(error)) => assert_eq!(error.code, "CONFLICT"),
                Err(PgTransactionError::Persistence(_)) => {
                    panic!("cross-company reassign hit a persistence error")
                }
            }
            let owner: String = sqlx::query_scalar(
                "SELECT owner_id FROM customer_followups WHERE id='quote-followup'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(owner, "owner");
            let version: i64 =
                sqlx::query_scalar("SELECT version FROM customer_followups WHERE id='quote-followup'")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(version, 1);
            let owner_actor = db_actor(Some("branch"), &["commerce.read", "commerce.sales"]);
            let items = run(&pool, &owner_actor, PackageEnforcementMode::Disabled).await;
            let kept = items
                .iter()
                .find(|item| item.presentation.id == "quote-followup")
                .expect("refused reassign keeps the row in its company work queue");
            assert_eq!(kept.row.owner_id, "owner");
            assert!(kept.presentation.can_act);
        })
        .await;
    }
}
