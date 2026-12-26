//! Native Finance expansion work-rows port for Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript `financeExpansionWork`
//! read (`adapters/finance-expansion-work.ts` over
//! `application/expansion-work.ts` `createFinanceExpansionWork`):
//!
//! 1. deny-to-empty owner gates, in retained outcome order: no
//!    `finance.read`, or a resolved aggregate purchase fact whose
//!    `finance.accounting` `history` axis is false, returns an empty
//!    bundle without touching the database (the retained adapter's
//!    `if (!access["finance.accounting"].history) return []`);
//! 2. three retained reads execute on the caller's connection, exactly
//!    as the retained adapter selects them: the expansion draft rows
//!    (18 company binds) and the due drafts (1 company bind) under
//!    their enforced plans when the resolved purchase fact carries
//!    enforced mode and their open plans otherwise, plus — holding
//!    scope only, behind the `finance.close` history axis — the close
//!    periods (company + today binds) and, per period, the native
//!    expansion-close pending source tasks
//!    ([`crate::adapters::period_close::expansion_close_pending`])
//!    filtered owner-side to non-`financing` kinds unless the
//!    `finance.advanced` history axis holds. Every plan text is the
//!    crate's registered native read plan (`native_finance_read_sql`),
//!    renumbered `?` -> `$n` in bind order; no statement text is
//!    retyped here;
//! 3. [`finance_expansion_work_items`] is the byte-exact presentation
//!    compose of the retained application mapper: omitted due sources
//!    first, then due drafts, then the filtered draft rows, each
//!    stamped `finance_review` / `Company Finance` with the retained
//!    href chain, `canAct` rules (independent-person approval,
//!    collection-delivery work, calculation-prepared write) and the
//!    per-kind purchase `settleExisting` guard.
//!
//! Beta-skip and the production `finance` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Finance expansion reviews" job only for non-beta actors behind
//! the `finance` module gate); they are not re-decided here.
use crate::adapters::native_finance_read_sql::{
    FINANCE_RD_EXPANSION_WORK_CLOSE_PERIODS, RD_EXPANSION_WORK_DUE, RD_EXPANSION_WORK_DUE_OPEN,
    RD_EXPANSION_WORK_ROWS, RD_EXPANSION_WORK_ROWS_OPEN, read_statement,
};
use crate::adapters::period_close::{ExpansionClosePendingRow, expansion_close_pending};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on every row.
pub const FINANCE_EXPANSION_WORK_TYPE: &str = "finance_review";

/// The enforced draft-rows plan executed under enforced package mode
/// (bind count 18: the company id once per union branch).
pub const FINANCE_EXPANSION_WORK_ROWS_KIND: &str = RD_EXPANSION_WORK_ROWS;

/// The unfiltered draft-rows plan executed in shadow mode and when
/// enforcement is disabled (bind count 18).
pub const FINANCE_EXPANSION_WORK_ROWS_OPEN_KIND: &str = RD_EXPANSION_WORK_ROWS_OPEN;

/// The enforced due-draft plan executed under enforced package mode
/// (bind count 1).
pub const FINANCE_EXPANSION_WORK_DUE_KIND: &str = RD_EXPANSION_WORK_DUE;

/// The unfiltered due-draft plan executed in shadow mode and when
/// enforcement is disabled (bind count 1).
pub const FINANCE_EXPANSION_WORK_DUE_OPEN_KIND: &str = RD_EXPANSION_WORK_DUE_OPEN;

/// The close-periods plan executed for holding actors behind the
/// `finance.close` history axis (bind count 2: company, today).
pub const FINANCE_EXPANSION_CLOSE_PERIODS_KIND: &str = FINANCE_RD_EXPANSION_WORK_CLOSE_PERIODS;

const GROUP_KINDS: [&str; 4] = [
    "group-edition",
    "ownership",
    "acquisition",
    "intercompany-pair",
];

/// The actor facts the retained owner functions read, projected by the
/// binding from its authorized work context. `scope_kind` carries the
/// retained `actor.scope.kind` discriminator (`holding` / `branch` /
/// `department`): every retained scope branch is an exact
/// `=== "holding"` test, reproduced by [`Self::is_holding`].
/// `person_user_ids` carries the retained `iam.personUserIds` aliases:
/// [`Self::same_person`] is user-id equality or alias membership,
/// exactly the retained `samePerson` helper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub scope_kind: String,
    pub person_user_ids: Vec<String>,
    pub has_finance_read: bool,
    pub has_finance_write: bool,
    pub has_finance_approve: bool,
}

impl FinanceExpansionWorkActor {
    /// Retained `actor.scope.kind === "holding"`.
    pub fn is_holding(&self) -> bool {
        self.scope_kind == "holding"
    }

    /// Retained `samePerson(actor, candidate)`: a non-string persisted
    /// candidate is never the same person.
    pub fn same_person(&self, candidate: Option<&str>) -> bool {
        candidate.is_some_and(|candidate| {
            self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
        })
    }
}

/// One resolved purchased capability axis pair, already intersected
/// with the retained current-assignment revalidation by the binding
/// (the retained `financeSourceAccess` intersection).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceExpansionPurchaseCapability {
    pub history: bool,
    pub settle_existing: bool,
}

/// The resolved aggregate purchase fact the retained adapter reads on
/// the work path: `financeSourceAccess` over `finance.accounting`,
/// `finance.banking`, `finance.close`, `finance.advanced` and
/// `finance.receivables`, already intersected with the retained
/// current-assignment revalidation, plus whether package enforcement
/// is enforced (the retained plan selector). The binding resolves this
/// fact on the same connection (enforcement mode + current-assignment
/// scope + purchased accesses for the five capabilities), exactly as
/// the retained `financeSourceAccess` does; in shadow mode the
/// retained purchased axes are observational, so every axis reduces
/// to the current-assignment verdict. `None` means enforcement is
/// disabled: the retained aggregate gate admits, the open plans run,
/// and every guard admits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceExpansionWorkPurchaseAccess {
    pub accounting: FinanceExpansionPurchaseCapability,
    pub banking: FinanceExpansionPurchaseCapability,
    pub close: FinanceExpansionPurchaseCapability,
    pub advanced: FinanceExpansionPurchaseCapability,
    pub receivables: FinanceExpansionPurchaseCapability,
    pub enforced: bool,
}

/// One typed expansion draft row: every field the retained mapper
/// reads, from the retained draft-rows plans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionWorkRow {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub chart_id: Option<String>,
    pub status: String,
    pub prepared_by: String,
    pub updated_at: i64,
}

/// One typed due-draft row from the retained due plans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionDueWorkRow {
    pub id: String,
    pub kind: String,
    pub run_on: String,
    pub status: String,
    pub last_message: Option<String>,
    pub updated_at: i64,
}

/// One typed close period from the retained close-periods plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionClosePeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

/// The retained per-period pending source tasks, keyed by period id
/// (the retained adapter resolves one pending list per period).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionPendingByPeriod {
    pub period_id: String,
    pub pending: Vec<ExpansionClosePendingRow>,
}

/// The typed bundle one [`read_finance_expansion_work_bundle`] call
/// returns: the four retained reads, with the retained scope/history
/// branches already applied (due and periods empty outside holding
/// scope; periods empty without the close history axis; pending
/// already financing-filtered). An empty bundle is the deny-to-empty
/// outcome, never an error.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FinanceExpansionWorkBundle {
    pub rows: Vec<FinanceExpansionWorkRow>,
    pub due: Vec<FinanceExpansionDueWorkRow>,
    pub periods: Vec<FinanceExpansionClosePeriod>,
    pub pending_by_period: Vec<FinanceExpansionPendingByPeriod>,
}

/// The retained queue vocabulary for this source (`todo`/`waiting`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceExpansionWorkQueue {
    Todo,
    Waiting,
}

impl FinanceExpansionWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
        }
    }
}

/// The retained `actionKind` vocabulary for this source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceExpansionWorkActionKind {
    Approval,
    Work,
}

impl FinanceExpansionWorkActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Work => "work",
        }
    }
}

/// The exact presentation row of the retained application mapper.
/// There is no blocker and no due time: the retained objects set
/// neither.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinanceExpansionWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub action_kind: FinanceExpansionWorkActionKind,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: FinanceExpansionWorkQueue,
    pub can_act: bool,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained order: no `finance.read`,
/// or a resolved fact with no `finance.accounting` history.
fn denied(
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> bool {
    !actor.has_finance_read || access.is_some_and(|access| !access.accounting.history)
}

fn close_history(access: Option<&FinanceExpansionWorkPurchaseAccess>) -> bool {
    access.is_none_or(|access| access.close.history)
}

fn advanced_history(access: Option<&FinanceExpansionWorkPurchaseAccess>) -> bool {
    access.is_none_or(|access| access.advanced.history)
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_EXPANSION_WORK_ACTOR_INVALID",
        "Use one bounded Finance expansion work context.",
    )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |from: usize, to: usize| -> Option<u32> {
        let part = value.get(from..to)?;
        if part.chars().count() != to - from || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    let (Some(year), Some(month), Some(day)) = (digits(0, 4), digits(5, 7), digits(8, 10)) else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= max_day
}

/// Epoch milliseconds for `Date.parse(value)` on a `YYYY-MM-DD` date
/// (the retained omitted-item `updatedAt`); an unparseable date (never
/// produced by the retained writers) is 0.
pub fn date_millis(value: &str) -> i64 {
    if !valid_date(value) {
        return 0;
    }
    let parse = |range: std::ops::Range<usize>| value[range].parse::<i64>().unwrap_or(0);
    let year = parse(0..4);
    let month = parse(5..7);
    let day = parse(8..10);
    // Days-from-civil (Howard Hinnant), epoch 1970-01-01.
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = if shifted_year >= 0 {
        shifted_year
    } else {
        shifted_year - 399
    } / 400;
    let year_of_era = shifted_year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    (era * 146_097 + day_of_era - 719_468) * 86_400_000
}

/// Retained `encodeURIComponent` for the reports href chart parameter.
fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        let unreserved = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The retained draft-rows plan for a resolved access fact: the
/// purchase-filtered enforced plan under enforced mode, the open plan
/// in shadow mode and when enforcement is disabled (`None`).
pub fn finance_expansion_work_plan_kind(
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> &'static str {
    match access {
        Some(access) if access.enforced => FINANCE_EXPANSION_WORK_ROWS_KIND,
        _ => FINANCE_EXPANSION_WORK_ROWS_OPEN_KIND,
    }
}

/// The retained due-draft plan for a resolved access fact, selected
/// exactly like [`finance_expansion_work_plan_kind`].
pub fn finance_expansion_due_plan_kind(
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> &'static str {
    match access {
        Some(access) if access.enforced => FINANCE_EXPANSION_WORK_DUE_KIND,
        _ => FINANCE_EXPANSION_WORK_DUE_OPEN_KIND,
    }
}

/// The retained adapter `actionAllowed(kind)`: the mapped capability's
/// resolved `settle_existing` axis. `None` (enforcement disabled)
/// admits every kind.
pub fn finance_expansion_action_allowed(
    kind: &str,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> bool {
    let Some(access) = access else { return true };
    let capability = if [
        "instrument",
        "instrument-run",
        "instrument_payment",
        "calculation",
        "book-adjustment",
        "group-edition",
        "ownership",
        "acquisition",
        "intercompany-pair",
    ]
    .contains(&kind)
        || kind.contains("financing")
    {
        access.advanced
    } else if kind == "collection" {
        access.receivables
    } else if kind == "bank" {
        access.banking
    } else {
        access.accounting
    };
    capability.settle_existing
}

/// The retained draft-row href chain, in retained order.
pub fn finance_expansion_work_href(kind: &str, chart_id: Option<&str>) -> String {
    if GROUP_KINDS.contains(&kind) {
        "/finance/group-editions".to_owned()
    } else if kind == "calculation" {
        "/finance/engines".to_owned()
    } else if kind.starts_with("instrument") {
        "/finance/instruments".to_owned()
    } else if kind.starts_with("asset-policy") {
        "/finance/asset-policies".to_owned()
    } else if kind == "book-adjustment" {
        "/finance/book-adjustments".to_owned()
    } else if [
        "contract",
        "recognition",
        "zero-usage",
        "billing-correction",
    ]
    .contains(&kind)
    {
        "/finance/contracts".to_owned()
    } else if kind == "book" {
        "/finance/setup?step=books".to_owned()
    } else if kind == "bank" {
        "/finance/bank".to_owned()
    } else if kind == "collection" {
        "/finance/collections".to_owned()
    } else {
        format!(
            "/finance/reports?chart={}",
            encode_uri_component(chart_id.unwrap_or(""))
        )
    }
}

fn is_group_kind(kind: &str) -> bool {
    GROUP_KINDS.contains(&kind)
}

/// Byte-exact Rust port of the retained draft-row mapper (one row of
/// the retained `rows.map`), including the retained non-holding
/// group-kind `canAct=false` branch. The retained scope filter that
/// drops group kinds for non-holding actors lives in
/// [`finance_expansion_work_items`].
pub fn finance_expansion_work_item(
    row: &FinanceExpansionWorkRow,
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> FinanceExpansionWorkItem {
    let allowed = finance_expansion_action_allowed(&row.kind, access);
    let self_person = actor.same_person(Some(row.prepared_by.as_str()));
    let delivery = row.kind == "collection" && row.status == "approved";
    let can_act = if is_group_kind(&row.kind) && !actor.is_holding() {
        false
    } else if delivery {
        allowed && actor.has_finance_write
    } else {
        !self_person
            && allowed
            && if row.kind == "calculation" && row.status == "prepared" {
                actor.has_finance_write
            } else {
                actor.has_finance_approve
            }
    };
    let next_action = if !allowed {
        "View retained Finance history"
    } else if delivery {
        "Record test delivery"
    } else if self_person {
        "Waiting for an independent Finance approver"
    } else {
        "Review and approve"
    };
    FinanceExpansionWorkItem {
        id: row.id.clone(),
        kind: FINANCE_EXPANSION_WORK_TYPE,
        action_kind: if delivery {
            FinanceExpansionWorkActionKind::Work
        } else {
            FinanceExpansionWorkActionKind::Approval
        },
        title: row.title.clone(),
        detail: if delivery {
            "Reviewed message ready for test delivery".to_owned()
        } else {
            format!("Review {} source evidence before approval", row.kind)
        },
        href: finance_expansion_work_href(&row.kind, row.chart_id.as_deref()),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if can_act {
            FinanceExpansionWorkQueue::Todo
        } else {
            FinanceExpansionWorkQueue::Waiting
        },
        can_act,
        responsible_queue: "Company Finance",
        next_action,
        relationships: if self_person {
            vec!["requested", "team"]
        } else if can_act {
            vec!["approval", "team"]
        } else {
            vec!["team"]
        },
    }
}

/// Byte-exact Rust port of the retained due-draft mapper (the retained
/// holding-only `due.map`); the holding gate lives in
/// [`finance_expansion_work_items`] and in the bundle read.
pub fn finance_expansion_due_work_item(
    row: &FinanceExpansionDueWorkRow,
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> FinanceExpansionWorkItem {
    let can_act = row.status == "blocked"
        && finance_expansion_action_allowed(&row.kind, access)
        && actor.has_finance_write;
    FinanceExpansionWorkItem {
        id: row.id.clone(),
        kind: FINANCE_EXPANSION_WORK_TYPE,
        action_kind: FinanceExpansionWorkActionKind::Work,
        title: format!("Scheduled {} draft", row.kind.replace('_', " ")),
        detail: row
            .last_message
            .clone()
            .unwrap_or_else(|| format!("Prepare on {} with retained source evidence", row.run_on)),
        href: "/finance/due-drafts".to_owned(),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if can_act {
            FinanceExpansionWorkQueue::Todo
        } else {
            FinanceExpansionWorkQueue::Waiting
        },
        can_act,
        responsible_queue: "Company Finance",
        next_action: if row.status == "blocked" {
            "Resolve the source issue and retry"
        } else {
            "Waiting for the scheduled date"
        },
        relationships: vec!["team"],
    }
}

/// Byte-exact Rust port of the retained omitted-due-source mapper for
/// one `due `-prefixed pending row of one close period.
pub fn finance_expansion_omitted_work_item(
    period: &FinanceExpansionClosePeriod,
    pending: &ExpansionClosePendingRow,
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> FinanceExpansionWorkItem {
    let can_act =
        finance_expansion_action_allowed(&pending.kind, access) && actor.has_finance_write;
    FinanceExpansionWorkItem {
        id: format!(
            "finance-due-source:{}:{}:{}",
            period.id, pending.kind, pending.id
        ),
        kind: FINANCE_EXPANSION_WORK_TYPE,
        action_kind: FinanceExpansionWorkActionKind::Work,
        // Retained `kind.slice(4)` drops the `due ` prefix.
        title: format!("Prepare {}", pending.kind.get(4..).unwrap_or(&pending.kind)),
        detail: format!(
            "{}: review the source evidence and prepare the missing draft before closing this period.",
            period.name
        ),
        href: if pending.kind.contains("asset") {
            "/finance/asset-policies".to_owned()
        } else if pending.kind.contains("financing") {
            "/finance/instruments".to_owned()
        } else {
            "/finance/contracts".to_owned()
        }
        .to_owned(),
        status: "source_missing".to_owned(),
        updated_at: date_millis(&period.end_date),
        queue: if can_act {
            FinanceExpansionWorkQueue::Todo
        } else {
            FinanceExpansionWorkQueue::Waiting
        },
        can_act,
        responsible_queue: "Company Finance",
        next_action: "Prepare the source draft",
        relationships: vec!["team"],
    }
}

/// Byte-exact Rust port of the retained application compose: omitted
/// due sources (period order, `due `-prefixed pending kinds only),
/// then due drafts, then draft rows — each later group holding-gated
/// and group-filtered exactly as retained.
pub fn finance_expansion_work_items(
    bundle: &FinanceExpansionWorkBundle,
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
) -> Vec<FinanceExpansionWorkItem> {
    let holding = actor.is_holding();
    let mut items = Vec::new();
    if holding {
        for period in &bundle.periods {
            let Some(by_period) = bundle
                .pending_by_period
                .iter()
                .find(|entry| entry.period_id == period.id)
            else {
                continue;
            };
            for pending in &by_period.pending {
                if pending.kind.starts_with("due ") {
                    items.push(finance_expansion_omitted_work_item(
                        period, pending, actor, access,
                    ));
                }
            }
        }
        for row in &bundle.due {
            items.push(finance_expansion_due_work_item(row, actor, access));
        }
    }
    for row in &bundle.rows {
        if !holding && is_group_kind(&row.kind) {
            continue;
        }
        items.push(finance_expansion_work_item(row, actor, access));
    }
    items
}

fn plan_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("finance expansion work read statement must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} plan bind count drift"
    );
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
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

/// Read the typed finance expansion work bundle for one actor on the
/// caller's connection (the caller owns the Holding transaction; no
/// transaction is opened, locked or committed here).
///
/// Binding contract for Work Projection: resolve `access` on this same
/// connection before calling — `None` only when package enforcement
/// is disabled, otherwise the five `financeSourceAccess` capabilities
/// (`finance.accounting`, `finance.banking`, `finance.close`,
/// `finance.advanced`, `finance.receivables`) already intersected
/// with the retained current-assignment revalidation, and `enforced`
/// from the enforcement mode. `today` is the retained Asia/Bangkok
/// business date (`YYYY-MM-DD`), validated only when the close-period
/// read actually runs (holding scope behind the close history axis).
/// A denied actor (no `finance.read`, or accounting `history ==
/// false`) returns an empty bundle, never an error. Beta/module
/// applicability is decided by the caller before invoking this port;
/// presentation is [`finance_expansion_work_items`].
pub async fn read_finance_expansion_work_bundle(
    connection: &mut PgConnection,
    actor: &FinanceExpansionWorkActor,
    access: Option<&FinanceExpansionWorkPurchaseAccess>,
    today: &str,
) -> Result<FinanceExpansionWorkBundle, Error> {
    if denied(actor, access) {
        return Ok(FinanceExpansionWorkBundle::default());
    }
    if !valid_id(&actor.company_id) {
        return Err(invalid_actor().into());
    }
    let holding = actor.is_holding();
    if holding && close_history(access) && !valid_date(today) {
        return Err(invalid_actor().into());
    }

    // Retained rows read: company id bound once per union branch (18).
    let mut query = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
        finance_expansion_work_plan_kind(access),
    )));
    for _ in 0..18 {
        query = query.bind(&actor.company_id);
    }
    let rows = query.fetch_all(&mut *connection).await?;
    let mut bundle_rows = Vec::with_capacity(rows.len());
    for row in rows {
        bundle_rows.push(FinanceExpansionWorkRow {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            kind: row.try_get("kind")?,
            chart_id: row.try_get("chart_id")?,
            status: row.try_get("status")?,
            prepared_by: row.try_get("prepared_by")?,
            updated_at: row.try_get("updated_at")?,
        });
    }

    let mut due = Vec::new();
    let mut periods = Vec::new();
    let mut pending_by_period = Vec::new();
    if holding {
        // Retained due read (holding-only in the application mapper).
        let due_rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
            finance_expansion_due_plan_kind(access),
        )))
        .bind(&actor.company_id)
        .fetch_all(&mut *connection)
        .await?;
        for row in due_rows {
            due.push(FinanceExpansionDueWorkRow {
                id: row.try_get("id")?,
                kind: row.try_get("kind")?,
                run_on: row.try_get("run_on")?,
                status: row.try_get("status")?,
                last_message: row.try_get("last_message")?,
                updated_at: row.try_get("updated_at")?,
            });
        }

        // Retained periods read behind the close history axis, then the
        // retained per-period pending read with its owner-side
        // financing filter (`finance.advanced` history).
        if close_history(access) {
            let period_rows = sqlx::query(sqlx::AssertSqlSafe(plan_sql(
                FINANCE_EXPANSION_CLOSE_PERIODS_KIND,
            )))
            .bind(&actor.company_id)
            .bind(today)
            .fetch_all(&mut *connection)
            .await?;
            for row in period_rows {
                periods.push(FinanceExpansionClosePeriod {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    start_date: row.try_get("start_date")?,
                    end_date: row.try_get("end_date")?,
                });
            }
            for period in &periods {
                let pending = expansion_close_pending(
                    connection,
                    &actor.company_id,
                    &period.start_date,
                    &period.end_date,
                )
                .await?
                .into_iter()
                .filter(|row| !row.kind.contains("financing") || advanced_history(access))
                .collect();
                pending_by_period.push(FinanceExpansionPendingByPeriod {
                    period_id: period.id.clone(),
                    pending,
                });
            }
        }
    }

    Ok(FinanceExpansionWorkBundle {
        rows: bundle_rows,
        due,
        periods,
        pending_by_period,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn capability(history: bool, settle_existing: bool) -> FinanceExpansionPurchaseCapability {
        FinanceExpansionPurchaseCapability {
            history,
            settle_existing,
        }
    }

    fn admitted() -> FinanceExpansionWorkPurchaseAccess {
        FinanceExpansionWorkPurchaseAccess {
            accounting: capability(true, true),
            banking: capability(true, true),
            close: capability(true, true),
            advanced: capability(true, true),
            receivables: capability(true, true),
            enforced: false,
        }
    }

    fn actor() -> FinanceExpansionWorkActor {
        FinanceExpansionWorkActor {
            user_id: "manager-a".into(),
            company_id: "company".into(),
            scope_kind: "holding".into(),
            person_user_ids: Vec::new(),
            has_finance_read: true,
            has_finance_write: true,
            has_finance_approve: true,
        }
    }

    fn row(kind: &str, status: &str) -> FinanceExpansionWorkRow {
        FinanceExpansionWorkRow {
            id: format!("row-{kind}"),
            title: format!("Title {kind}"),
            kind: kind.into(),
            chart_id: Some("chart-1".into()),
            status: status.into(),
            prepared_by: "maker-a".into(),
            updated_at: 42,
        }
    }

    #[test]
    fn independent_approver_presentation_is_exact() {
        let item = finance_expansion_work_item(&row("calculation", "reviewed"), &actor(), None);
        assert_eq!(item.id, "row-calculation");
        assert_eq!(item.kind, "finance_review");
        assert_eq!(item.action_kind, FinanceExpansionWorkActionKind::Approval);
        assert_eq!(item.title, "Title calculation");
        assert_eq!(
            item.detail,
            "Review calculation source evidence before approval"
        );
        assert_eq!(item.href, "/finance/engines");
        assert_eq!(item.status, "reviewed");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue, FinanceExpansionWorkQueue::Todo);
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Company Finance");
        assert_eq!(item.next_action, "Review and approve");
        assert_eq!(item.relationships, ["approval", "team"]);
    }

    #[test]
    fn calculation_prepared_needs_write_not_approve() {
        let prepared = row("calculation", "prepared");
        assert!(finance_expansion_work_item(&prepared, &actor(), None).can_act);

        let mut write_only = actor();
        write_only.has_finance_approve = false;
        assert!(finance_expansion_work_item(&prepared, &write_only, None).can_act);

        let mut approve_only = actor();
        approve_only.has_finance_write = false;
        assert!(!finance_expansion_work_item(&prepared, &approve_only, None).can_act);

        // Reviewed calculations fall back to the approve permission.
        let reviewed = row("calculation", "reviewed");
        assert!(!finance_expansion_work_item(&reviewed, &write_only, None).can_act);
        assert!(finance_expansion_work_item(&reviewed, &approve_only, None).can_act);
    }

    #[test]
    fn self_prepared_rows_wait_for_an_independent_approver() {
        let mut own = actor();
        own.user_id = "maker-a".into();
        let item = finance_expansion_work_item(&row("contract", "draft"), &own, None);
        assert!(!item.can_act);
        assert_eq!(item.queue, FinanceExpansionWorkQueue::Waiting);
        assert_eq!(
            item.next_action,
            "Waiting for an independent Finance approver"
        );
        assert_eq!(item.relationships, ["requested", "team"]);

        // Alias membership is the retained same-person rule.
        let mut aliased = actor();
        aliased.person_user_ids = vec!["maker-a".into()];
        assert!(!finance_expansion_work_item(&row("contract", "draft"), &aliased, None).can_act);
    }

    #[test]
    fn collection_delivery_is_work_not_approval() {
        let item = finance_expansion_work_item(&row("collection", "approved"), &actor(), None);
        assert!(item.can_act);
        assert_eq!(item.action_kind, FinanceExpansionWorkActionKind::Work);
        assert_eq!(item.detail, "Reviewed message ready for test delivery");
        assert_eq!(item.href, "/finance/collections");
        assert_eq!(item.next_action, "Record test delivery");

        // Delivery needs finance.write even from the preparer, and a
        // drained receivables axis wins the next-action wording.
        let mut maker = actor();
        maker.user_id = "maker-a".into();
        let item = finance_expansion_work_item(&row("collection", "approved"), &maker, None);
        assert!(item.can_act);
        assert_eq!(item.relationships, ["requested", "team"]);

        let mut drained = admitted();
        drained.receivables = capability(true, false);
        let item =
            finance_expansion_work_item(&row("collection", "approved"), &actor(), Some(&drained));
        assert!(!item.can_act);
        assert_eq!(item.next_action, "View retained Finance history");

        // A draft (not approved) collection is an ordinary approval row.
        let draft = finance_expansion_work_item(&row("collection", "draft"), &actor(), None);
        assert_eq!(draft.action_kind, FinanceExpansionWorkActionKind::Approval);
        assert_eq!(
            draft.detail,
            "Review collection source evidence before approval"
        );
    }

    #[test]
    fn drained_capability_wins_next_action_and_closes_action() {
        let mut drained = admitted();
        drained.advanced = capability(true, false);
        let item =
            finance_expansion_work_item(&row("instrument", "draft"), &actor(), Some(&drained));
        assert!(!item.can_act);
        assert_eq!(item.queue, FinanceExpansionWorkQueue::Waiting);
        assert_eq!(item.next_action, "View retained Finance history");
        // Retained quirk: relationships still follow self/canAct only.
        assert_eq!(item.relationships, ["team"]);

        let mut own = actor();
        own.user_id = "maker-a".into();
        let item = finance_expansion_work_item(&row("instrument", "draft"), &own, Some(&drained));
        assert_eq!(item.next_action, "View retained Finance history");
        assert_eq!(item.relationships, ["requested", "team"]);
    }

    #[test]
    fn action_allowed_maps_each_kind_to_its_capability() {
        let mut access = admitted();
        access.advanced = capability(true, false);
        access.banking = capability(true, false);
        access.receivables = capability(true, false);
        access.accounting = capability(true, true);
        for kind in [
            "instrument",
            "instrument-run",
            "instrument_payment",
            "calculation",
            "book-adjustment",
            "group-edition",
            "ownership",
            "acquisition",
            "intercompany-pair",
            "financing payment",
            "due financing payment",
        ] {
            assert!(
                !finance_expansion_action_allowed(kind, Some(&access)),
                "{kind}"
            );
        }
        assert!(!finance_expansion_action_allowed(
            "collection",
            Some(&access)
        ));
        assert!(!finance_expansion_action_allowed("bank", Some(&access)));
        for kind in ["contract", "book", "asset-policy", "recognition"] {
            assert!(
                finance_expansion_action_allowed(kind, Some(&access)),
                "{kind}"
            );
        }
        // Disabled enforcement admits everything.
        assert!(finance_expansion_action_allowed("instrument", None));
        assert!(finance_expansion_action_allowed("collection", None));
    }

    #[test]
    fn href_chain_matches_the_retained_order() {
        let cases = [
            ("group-edition", "/finance/group-editions"),
            ("ownership", "/finance/group-editions"),
            ("acquisition", "/finance/group-editions"),
            ("intercompany-pair", "/finance/group-editions"),
            ("calculation", "/finance/engines"),
            ("instrument", "/finance/instruments"),
            ("instrument-run", "/finance/instruments"),
            ("asset-policy", "/finance/asset-policies"),
            ("asset-policy-run", "/finance/asset-policies"),
            ("book-adjustment", "/finance/book-adjustments"),
            ("contract", "/finance/contracts"),
            ("recognition", "/finance/contracts"),
            ("zero-usage", "/finance/contracts"),
            ("billing-correction", "/finance/contracts"),
            ("book", "/finance/setup?step=books"),
            ("bank", "/finance/bank"),
            ("collection", "/finance/collections"),
            ("budget", "/finance/reports?chart=chart-1"),
        ];
        for (kind, href) in cases {
            assert_eq!(
                finance_expansion_work_href(kind, Some("chart-1")),
                href,
                "{kind}"
            );
        }
        // Retained quirk: book-adjustment hits its own branch before
        // the instrument/asset prefixes can claim other kinds.
        assert_eq!(
            finance_expansion_work_href("book-adjustment", None),
            "/finance/book-adjustments"
        );
        // Reports href encodes a missing chart as empty and escapes
        // reserved chart characters like encodeURIComponent.
        assert_eq!(
            finance_expansion_work_href("budget", None),
            "/finance/reports?chart="
        );
        assert_eq!(
            finance_expansion_work_href("budget", Some("a b/c")),
            "/finance/reports?chart=a%20b%2Fc"
        );
    }

    #[test]
    fn group_kinds_are_holding_only_at_compose() {
        let mut branch = actor();
        branch.scope_kind = "branch".into();
        let bundle = FinanceExpansionWorkBundle {
            rows: vec![row("group-edition", "draft"), row("contract", "draft")],
            ..Default::default()
        };
        let items = finance_expansion_work_items(&bundle, &branch, None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "row-contract");

        // Direct mapping of a group row outside holding scope keeps
        // the retained canAct=false branch.
        let direct = finance_expansion_work_item(&row("ownership", "draft"), &branch, None);
        assert!(!direct.can_act);
        assert_eq!(direct.href, "/finance/group-editions");

        let holding_items = finance_expansion_work_items(&bundle, &actor(), None);
        assert_eq!(holding_items.len(), 2);
        assert!(holding_items[0].can_act);
    }

    #[test]
    fn due_presentation_is_exact() {
        let blocked = FinanceExpansionDueWorkRow {
            id: "due-1".into(),
            kind: "instrument_payment".into(),
            run_on: "2026-11-30".into(),
            status: "blocked".into(),
            last_message: None,
            updated_at: 7,
        };
        let item = finance_expansion_due_work_item(&blocked, &actor(), None);
        assert_eq!(item.id, "due-1");
        assert_eq!(item.kind, "finance_review");
        assert_eq!(item.action_kind, FinanceExpansionWorkActionKind::Work);
        assert_eq!(item.title, "Scheduled instrument payment draft");
        assert_eq!(
            item.detail,
            "Prepare on 2026-11-30 with retained source evidence"
        );
        assert_eq!(item.href, "/finance/due-drafts");
        assert_eq!(item.queue, FinanceExpansionWorkQueue::Todo);
        assert!(item.can_act);
        assert_eq!(item.next_action, "Resolve the source issue and retry");
        assert_eq!(item.responsible_queue, "Company Finance");
        assert_eq!(item.relationships, ["team"]);

        let mut scheduled = blocked.clone();
        scheduled.status = "scheduled".into();
        scheduled.last_message = Some("Waiting for bank evidence".into());
        let item = finance_expansion_due_work_item(&scheduled, &actor(), None);
        assert!(!item.can_act);
        assert_eq!(item.queue, FinanceExpansionWorkQueue::Waiting);
        assert_eq!(item.detail, "Waiting for bank evidence");
        assert_eq!(item.next_action, "Waiting for the scheduled date");

        // Blocked needs write permission and the advanced settle axis
        // (instrument_payment maps to finance.advanced).
        let mut readonly = actor();
        readonly.has_finance_write = false;
        assert!(!finance_expansion_due_work_item(&blocked, &readonly, None).can_act);
        let mut drained = admitted();
        drained.advanced = capability(true, false);
        assert!(!finance_expansion_due_work_item(&blocked, &actor(), Some(&drained)).can_act);
    }

    #[test]
    fn omitted_presentation_and_href_branches_are_exact() {
        let period = FinanceExpansionClosePeriod {
            id: "period-1".into(),
            name: "2026-01".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
        };
        let pending = ExpansionClosePendingRow {
            kind: "due asset depreciation".into(),
            id: "asset-1".into(),
        };
        let item = finance_expansion_omitted_work_item(&period, &pending, &actor(), None);
        assert_eq!(
            item.id,
            "finance-due-source:period-1:due asset depreciation:asset-1"
        );
        assert_eq!(item.title, "Prepare asset depreciation");
        assert_eq!(
            item.detail,
            "2026-01: review the source evidence and prepare the missing draft before closing this period."
        );
        assert_eq!(item.href, "/finance/asset-policies");
        assert_eq!(item.status, "source_missing");
        assert_eq!(item.updated_at, date_millis("2026-01-31"));
        assert_eq!(item.updated_at, 1_769_817_600_000);
        assert!(item.can_act);
        assert_eq!(item.next_action, "Prepare the source draft");

        let financing = ExpansionClosePendingRow {
            kind: "due financing payment".into(),
            id: "inst-1:1".into(),
        };
        let item = finance_expansion_omitted_work_item(&period, &financing, &actor(), None);
        assert_eq!(item.href, "/finance/instruments");
        assert_eq!(item.title, "Prepare financing payment");

        let contract = ExpansionClosePendingRow {
            kind: "due contract billing".into(),
            id: "contract-1:2026-01".into(),
        };
        let item = finance_expansion_omitted_work_item(&period, &contract, &actor(), None);
        assert_eq!(item.href, "/finance/contracts");

        // Drained advanced axis closes a financing omission.
        let mut drained = admitted();
        drained.advanced = capability(true, false);
        assert!(
            !finance_expansion_omitted_work_item(&period, &financing, &actor(), Some(&drained))
                .can_act
        );
    }

    #[test]
    fn compose_orders_omitted_then_due_then_rows_and_gates_scope() {
        let period = FinanceExpansionClosePeriod {
            id: "period-1".into(),
            name: "2026-01".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
        };
        let bundle = FinanceExpansionWorkBundle {
            rows: vec![row("contract", "draft")],
            due: vec![FinanceExpansionDueWorkRow {
                id: "due-1".into(),
                kind: "billing".into(),
                run_on: "2026-02-01".into(),
                status: "scheduled".into(),
                last_message: None,
                updated_at: 9,
            }],
            periods: vec![period.clone()],
            pending_by_period: vec![FinanceExpansionPendingByPeriod {
                period_id: "period-1".into(),
                pending: vec![
                    ExpansionClosePendingRow {
                        kind: "revenue recognition".into(),
                        id: "rec-1".into(),
                    },
                    ExpansionClosePendingRow {
                        kind: "due contract billing".into(),
                        id: "contract-9:2026-01".into(),
                    },
                ],
            }],
        };
        let items = finance_expansion_work_items(&bundle, &actor(), None);
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "finance-due-source:period-1:due contract billing:contract-9:2026-01",
                "due-1",
                "row-contract"
            ]
        );

        // Outside holding scope neither omitted nor due items compose.
        let mut department = actor();
        department.scope_kind = "department".into();
        let items = finance_expansion_work_items(&bundle, &department, None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "row-contract");
    }

    #[test]
    fn deny_to_empty_covers_read_and_accounting_history_gates() {
        let admitted_access = admitted();
        assert!(!denied(&actor(), None));
        assert!(!denied(&actor(), Some(&admitted_access)));

        let mut unreadable = actor();
        unreadable.has_finance_read = false;
        assert!(denied(&unreadable, None));
        assert!(denied(&unreadable, Some(&admitted_access)));

        let mut historyless = admitted_access;
        historyless.accounting = capability(false, true);
        assert!(denied(&actor(), Some(&historyless)));

        // Close/advanced history gate only their own branches.
        let mut close_historyless = admitted_access;
        close_historyless.close = capability(false, true);
        assert!(!denied(&actor(), Some(&close_historyless)));
        assert!(!close_history(Some(&close_historyless)));
        assert!(close_history(None));

        let mut advanced_historyless = admitted_access;
        advanced_historyless.advanced = capability(false, true);
        assert!(!advanced_history(Some(&advanced_historyless)));
        assert!(advanced_history(None));
    }

    #[test]
    fn plan_selection_and_binds_match_the_registered_plans() {
        let mut enforced = admitted();
        enforced.enforced = true;
        assert_eq!(
            finance_expansion_work_plan_kind(Some(&enforced)),
            FINANCE_EXPANSION_WORK_ROWS_KIND
        );
        assert_eq!(
            finance_expansion_due_plan_kind(Some(&enforced)),
            FINANCE_EXPANSION_WORK_DUE_KIND
        );
        assert_eq!(
            finance_expansion_work_plan_kind(Some(&admitted())),
            FINANCE_EXPANSION_WORK_ROWS_OPEN_KIND
        );
        assert_eq!(
            finance_expansion_work_plan_kind(None),
            FINANCE_EXPANSION_WORK_ROWS_OPEN_KIND
        );
        assert_eq!(
            finance_expansion_due_plan_kind(None),
            FINANCE_EXPANSION_WORK_DUE_OPEN_KIND
        );

        let expectations = [
            (FINANCE_EXPANSION_WORK_ROWS_KIND, 18),
            (FINANCE_EXPANSION_WORK_ROWS_OPEN_KIND, 18),
            (FINANCE_EXPANSION_WORK_DUE_KIND, 1),
            (FINANCE_EXPANSION_WORK_DUE_OPEN_KIND, 1),
            (FINANCE_EXPANSION_CLOSE_PERIODS_KIND, 2),
        ];
        for (kind, binds) in expectations {
            let statement = read_statement(kind).expect("registered expansion work plan");
            assert_eq!(statement.bind_count, binds, "{kind} bind count");
            let sql = plan_sql(kind);
            assert!(!sql.contains('?'), "{kind} renumbered");
            for index in 1..=binds {
                assert!(sql.contains(&format!("${index}")), "{kind} ${index}");
            }
        }
    }

    #[test]
    fn same_person_and_date_millis_match_the_retained_helpers() {
        let base = actor();
        assert!(base.is_holding());
        assert!(base.same_person(Some("manager-a")));
        assert!(!base.same_person(Some("someone-else")));
        assert!(!base.same_person(None));
        let mut aliased = actor();
        aliased.person_user_ids = vec!["maker-a".into()];
        assert!(aliased.same_person(Some("maker-a")));

        assert_eq!(date_millis("1970-01-01"), 0);
        assert_eq!(date_millis("2026-01-31"), 1_769_817_600_000);
        assert_eq!(date_millis("2026-02-30"), 0);
        assert_eq!(date_millis(""), 0);
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = erpx_platform_runtime_server::public::postgres::load_migrations(
            &root,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        erpx_platform_runtime_server::public::postgres::migrate_database(
            pool,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','customer','C-1','Party One','THB',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','maker',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,created_at,updated_at) VALUES \
             ('acct-balance','chart-1','company','2100','Balance','liability','THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue','THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES \
             ('inv-1','company','party-1','receivable','INV-1','2026-01-05','2026-01-31','THB',10000,0,10000,10000,'acct-balance','acct-rev','maker',1,1);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31','open',0),\
             ('period-future','company','2026-03','2026-03-01','2026-03-31','open',0);\
             INSERT INTO finance_plan_editions(id,company_id,chart_id,kind,name,edition,status,content_json,content_hash,prepared_by,created_at) VALUES \
             ('plan-1','company','chart-1','budget','Plan One',1,'draft','{}','hash-plan','maker-a',1000);\
             INSERT INTO finance_calculation_runs(id,company_id,holding_id,kind,policy_version,currency,currency_scale,source_hash,input_json,result_json,explanation_json,status,prepared_by,created_at,updated_at) VALUES \
             ('calc-1','company','holding-1','cash_flow',1,'THB',2,'hash-calc','{}','{}','{\"engine\":\"cash-flow\"}','prepared','maker-a',1,5000);\
             INSERT INTO finance_collection_cases(id,company_id,root_id,invoice_id,invoice_version,as_of_date,stage,amount_minor,currency,message,source_hash,status,prepared_by,created_at) VALUES \
             ('coll-1','company','coll-1','inv-1',1,'2026-01-10','initial',10000,'THB','Please pay','hash-coll','approved','maker-a',4000);\
             INSERT INTO finance_instrument_editions(id,company_id,root_id,kind,number,name,chart_id,edition,status,content_json,schedule_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
             ('inst-1','company','inst-root','loan','LN-1','Loan One','chart-1',1,'draft','{\"startDate\":\"2026-01-15\"}','{\"rows\":[{\"ordinal\":1,\"dueDate\":\"2026-01-20\"}]}','hash-inst','maker-a','Prepare loan',1,4500),\
             ('inst-active','company','inst-root-active','loan','LN-2','Loan Two','chart-1',1,'active','{\"startDate\":\"2026-01-15\"}','{\"rows\":[{\"ordinal\":1,\"dueDate\":\"2026-01-20\"}]}','hash-inst-active','maker-a','Activate loan',1,4400);\
             INSERT INTO finance_group_report_editions(id,holding_id,company_id,root_id,edition,start_date,end_date,currency,status,content_json,source_json,result_json,source_hash,export_content,export_sha256,prepared_by,reason,created_at,updated_at) VALUES \
             ('group-1','holding-1','company','group-root',1,'2026-01-01','2026-01-31','THB','draft','{}','{}','{}','hash-group','','hash','maker-a','Prepare group edition',1,3000);\
             INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
             ('contract-draft','company','contract-root-draft','C-DRAFT','Draft Contract','chart-1','party-1','2026-01-01','2026-12-31',1,'draft','{\"cycle\":\"monthly\"}','hash-contract-draft','maker-a','Prepare contract',1,2000),\
             ('contract-active','company','contract-root-active','C-ACTIVE','Active Contract','chart-1','party-1','2026-01-01','2026-12-31',1,'active','{\"cycle\":\"monthly\"}','hash-contract-active','maker-a','Activate contract',1,1500);\
             INSERT INTO finance_due_drafts(id,company_id,holding_id,kind,source_id,run_on,source_version,input_json,input_hash,status,delegated_by,assignment_id,assignment_version,role,reason,created_at,updated_at) VALUES \
             ('due-blocked','company','holding-1','billing','src-1','2026-02-01',1,'{}','hash-due-1','blocked','delegator','assignment-1',1,'finance_operator','Schedule billing',1,6000),\
             ('due-scheduled','company','holding-1','instrument_payment','inst-1','2026-03-01',1,'{}','hash-due-2','scheduled','delegator','assignment-1',1,'finance_operator','Schedule payment',1,5500)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn expansion_work_bundle_scope_deny_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let holding = actor();

            // Enforcement disabled: open plans in retained order
            // (updated_at DESC), holding due drafts, the one elapsed
            // close period, and its pending list (contract billing +
            // financing sources).
            let bundle =
                read_finance_expansion_work_bundle(&mut transaction, &holding, None, "2026-02-01")
                    .await
                    .unwrap();
            let row_ids: Vec<&str> = bundle.rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(
                row_ids,
                [
                    "calc-1",
                    "coll-1",
                    "plan-1",
                    "contract-draft",
                    "group-1",
                    "inst-1"
                ]
            );
            let calc = bundle.rows.iter().find(|row| row.id == "calc-1").unwrap();
            assert_eq!(calc.kind, "calculation");
            assert_eq!(calc.status, "prepared");
            assert_eq!(calc.chart_id, None);
            let coll = bundle.rows.iter().find(|row| row.id == "coll-1").unwrap();
            assert_eq!(coll.kind, "collection");
            assert_eq!(coll.status, "approved");

            let due_ids: Vec<&str> = bundle.due.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(due_ids, ["due-blocked", "due-scheduled"]);
            assert_eq!(bundle.periods.len(), 1);
            assert_eq!(bundle.periods[0].id, "period-1");
            assert_eq!(bundle.pending_by_period.len(), 1);
            let pending_kinds: Vec<&str> = bundle.pending_by_period[0]
                .pending
                .iter()
                .map(|row| row.kind.as_str())
                .collect();
            assert!(
                pending_kinds.contains(&"due contract billing"),
                "{pending_kinds:?}"
            );
            assert!(
                pending_kinds.contains(&"due financing payment"),
                "{pending_kinds:?}"
            );

            // Compose: omitted first (contract billing + financing),
            // then due, then rows in plan order.
            let items = finance_expansion_work_items(&bundle, &holding, None);
            assert_eq!(items[0].status, "source_missing");
            assert!(
                items[0].id.starts_with("finance-due-source:period-1:due "),
                "{}",
                items[0].id
            );
            let calc_item = items.iter().find(|item| item.id == "calc-1").unwrap();
            assert_eq!(calc_item.href, "/finance/engines");
            assert!(calc_item.can_act);
            let coll_item = items.iter().find(|item| item.id == "coll-1").unwrap();
            assert_eq!(coll_item.href, "/finance/collections");
            assert_eq!(coll_item.action_kind, FinanceExpansionWorkActionKind::Work);
            let blocked = items.iter().find(|item| item.id == "due-blocked").unwrap();
            assert!(blocked.can_act);
            assert_eq!(blocked.title, "Scheduled billing draft");

            // Enforced mode without grants: purchase-filtered plans
            // drop the instrument/group/calculation/collection rows
            // and the instrument_payment due draft.
            let mut enforced_access = admitted();
            enforced_access.enforced = true;
            let bundle = read_finance_expansion_work_bundle(
                &mut transaction,
                &holding,
                Some(&enforced_access),
                "2026-02-01",
            )
            .await
            .unwrap();
            assert!(bundle.rows.iter().all(|row| row.id != "inst-1"));
            assert!(bundle.rows.iter().all(|row| row.id != "calc-1"));
            assert!(bundle.rows.iter().all(|row| row.id != "group-1"));
            assert!(bundle.rows.iter().all(|row| row.id != "coll-1"));
            assert!(bundle.rows.iter().any(|row| row.id == "plan-1"));
            assert!(bundle.due.iter().all(|row| row.id != "due-scheduled"));
            assert!(bundle.due.iter().any(|row| row.id == "due-blocked"));

            // No close history: no periods and no pending, rows/due stay.
            let mut no_close = admitted();
            no_close.close = capability(false, true);
            let bundle = read_finance_expansion_work_bundle(
                &mut transaction,
                &holding,
                Some(&no_close),
                "2026-02-01",
            )
            .await
            .unwrap();
            assert!(bundle.periods.is_empty());
            assert!(bundle.pending_by_period.is_empty());
            assert_eq!(bundle.rows.len(), 6);
            assert_eq!(bundle.due.len(), 2);

            // No advanced history: financing pending kinds drop out,
            // the contract-billing omission remains.
            let mut no_advanced = admitted();
            no_advanced.advanced = capability(false, true);
            let bundle = read_finance_expansion_work_bundle(
                &mut transaction,
                &holding,
                Some(&no_advanced),
                "2026-02-01",
            )
            .await
            .unwrap();
            let pending_kinds: Vec<&str> = bundle.pending_by_period[0]
                .pending
                .iter()
                .map(|row| row.kind.as_str())
                .collect();
            assert!(
                pending_kinds.contains(&"due contract billing"),
                "{pending_kinds:?}"
            );
            assert!(
                pending_kinds.iter().all(|kind| !kind.contains("financing")),
                "{pending_kinds:?}"
            );

            // Branch scope: due and periods never read; the group row
            // is present in the bundle but filtered at compose.
            let mut branch = holding.clone();
            branch.scope_kind = "branch".into();
            let bundle =
                read_finance_expansion_work_bundle(&mut transaction, &branch, None, "2026-02-01")
                    .await
                    .unwrap();
            assert_eq!(bundle.rows.len(), 6);
            assert!(bundle.due.is_empty());
            assert!(bundle.periods.is_empty());
            assert!(bundle.pending_by_period.is_empty());
            let items = finance_expansion_work_items(&bundle, &branch, None);
            assert_eq!(items.len(), 5);
            assert!(items.iter().all(|item| item.id != "group-1"));

            // Company isolation.
            let mut foreign = holding.clone();
            foreign.company_id = "another-company".into();
            let bundle =
                read_finance_expansion_work_bundle(&mut transaction, &foreign, None, "2026-02-01")
                    .await
                    .unwrap();
            assert_eq!(bundle, FinanceExpansionWorkBundle::default());

            // Deny-to-empty owner gates: no rows and no error.
            let mut unreadable = holding.clone();
            unreadable.has_finance_read = false;
            let bundle = read_finance_expansion_work_bundle(
                &mut transaction,
                &unreadable,
                None,
                "2026-02-01",
            )
            .await
            .unwrap();
            assert_eq!(bundle, FinanceExpansionWorkBundle::default());

            let mut accountingless = admitted();
            accountingless.accounting = capability(false, true);
            let bundle = read_finance_expansion_work_bundle(
                &mut transaction,
                &holding,
                Some(&accountingless),
                "2026-02-01",
            )
            .await
            .unwrap();
            assert_eq!(bundle, FinanceExpansionWorkBundle::default());

            // A malformed company fails closed instead of reaching SQL.
            let mut malformed = holding.clone();
            malformed.company_id = "bad company".into();
            match read_finance_expansion_work_bundle(
                &mut transaction,
                &malformed,
                None,
                "2026-02-01",
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(error.code, "FINANCE_EXPANSION_WORK_ACTOR_INVALID");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            // A malformed today fails closed only on the periods path.
            match read_finance_expansion_work_bundle(&mut transaction, &holding, None, "2026-02-30")
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FINANCE_EXPANSION_WORK_ACTOR_INVALID");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
