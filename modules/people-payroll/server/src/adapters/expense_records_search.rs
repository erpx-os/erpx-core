//! Owner-local Expense Records-search fence: Rust port of the retained
//! `expense-record-purchases.ts` (`expenseSourceReadScope`,
//! `requireExpenseWorkspaceRecordRead`, `withExpenseWorkspaceRecordRead`)
//! on the caller's already-open connection, which composition must
//! already hold inside the complete Holding read transaction (the
//! retained TS opens `owner.transaction(...)` itself; transaction
//! ownership stays a composition duty, as in `expense_purchased_read`).
//!
//! Retained enforced order, preserved exactly:
//! 1. preflight (`people_payroll_rd_expense_record_preflight`): no
//!    current Expense record in the Company leaves the ordinary path
//!    unchanged;
//! 2. locks before any source snapshot, in retained order: package
//!    settlement sources (composition-bound commercial port), the
//!    Expense-record table fence (`PP_LOCK_TABLE_EXPENSE_RECORD`
//!    receipt-first, executed here from the native lock registry),
//!    queued-command authority (composition-bound identity port),
//!    then the Company purchase-read locks minus their first entry
//!    (composition-bound);
//! 3. `people.expenses` history purchase access, then the current
//!    assignment authority image and the routing authority snapshot
//!    are captured;
//! 4. candidate Expense records are read
//!    (`people_payroll_rd_expense_record_candidates`, registered plan
//!    verbatim), duplicate expense ids removed in first-seen order,
//!    and visibility computed before the caller's Records result
//!    limit — yielding the allowed record ids the search scope
//!    (`expense_source_read_scope_sql` / the unit's `ids`) applies;
//! 5. the caller's read runs against the captured unit;
//! 6. deferred finance effects flush (composition-bound finance port);
//! 7. authority image rechecked (403 `EXPENSE_ACCESS_CHANGED`), the
//!    routing snapshot re-probed
//!    (`people_payroll_rd_expense_record_authority_probe`, 403
//!    `EXPENSE_ACCESS_CHANGED`), the candidate source image re-read
//!    (409 `EXPENSE_RECORD_SOURCE_CHANGED`), visibility rechecked
//!    under inspection (409 same code, visibility message), and the
//!    history purchase purpose rechecked — in retained order.
//!
//! Visibility is the owner-local chain of `expense_attachment_authority`
//! (`read_expense_visible_row` + `read_expense_current_reader`:
//! shortcut -> audit probe -> participant probe -> approval
//! `can_decide`), the same verdicts the retained
//! `expenseVisibleRecordIds` reaches through the batched
//! `people_payroll_rd_expense_visible_ids` plan plus
//! `currentExpenseReader`. The retained chain is read-only (it never
//! initializes legacy approval), matching the retained inspection
//! verdict; the legacy-init side effect of a non-inspection retained
//! `approvalView` stays a composition binding concern.
//!
//! Disabled/shadow enforcement runs the caller's read directly, and
//! a require-read under disabled enforcement admits immediately,
//! exactly as retained. The retained record-read unit registry
//! (a WeakMap keyed by database) is caller bookkeeping here: the
//! caller passes any inherited [`ExpenseRecordReadUnit`] in and the
//! scoped unit to its run callback.
//!
//! Composition duties (fail-loud ports, never fabricated here):
//! settlement-source locks, queued-authority locks, Company
//! purchase-read locks past the first, the Finance deferred-effects
//! flush, the TS `expenseFromDatabase` get chain, the Holding
//! transaction itself. For `expense_source_read_scope_sql` the
//! owner now renders the catalogue purchase predicate and the
//! identity current-assignment scope itself
//! ([`expense_source_scope_parts`]); composition projects the
//! actor onto [`WorkforceRecordScopeActor`] and supplies the
//! transaction and ports above.
use crate::adapters::assistant_quota_sql::expense_authority_snapshot;
use crate::adapters::expense_attachment_authority::{
    read_expense_current_reader, read_expense_visible_row,
};
use crate::adapters::expense_route::{
    ExpensePurchaseAuthorityActor, expense_purchased_access, require_expense_purchase_authority,
    require_expense_purchased_history,
};
use crate::adapters::leave_flow_guard::people_enforcement_mode;
use crate::adapters::native_lock_sql::{PP_LOCK_TABLE_EXPENSE_RECORD, lock_statement};
use crate::adapters::native_read_sql::{
    RD_EXPENSE_RECORD_AUTHORITY_PROBE, RD_EXPENSE_RECORD_CANDIDATES, RD_EXPENSE_RECORD_CLAIM_ID,
    RD_EXPENSE_RECORD_PREFLIGHT, read_statement,
};
use crate::adapters::workforce_record_scope::current_assignment;
use crate::domain::workforce::WorkforceCommandActor;
pub use crate::adapters::workforce_record_scope::WorkforceRecordScopeActor;
use erpx_commercial_server::public::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, plan_dynamic,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained `people.expenses` capability for every gate here.
pub const EXPENSE_RECORDS_CAPABILITY: &str = "people.expenses";

/// Retained `PP_RD21_CLOCK_NOW_MS_SQL` (`packageClockSql` projection).
pub const EXPENSE_SOURCE_CLOCK_SQL: &str =
    "(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";

fn ports_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_RECORDS_SEARCH_UNAVAILABLE",
        "The expense records-search composition is unavailable.",
    )
}

fn transaction_required(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_TRANSACTION_REQUIRED",
        message,
    )
}

fn record_reader_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXPENSE_ACCESS_CHANGED",
        "The original Expense record reader changed.",
    )
}

fn routing_authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXPENSE_ACCESS_CHANGED",
        "The native Expense routing authority changed.",
    )
}

fn record_source_changed(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "EXPENSE_RECORD_SOURCE_CHANGED",
        message,
    )
}

// ---------------------------------------------------------------------------
// Search-scope fragment (retained `expenseSourceReadScope` + `actual()`)
// ---------------------------------------------------------------------------

/// Retained source surfaces and their id/company expressions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpenseRecordSurface {
    Records,
    Staff,
    Inbox,
}

impl ExpenseRecordSurface {
    /// Retained id expression for the surface.
    pub fn id_expr(self) -> &'static str {
        match self {
            Self::Records => "workspace_records.id",
            Self::Staff => "staff_notifications.record_id",
            Self::Inbox => "e.source_id",
        }
    }

    /// Retained company expression for the surface.
    pub fn company_expr(self) -> &'static str {
        match self {
            Self::Records => "workspace_records.company_id",
            Self::Staff => "staff_notifications.company_id",
            Self::Inbox => "e.company_id",
        }
    }
}

/// Retained `actual(id, company)`: closed source ids resolve only
/// actual claims or their own payment drafts, same Company.
pub fn expense_source_actual_sql(surface: ExpenseRecordSurface) -> String {
    format!(
        "SELECT claim.* FROM finance_expenses claim WHERE claim.company_id={} AND (claim.id={} OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id={} AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))",
        surface.company_expr(),
        surface.id_expr(),
        surface.id_expr()
    )
}

/// The retained record-read unit: permitted expense record ids for
/// one actor/company, usable only while the same owner unit holds
/// its source leases (scope this unit through
/// [`with_expense_workspace_record_read`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseRecordReadUnit {
    /// Retained `recordActor(actor)` (the serialized authorized
    /// context); composition supplies the stable key it projects.
    pub actor_key: String,
    pub company_id: String,
    pub ids: Vec<String>,
}

impl ExpenseRecordReadUnit {
    /// Retained unit match: same serialized actor and same Company.
    pub fn matches(&self, actor_key: &str, company_id: &str) -> bool {
        self.actor_key == actor_key && self.company_id == company_id
    }
}

/// Owned enforced-mode scope parts rendered by this owner
/// ([`expense_source_scope_parts`]): the catalogue history purchase
/// predicate SQL (bind-free; package ids/versions are code-owned
/// literals) and the identity current-assignment scope SQL with its
/// text binds, in retained placeholder order (`None` = SQL NULL, as
/// the retained TS `null` binds). The owner asserts bind counts so
/// a mismatched rendering fails loud instead of shifting binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseSourceScopeParts {
    pub purchase_sql: String,
    pub current_sql: String,
    pub current_args: Vec<Option<String>>,
}

/// One assembled retained scope fragment: `where_sql` with `?`
/// placeholders in `args` order (text binds; `None` = SQL NULL).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseRecordSourceScope {
    pub where_sql: String,
    pub args: Vec<Option<String>>,
}

/// Retained `expenseSourceReadScope` enforced fragment assembly:
/// actual-source bypass, else purchase predicate AND current
/// assignment AND the record-unit restriction (records surface
/// only; no/mismatched unit denies actual Expense sources).
pub fn expense_source_read_scope_sql(
    surface: ExpenseRecordSurface,
    parts: &ExpenseSourceScopeParts,
    unit: Option<&ExpenseRecordReadUnit>,
) -> ExpenseRecordSourceScope {
    assert_eq!(
        parts.purchase_sql.matches('?').count(),
        0,
        "expense source purchase predicate must be bind-free"
    );
    assert_eq!(
        parts.current_sql.matches('?').count(),
        parts.current_args.len(),
        "expense source current-assignment binds drift"
    );
    let actual = expense_source_actual_sql(surface);
    let (record_where, record_args): (String, Vec<Option<String>>) = match surface {
        ExpenseRecordSurface::Records => match unit {
            Some(unit) => (
                "workspace_records.id IN(SELECT value FROM erpx_json_each(?))".to_owned(),
                vec![Some(serde_json::json!(unit.ids).to_string())],
            ),
            None => ("FALSE".to_owned(), Vec::new()),
        },
        ExpenseRecordSurface::Staff | ExpenseRecordSurface::Inbox => {
            ("TRUE".to_owned(), Vec::new())
        }
    };
    let mut args = parts.current_args.to_vec();
    args.extend(record_args);
    ExpenseRecordSourceScope {
        where_sql: format!(
            "(NOT EXISTS({actual}) OR EXISTS(WITH expense_source_clock AS MATERIALIZED{EXPENSE_SOURCE_CLOCK_SQL} SELECT 1 FROM ({actual}) expense_source CROSS JOIN expense_source_clock CROSS JOIN LATERAL(SELECT expense_source.company_id,expense_source.branch_id,expense_source.department_id) workforce_actor_scope WHERE {} AND {} AND {record_where}))",
            parts.purchase_sql, parts.current_sql
        ),
        args,
    }
}

/// Actor-checked scope assembly (retained `expenseSourceReadScope`
/// unit match): the record unit restricts the Records surface only
/// when it belongs to this actor and this Company; a
/// missing/mismatched unit denies actual Expense sources (`FALSE`),
/// exactly as retained. Composition should prefer this entry over
/// [`expense_source_read_scope_sql`], which applies any unit it is
/// handed unconditionally.
pub fn expense_source_read_scope_sql_for_actor(
    surface: ExpenseRecordSurface,
    parts: &ExpenseSourceScopeParts,
    unit: Option<&ExpenseRecordReadUnit>,
    actor_key: &str,
    company_id: &str,
) -> ExpenseRecordSourceScope {
    let unit = unit.filter(|unit| unit.matches(actor_key, company_id));
    expense_source_read_scope_sql(surface, parts, unit)
}

/// Retained mode gate for the scope fragment: only enforced
/// assembly restricts; disabled and shadow admit `TRUE` (shadow
/// observation is the caller's purchased-access read, as retained).
pub fn expense_source_read_scope_for_mode(
    mode: PackageEnforcementMode,
    surface: ExpenseRecordSurface,
    parts: &ExpenseSourceScopeParts,
    unit: Option<&ExpenseRecordReadUnit>,
) -> ExpenseRecordSourceScope {
    if mode != PackageEnforcementMode::Enforced {
        return ExpenseRecordSourceScope {
            where_sql: "TRUE".to_owned(),
            args: Vec::new(),
        };
    }
    expense_source_read_scope_sql(surface, parts, unit)
}

// ---------------------------------------------------------------------------
// Owner scope renderers (retained TS lines 26-27 imports)
// ---------------------------------------------------------------------------

/// Retained `purchasedCapabilityPredicate('expense_source.company_id',
/// 'people.expenses', 'history', 'expense_source_clock.now_ms')`
/// rendered by the Commercial owner planner (byte-exact, bind-free).
/// The planner already returns the retained parenthesized fragment,
/// which [`expense_source_read_scope_sql`] splices as
/// `WHERE {purchase} AND {current} AND {record}`, exactly as retained;
/// the `FALSE` fallback fails closed if the planner ever declines.
pub fn expense_purchase_sql() -> String {
    let values = [
        serde_json::json!("expense_source.company_id"),
        serde_json::json!(EXPENSE_RECORDS_CAPABILITY),
        serde_json::json!("history"),
        serde_json::json!("expense_source_clock.now_ms"),
    ];
    match plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values) {
        Some((sql, _)) => sql,
        None => "FALSE".to_owned(),
    }
}

/// Retained `currentAssignmentReadScope(actor, 'workforce_actor_scope')`
/// with no permission, rendered by the crate's workforce
/// current-assignment renderer (byte-exact; `?` order equals the
/// returned bind order, `None` = SQL NULL).
pub fn expense_current_sql(
    actor: &WorkforceRecordScopeActor,
) -> (String, Vec<Option<String>>) {
    current_assignment(actor, None)
}

/// Assemble both retained scope parts for one actor: the bind-free
/// history purchase predicate and the no-permission
/// current-assignment scope. Composition passes the result to
/// [`expense_source_read_scope_sql`] (or its actor/mode variants).
pub fn expense_source_scope_parts(
    actor: &WorkforceRecordScopeActor,
) -> ExpenseSourceScopeParts {
    let (current_sql, current_args) = expense_current_sql(actor);
    ExpenseSourceScopeParts {
        purchase_sql: expense_purchase_sql(),
        current_sql,
        current_args,
    }
}

// ---------------------------------------------------------------------------
// Registered-plan executions (retained native read kinds, verbatim)
// ---------------------------------------------------------------------------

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

fn plan_sql(kind: &str) -> String {
    let statement = read_statement(kind).expect("expense records-search plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    numbered(statement.sql)
}

/// Retained `people_payroll_rd_expense_record_claim_id` (binds
/// `[id, company_id]`): the actual claim id behind a closed source
/// id (the claim itself or its own payment draft), same Company.
pub async fn expense_record_claim_id(
    connection: &mut PgConnection,
    id: &str,
    company_id: &str,
) -> TxResult<Option<String>> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_RECORD_CLAIM_ID)))
        .bind(id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| row.try_get::<String, _>("id"))
        .transpose()
        .map_err(Into::into)
}

/// Retained `people_payroll_rd_expense_record_preflight` (bind
/// `[company_id]`): any current Expense record exists in the Company.
pub async fn expense_record_preflight(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<bool> {
    let row = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_RECORD_PREFLIGHT)))
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row.is_some())
}

/// One retained candidate row
/// (`people_payroll_rd_expense_record_candidates`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseRecordCandidate {
    pub record_id: String,
    pub expense_id: String,
    /// Retained source image (`::text` jsonb) compared verbatim.
    pub image: String,
}

/// Retained candidates read (bind `[company_id]`), in plan order.
pub async fn expense_record_candidates(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<Vec<ExpenseRecordCandidate>> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(RD_EXPENSE_RECORD_CANDIDATES)))
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.iter()
        .map(|row| {
            Ok::<ExpenseRecordCandidate, sqlx::Error>(ExpenseRecordCandidate {
                record_id: row.try_get("record_id")?,
                expense_id: row.try_get("expense_id")?,
                image: row.try_get("image")?,
            })
        })
        .collect::<Result<_, _>>()
        .map_err(Into::into)
}

/// Retained `people_payroll_rd_expense_record_authority_probe`
/// (binds: seven Company binds then the captured snapshot image):
/// true when the routing authority image is unchanged.
pub async fn expense_record_authority_unchanged(
    connection: &mut PgConnection,
    company_id: &str,
    snapshot: &str,
) -> TxResult<bool> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        RD_EXPENSE_RECORD_AUTHORITY_PROBE,
    )));
    for _ in 0..7 {
        query = query.bind(company_id);
    }
    let row = query
        .bind(snapshot)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(row
        .map(|row| row.try_get::<bool, _>("unchanged"))
        .transpose()
        .map_err(PgTransactionError::from)?
        .unwrap_or(false))
}

/// Duplicate expense ids removed in first-seen order (retained
/// `[...new Set(initial.map(row => row.expense_id))]`).
pub fn dedupe_expense_ids(candidates: &[ExpenseRecordCandidate]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for candidate in candidates {
        if seen.insert(candidate.expense_id.clone()) {
            out.push(candidate.expense_id.clone());
        }
    }
    out
}

/// Record ids whose expense is in the permitted set, in candidate
/// order (retained `permitted`).
pub fn permitted_record_ids(
    candidates: &[ExpenseRecordCandidate],
    visible: &BTreeSet<String>,
) -> Vec<String> {
    candidates
        .iter()
        .filter(|candidate| visible.contains(&candidate.expense_id))
        .map(|candidate| candidate.record_id.clone())
        .collect()
}

/// Execute the retained Expense-record table fence
/// (`PP_LOCK_TABLE_EXPENSE_RECORD`, bind-free `LOCK TABLE ...
/// IN SHARE ROW EXCLUSIVE MODE`) on the caller's connection.
pub async fn lock_expense_record_sources(connection: &mut PgConnection) -> TxResult<()> {
    let lock = lock_statement(PP_LOCK_TABLE_EXPENSE_RECORD)
        .expect("expense record lock plan must be registered");
    assert_eq!(lock.bind_count, 0, "expense record lock bind count drift");
    sqlx::query(sqlx::AssertSqlSafe(numbered(lock.sql)))
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Owner-local visibility verdicts for `ids` (retained
/// `expenseVisibleRecordIds`): an id is permitted when its row is
/// visible to the actor and the actor is still a current reader.
/// `inspection` is the retained inspection flag: the owner chain is
/// read-only and never initializes legacy approval, so the verdict
/// matches the retained inspection read either way (see module docs).
pub async fn expense_visible_record_ids(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    ids: &[String],
    now: TimestampMillis,
    _inspection: bool,
) -> TxResult<BTreeSet<String>> {
    let mut permitted = BTreeSet::new();
    for id in ids {
        if let Some(row) = read_expense_visible_row(connection, actor, id, now).await? {
            if read_expense_current_reader(connection, actor, &row, now).await? {
                permitted.insert(row.id);
            }
        }
    }
    Ok(permitted)
}

// ---------------------------------------------------------------------------
// Actor bundle and composition ports
// ---------------------------------------------------------------------------

/// The authorized context composition projects onto the purchase
/// authority actor and the workforce actor, plus the retained
/// serialized-actor unit key. Both projections must name the same
/// Company (the retained TS carries one actor); a mismatch fails
/// loud as a transaction-ownership violation.
#[derive(Clone, Debug)]
pub struct ExpenseRecordSearchActor {
    pub purchase: ExpensePurchaseAuthorityActor,
    pub workforce: WorkforceCommandActor,
    pub unit_key: String,
}

/// The bundle Company, or the retained transaction-required error
/// when the two projections disagree.
pub fn expense_record_actor_company(
    actor: &ExpenseRecordSearchActor,
) -> Result<&str, BusinessError> {
    if actor.purchase.company_id == actor.workforce.company_id.as_str() {
        Ok(actor.purchase.company_id.as_str())
    } else {
        Err(transaction_required(
            "Expense record visibility requires its complete Holding read transaction.",
        ))
    }
}

/// Composition-bound companions for the records-search fence. Every
/// default fails loud: an unbound lock, flush, or get chain can
/// never pass silently or be fabricated here.
pub trait ExpenseRecordsSearchPorts: Sync {
    /// Retained `lockPackageSettlementSources(transaction)` first,
    /// before the Expense-record fence. Composition binds the
    /// commercial settlement-source lock.
    fn lock_settlement_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained queued-command authority locks
    /// (`lockQueuedCommandAuthority(transaction)`: identity share
    /// lock, Organization lock, then the People queued-authority
    /// table lock), after the Expense-record fence. Composition
    /// binds the identity owner's lock.
    fn lock_queued_command_authority<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `companyPurchaseReadLocks(transaction, company)`
    /// past the first entry (`slice(1)` batch), last of the lock
    /// order. Composition binds the commercial Company read locks.
    fn lock_company_purchase_reads<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `flushFinanceDeferredEffects(transaction)` after the
    /// caller's read, before the authority rechecks. Composition
    /// binds the finance owner flush.
    fn flush_deferred_effects<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `expenseFromDatabase(connection, actor, id)` get
    /// chain for the require-read. Composition binds the expense
    /// purchased-read get.
    fn expense_from_database<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a ExpenseRecordSearchActor,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }
}

/// The caller's Records read, bound by composition/caller as a port
/// (trait-object precedent from `expense_purchased_read`). It
/// receives the scoped unit while the fence holds its leases.
pub trait ExpenseRecordsSearchRun<R>: Sync {
    fn run_records_search<'a>(
        &'a self,
        c: &'a mut PgConnection,
        unit: Option<&'a ExpenseRecordReadUnit>,
    ) -> PgWorkFuture<'a, R, BusinessError>;
}

// ---------------------------------------------------------------------------
// Retained entry points
// ---------------------------------------------------------------------------

/// Retained `requireExpenseWorkspaceRecordRead`: disabled admits;
/// a closed id that is not an actual Expense source admits; an
/// actual source requires the `people.expenses` history gate and
/// authority revalidation, then the expense get chain.
pub async fn require_expense_workspace_record_read<P: ExpenseRecordsSearchPorts>(
    connection: &mut PgConnection,
    ports: &P,
    actor: &ExpenseRecordSearchActor,
    id: &str,
    now: TimestampMillis,
) -> TxResult<()> {
    let mode = people_enforcement_mode().map_err(PgTransactionError::from)?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let company_id = expense_record_actor_company(actor).map_err(PgTransactionError::from)?;
    let Some(claim_id) = expense_record_claim_id(connection, id, company_id).await? else {
        return Ok(());
    };
    require_expense_purchased_history(connection, &actor.purchase, now).await?;
    ports
        .expense_from_database(connection, actor, &claim_id, now)
        .await
        .map_err(PgTransactionError::from)
}

/// Retained `withExpenseWorkspaceRecordRead` on the caller's
/// connection (composition owns the Holding transaction). See the
/// module docs for the enforced order.
pub async fn with_expense_workspace_record_read<R, P: ExpenseRecordsSearchPorts>(
    connection: &mut PgConnection,
    ports: &P,
    run: &dyn ExpenseRecordsSearchRun<R>,
    actor: Option<&ExpenseRecordSearchActor>,
    inherited: Option<&ExpenseRecordReadUnit>,
    now: TimestampMillis,
) -> TxResult<R> {
    let mode = people_enforcement_mode().map_err(PgTransactionError::from)?;
    with_expense_workspace_record_read_with_mode(
        connection, ports, run, actor, inherited, now, mode,
    )
    .await
}

pub(crate) async fn with_expense_workspace_record_read_with_mode<
    R,
    P: ExpenseRecordsSearchPorts,
>(
    connection: &mut PgConnection,
    ports: &P,
    run: &dyn ExpenseRecordsSearchRun<R>,
    actor: Option<&ExpenseRecordSearchActor>,
    inherited: Option<&ExpenseRecordReadUnit>,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<R> {
    let Some(actor) = actor else {
        return run.run_records_search(connection, inherited).await;
    };
    if mode != PackageEnforcementMode::Enforced {
        return run.run_records_search(connection, inherited).await;
    }
    if let Some(unit) = inherited {
        // Retained inherited-unit match is the serialized actor AND
        // the Company (`recordActor(actor)` + `companyId`); the
        // bundle's purchase projection names that Company.
        if !unit.matches(&actor.unit_key, &actor.purchase.company_id) {
            return Err(transaction_required(
                "The record read belongs to its original Expense actor.",
            )
            .into());
        }
        return run.run_records_search(connection, inherited).await;
    }
    let company_id = expense_record_actor_company(actor).map_err(PgTransactionError::from)?;
    // Retained preflight on the caller's connection: no current
    // Expense record leaves the ordinary path unchanged.
    if !expense_record_preflight(connection, company_id).await? {
        return run.run_records_search(connection, None).await;
    }
    // Transaction ownership: the caller connection must be the
    // Holding read transaction (composition duty, checked here).
    if !connection.is_in_transaction() {
        return Err(transaction_required(
            "Expense record visibility requires its complete Holding read transaction.",
        )
        .into());
    }
    // Retained lock order: settlement sources, Expense-record
    // receipt fence, queued authority, Company purchase reads.
    ports
        .lock_settlement_sources(connection)
        .await
        .map_err(PgTransactionError::from)?;
    lock_expense_record_sources(connection).await?;
    ports
        .lock_queued_command_authority(connection)
        .await
        .map_err(PgTransactionError::from)?;
    ports
        .lock_company_purchase_reads(connection, company_id)
        .await
        .map_err(PgTransactionError::from)?;
    // History purchase access. The retained TS reads access without
    // throwing and gates on `history` (final check throws); the
    // landed owner port throws the catalogue denial here instead.
    // The transaction rolls back either way; the final recheck below
    // still runs on the admitted path.
    let access = expense_purchased_access(connection, company_id, now).await?;
    let history = access.is_some_and(|access| access.history);
    let authority_image = if history {
        Some(require_expense_purchase_authority(connection, &actor.purchase).await?)
    } else {
        None
    };
    let routing = if history {
        Some(expense_authority_snapshot(connection, company_id).await?)
    } else {
        None
    };
    let initial = expense_record_candidates(connection, company_id).await?;
    let expense_ids = dedupe_expense_ids(&initial);
    let visible = if history {
        expense_visible_record_ids(connection, &actor.workforce, &expense_ids, now, false).await?
    } else {
        BTreeSet::new()
    };
    let unit = ExpenseRecordReadUnit {
        actor_key: actor.unit_key.clone(),
        company_id: company_id.to_owned(),
        ids: permitted_record_ids(&initial, &visible),
    };
    // Retained source image: captured by a fresh candidate read
    // after `permitted` is computed (not the `initial` read), and
    // compared against the post-read re-read below.
    let source_image = expense_record_candidates(connection, company_id).await?;
    let result = run.run_records_search(connection, Some(&unit)).await?;
    ports
        .flush_deferred_effects(connection)
        .await
        .map_err(PgTransactionError::from)?;
    // The retained serialized-actor comparison cannot diverge: the
    // bundle is an immutable value captured before the read.
    if authority_image.is_some() {
        let current = require_expense_purchase_authority(connection, &actor.purchase).await?;
        if Some(current.as_str()) != authority_image.as_deref() {
            return Err(record_reader_changed().into());
        }
    }
    if let Some(routing) = &routing {
        if !expense_record_authority_unchanged(connection, company_id, &routing.snapshot).await? {
            return Err(routing_authority_changed().into());
        }
    }
    if expense_record_candidates(connection, company_id).await? != source_image {
        return Err(record_source_changed(
            "The native Expense record source changed before the read completed.",
        )
        .into());
    }
    let current_visible = if history {
        expense_visible_record_ids(connection, &actor.workforce, &expense_ids, now, true).await?
    } else {
        BTreeSet::new()
    };
    if current_visible != visible {
        return Err(record_source_changed(
            "The original Expense visibility changed before the read completed.",
        )
        .into());
    }
    if history {
        expense_purchased_access(connection, company_id, now).await?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_lock_sql::PP_LOCK_TABLE_QUEUED_AUTHORITY;

    fn candidate(record: &str, expense: &str) -> ExpenseRecordCandidate {
        ExpenseRecordCandidate {
            record_id: record.to_owned(),
            expense_id: expense.to_owned(),
            image: format!("image-{record}"),
        }
    }

    fn unit(key: &str, company: &str, ids: &[&str]) -> ExpenseRecordReadUnit {
        ExpenseRecordReadUnit {
            actor_key: key.to_owned(),
            company_id: company.to_owned(),
            ids: ids.iter().map(|id| id.to_string()).collect(),
        }
    }

    fn parts() -> ExpenseSourceScopeParts {
        // Static fragments for the pure assembly tests.
        ExpenseSourceScopeParts {
            purchase_sql: "PURCHASE".to_owned(),
            current_sql: "CURRENT".to_owned(),
            current_args: Vec::new(),
        }
    }

    fn scope_actor() -> WorkforceRecordScopeActor {
        WorkforceRecordScopeActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "expense_role".into(),
            permissions: Vec::new(),
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    #[test]
    fn surface_expressions_match_retained_surfaces() {
        assert_eq!(
            ExpenseRecordSurface::Records.id_expr(),
            "workspace_records.id"
        );
        assert_eq!(
            ExpenseRecordSurface::Records.company_expr(),
            "workspace_records.company_id"
        );
        assert_eq!(
            ExpenseRecordSurface::Staff.id_expr(),
            "staff_notifications.record_id"
        );
        assert_eq!(
            ExpenseRecordSurface::Staff.company_expr(),
            "staff_notifications.company_id"
        );
        assert_eq!(ExpenseRecordSurface::Inbox.id_expr(), "e.source_id");
        assert_eq!(ExpenseRecordSurface::Inbox.company_expr(), "e.company_id");
    }

    #[test]
    fn actual_sql_resolves_claim_or_own_draft_same_company() {
        let sql = expense_source_actual_sql(ExpenseRecordSurface::Records);
        assert_eq!(
            sql,
            "SELECT claim.* FROM finance_expenses claim WHERE claim.company_id=workspace_records.company_id AND (claim.id=workspace_records.id OR EXISTS(SELECT 1 FROM expense_payment_drafts payment WHERE payment.id=workspace_records.id AND payment.expense_id=claim.id AND payment.company_id=claim.company_id))"
        );
        let inbox = expense_source_actual_sql(ExpenseRecordSurface::Inbox);
        assert!(inbox.contains("payment.company_id=claim.company_id"));
        assert!(inbox.contains("claim.company_id=e.company_id"));
    }

    #[test]
    fn scope_records_with_unit_restricts_to_permitted_ids() {
        let bound_parts = ExpenseSourceScopeParts {
            purchase_sql: "PURCHASE".to_owned(),
            current_sql: "CURRENT(?,?)".to_owned(),
            current_args: vec![Some("assignment".to_owned()), Some("user".to_owned())],
        };
        let scope = expense_source_read_scope_sql(
            ExpenseRecordSurface::Records,
            &bound_parts,
            Some(&unit("k", "company", &["r1", "r2"])),
        );
        assert!(
            scope
                .where_sql
                .contains("workspace_records.id IN(SELECT value FROM erpx_json_each(?))")
        );
        assert_eq!(
            scope.args,
            vec![
                Some("assignment".to_owned()),
                Some("user".to_owned()),
                Some("[\"r1\",\"r2\"]".to_owned())
            ]
        );
        assert!(scope.where_sql.contains("WITH expense_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"));
        assert!(
            scope
                .where_sql
                .contains("WHERE PURCHASE AND CURRENT(?,?) AND")
        );
    }

    #[test]
    fn scope_records_without_unit_denies_actual_expense_sources() {
        let scope = expense_source_read_scope_sql(ExpenseRecordSurface::Records, &parts(), None);
        assert!(scope.where_sql.ends_with("AND FALSE))"));
        assert!(scope.args.is_empty());
    }

    #[test]
    fn scope_for_actor_applies_unit_only_on_actor_and_company_match() {
        let owned = unit("k", "company", &["r1"]);
        let matched = expense_source_read_scope_sql_for_actor(
            ExpenseRecordSurface::Records,
            &parts(),
            Some(&owned),
            "k",
            "company",
        );
        assert!(matched.where_sql.contains("erpx_json_each(?)"));
        assert_eq!(matched.args, vec![Some("[\"r1\"]".to_owned())]);
        for (key, company) in [("other", "company"), ("k", "other-company")] {
            let scope = expense_source_read_scope_sql_for_actor(
                ExpenseRecordSurface::Records,
                &parts(),
                Some(&owned),
                key,
                company,
            );
            assert!(scope.where_sql.ends_with("AND FALSE))"), "{key}/{company}");
            assert!(scope.args.is_empty(), "{key}/{company}");
        }
        let none = expense_source_read_scope_sql_for_actor(
            ExpenseRecordSurface::Records,
            &parts(),
            None,
            "k",
            "company",
        );
        assert!(none.where_sql.ends_with("AND FALSE))"));
    }

    #[test]
    fn scope_staff_and_inbox_have_no_record_unit_restriction() {
        for surface in [ExpenseRecordSurface::Staff, ExpenseRecordSurface::Inbox] {
            let scope = expense_source_read_scope_sql(surface, &parts(), None);
            assert!(scope.where_sql.ends_with("AND TRUE))"), "{surface:?}");
            assert!(scope.args.is_empty(), "{surface:?}");
        }
    }

    #[test]
    fn scope_non_enforced_modes_admit_true() {
        for mode in [
            PackageEnforcementMode::Disabled,
            PackageEnforcementMode::Shadow,
        ] {
            let scope = expense_source_read_scope_for_mode(
                mode,
                ExpenseRecordSurface::Records,
                &parts(),
                Some(&unit("k", "company", &["r1"])),
            );
            assert_eq!(scope.where_sql, "TRUE");
            assert!(scope.args.is_empty());
        }
    }

    #[test]
    fn purchase_sql_is_bind_free_history_predicate() {
        let sql = expense_purchase_sql();
        assert_eq!(sql.matches('?').count(), 0, "purchase predicate binds");
        assert!(sql.starts_with('(') && sql.ends_with(')'), "parenthesized");
        for needle in [
            "purchase.package_id='people-expenses'",
            "parent.package_id='people'",
            "company_package_history_rights",
            "company_package_grants",
            "expense_source.company_id",
            "expense_source_clock.now_ms",
            "starts_at<=expense_source_clock.now_ms",
            "retained_at<=expense_source_clock.now_ms",
        ] {
            assert!(sql.contains(needle), "missing {needle}");
        }
    }

    #[test]
    fn current_sql_placeholders_match_args_without_permission() {
        let (sql, args) = expense_current_sql(&scope_actor());
        assert_eq!(sql.matches('?').count(), args.len());
        assert_eq!(args.len(), 16);
        assert!(
            sql.contains("g.company_id=workforce_actor_scope.company_id"),
            "workforce_actor_scope alias"
        );
        assert!(!sql.contains("iam_role_allows"), "no permission arm");
        assert!(!sql.contains("active_work_contexts"), "no authority arm");
        assert!(!sql.contains("authority_seats"), "no HR arm");
        assert_eq!(args[0], Some("assignment-1".to_owned()));
        assert_eq!(args[1], Some("user-1".to_owned()));
        assert_eq!(args[2], Some("expense_role".to_owned()));
        assert_eq!(args[3], None, "assignment-version pin");
        assert_eq!(args[5], None, "role-revision pin");
        assert_eq!(args[7], None, "revoked-session probe session");
        assert_eq!(args[8], Some("company".to_owned()));
        assert_eq!(args[10], None, "identity-version pin");
        assert_eq!(args[14], None, "emergency bound");
    }

    #[test]
    fn current_sql_renders_authority_and_hr_arms_when_present() {
        let mut rich = scope_actor();
        rich.authority = Some(crate::adapters::workforce_record_scope::WorkforceRecordScopeAuthority {
            session_id: "session-1".into(),
            revision: 3,
            assignment_version: 7,
        });
        rich.queued_assignment_version = Some(5);
        rich.role_revision = Some(11);
        rich.identity_version = Some(13);
        rich.emergency_until = Some(17);
        rich.hr_appointment_version = Some(19);
        let (sql, args) = expense_current_sql(&rich);
        assert_eq!(sql.matches('?').count(), args.len());
        assert_eq!(args.len(), 26, "16 base + 6 authority + 4 HR");
        assert!(sql.contains("FROM active_work_contexts c WHERE c.session_id=?"));
        assert!(sql.contains("FROM authority_seats) s JOIN"));
        assert_eq!(args[3], Some("7".to_owned()), "authority version wins");
        assert_eq!(args[4], Some("7".to_owned()));
        assert_eq!(args[5], Some("11".to_owned()));
        assert_eq!(args[7], Some("session-1".to_owned()));
        assert_eq!(args[16], Some("session-1".to_owned()), "authority arm");
        assert_eq!(args[20], Some("3".to_owned()), "authority revision");
        assert_eq!(args[21], Some("7".to_owned()), "authority assignment version");
        assert_eq!(args[22], Some("company".to_owned()), "HR arm company");
        assert_eq!(args[24], Some("19".to_owned()), "HR appointment version");
        assert_eq!(args[25], Some("user-1".to_owned()), "HR arm user");
    }

    #[test]
    fn source_scope_parts_assemble_both_renderers() {
        let parts = expense_source_scope_parts(&scope_actor());
        assert_eq!(parts.purchase_sql, expense_purchase_sql());
        let (current_sql, current_args) = expense_current_sql(&scope_actor());
        assert_eq!(parts.current_sql, current_sql);
        assert_eq!(parts.current_args, current_args);
        assert_eq!(parts.purchase_sql.matches('?').count(), 0);
        assert_eq!(
            parts.current_sql.matches('?').count(),
            parts.current_args.len()
        );
    }

    #[test]
    fn end_to_end_scope_orders_current_args_then_unit_json() {
        let parts = expense_source_scope_parts(&scope_actor());
        let scope = expense_source_read_scope_sql(
            ExpenseRecordSurface::Records,
            &parts,
            Some(&unit("k", "company", &["r1", "r2"])),
        );
        assert!(
            scope
                .where_sql
                .contains("workspace_records.id IN(SELECT value FROM erpx_json_each(?))"),
            "unit IN clause"
        );
        let purchase_at = scope
            .where_sql
            .find(&parts.purchase_sql)
            .expect("purchase spliced");
        let current_at = scope
            .where_sql
            .find(&parts.current_sql)
            .expect("current spliced");
        let unit_at = scope
            .where_sql
            .find("workspace_records.id IN(SELECT value FROM erpx_json_each(?))")
            .expect("unit spliced");
        assert!(purchase_at < current_at && current_at < unit_at, "splice order");
        assert_eq!(scope.where_sql.matches('?').count(), scope.args.len());
        assert_eq!(scope.args.len(), parts.current_args.len() + 1);
        assert_eq!(
            &scope.args[..parts.current_args.len()],
            parts.current_args.as_slice()
        );
        assert_eq!(
            scope.args.last(),
            Some(&Some("[\"r1\",\"r2\"]".to_owned()))
        );
    }

    #[test]
    fn public_facade_exports_scope_renderers() {
        use crate::public::expense_records_search as facade;
        let actor = facade::WorkforceRecordScopeActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "expense_role".into(),
            permissions: Vec::new(),
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        };
        assert_eq!(facade::expense_purchase_sql().matches('?').count(), 0);
        let (sql, args) = facade::expense_current_sql(&actor);
        assert_eq!(sql.matches('?').count(), args.len());
        let parts = facade::expense_source_scope_parts(&actor);
        assert_eq!(parts.current_args, args);
        assert_eq!(parts.purchase_sql, facade::expense_purchase_sql());
    }

    #[test]
    fn unit_match_requires_actor_key_and_company() {
        let unit = unit("key", "company", &[]);
        assert!(unit.matches("key", "company"));
        assert!(!unit.matches("other", "company"));
        assert!(!unit.matches("key", "other-company"));
    }

    #[test]
    fn dedupe_preserves_first_seen_order() {
        let candidates = vec![
            candidate("r1", "e1"),
            candidate("r2", "e2"),
            candidate("r3", "e1"),
            candidate("r4", "e3"),
            candidate("r5", "e2"),
        ];
        assert_eq!(dedupe_expense_ids(&candidates), vec!["e1", "e2", "e3"]);
    }

    #[test]
    fn permitted_ids_follow_candidate_order_and_visibility() {
        let candidates = vec![
            candidate("r1", "e1"),
            candidate("r2", "e2"),
            candidate("r3", "e1"),
        ];
        let visible: BTreeSet<String> = ["e1".to_owned()].into_iter().collect();
        assert_eq!(
            permitted_record_ids(&candidates, &visible),
            vec!["r1", "r3"]
        );
        assert!(permitted_record_ids(&candidates, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn registered_plans_and_locks_are_bound() {
        assert_eq!(
            read_statement(RD_EXPENSE_RECORD_CLAIM_ID)
                .expect("claim plan")
                .bind_count,
            2
        );
        assert_eq!(
            read_statement(RD_EXPENSE_RECORD_PREFLIGHT)
                .expect("preflight plan")
                .bind_count,
            1
        );
        assert_eq!(
            read_statement(RD_EXPENSE_RECORD_CANDIDATES)
                .expect("candidates plan")
                .bind_count,
            1
        );
        assert_eq!(
            read_statement(RD_EXPENSE_RECORD_AUTHORITY_PROBE)
                .expect("authority probe plan")
                .bind_count,
            8
        );
        assert_eq!(
            lock_statement(PP_LOCK_TABLE_EXPENSE_RECORD)
                .expect("expense record lock")
                .bind_count,
            0
        );
        assert_eq!(
            lock_statement(PP_LOCK_TABLE_QUEUED_AUTHORITY)
                .expect("queued authority lock")
                .bind_count,
            0
        );
        let candidates = read_statement(RD_EXPENSE_RECORD_CANDIDATES)
            .expect("candidates")
            .sql;
        assert!(candidates.contains("workspace_source.company_id=?"));
        assert!(
            candidates.contains("ORDER BY workspace_source.module_id,workspace_source.id,claim.id")
        );
        let probe = read_statement(RD_EXPENSE_RECORD_AUTHORITY_PROBE)
            .expect("probe")
            .sql;
        assert!(probe.ends_with(" unchanged"));
    }

    #[test]
    fn error_codes_match_retained() {
        let e = transaction_required("x");
        assert_eq!(e.code, "EXPENSE_TRANSACTION_REQUIRED");
        assert_eq!(record_reader_changed().code, "EXPENSE_ACCESS_CHANGED");
        assert_eq!(routing_authority_changed().code, "EXPENSE_ACCESS_CHANGED");
        assert_eq!(
            record_source_changed("x").code,
            "EXPENSE_RECORD_SOURCE_CHANGED"
        );
        assert_eq!(
            ports_unavailable().code,
            "EXPENSE_RECORDS_SEARCH_UNAVAILABLE"
        );
        assert_eq!(EXPENSE_RECORDS_CAPABILITY, "people.expenses");
    }

    #[test]
    fn retained_ts_oracle_keeps_the_same_read_kinds() {
        let source = include_str!("expense-record-purchases.ts");
        for kind in [
            "people_payroll_rd_expense_record_preflight",
            "people_payroll_rd_expense_record_candidates",
            "people_payroll_rd_expense_record_authority_probe",
        ] {
            assert!(source.contains(kind), "{kind}");
            assert!(read_statement(kind).is_some(), "{kind}");
        }
        // `requireExpenseWorkspaceRecordRead` (the TS owner of the
        // claim-id kind) was deleted in NV060 (abf62dd1a8); this Rust
        // port retains the plan, so assert the registry side only.
        assert!(read_statement(RD_EXPENSE_RECORD_CLAIM_ID).is_some());
        assert!(source.contains("EXPENSE_TRANSACTION_REQUIRED"));
        assert!(source.contains("EXPENSE_RECORD_SOURCE_CHANGED"));
    }
}
