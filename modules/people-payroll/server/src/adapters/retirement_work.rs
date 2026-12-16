//! Owner-local retirement-clearance work-rows port for Work Projection F4.
//!
//! Rust port of the retained TypeScript `retirementWork` read
//! (`adapters/retirement-clearance.ts` over
//! `application/retirement-clearance.ts` `retirementWork` +
//! `domain/retirement-clearance.ts` `canCompleteClearance`):
//!
//! * visibility is the registered owner plan
//!   ([`RD_RETIREMENT_TASKS`], binds `[company, branch, branch,
//!   department, department]`, clearance tasks only) plus the retained
//!   row filter: a task is visible when the actor is its assignee,
//!   holds `people.manage`, or holds the task kind's clearance
//!   permission — visibility is deny-to-empty at the owner level,
//!   never caller-side filtering beyond that retained rule;
//! * [`retirement_work_item`] is the byte-exact presentation mapper
//!   of the retained mapping, including the retained
//!   `canCompleteClearance` quirks: payroll/finance/directory tasks
//!   can only be completed from an unscoped (no branch, no department)
//!   context, and kinds without a clearance permission need none;
//! * the enforced purchase filter (`filterPeopleLifecycleWork` in the
//!   retained adapter, executed by the binding over the people-work
//!   source read) is kept as the pure
//!   [`filter_retirement_work_items`] stage: `None` (disabled/shadow
//!   access) leaves items untouched; otherwise rows the source read
//!   does not return drop, history-less rows drop, granted rows keep,
//!   and every other row is rewritten to not-actable. The binding
//!   resolves that source read on the same connection (see
//!   [`read_retirement_work_items`] binding contract).
//!
//! Beta-skip (`if (!actor.beta)`) and the production `people_payroll`
//! module gate are Work Projection job-construction concerns; they
//! are not re-decided here.
use crate::adapters::native_read_sql::{RD_RETIREMENT_TASKS, read_statement};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this work-rows port.
pub const CONTRACT_VERSION: &str = "people-payroll.retirement-work.v1";

/// The WorkItem `type` the retained mapper stamps on every row.
pub const RETIREMENT_WORK_TYPE: &str = "people_lifecycle";

/// The retained retirement-tasks plan executed for the scoped rows
/// (binds: company, branch, branch, department, department).
pub const RETIREMENT_TASKS_KIND: &str = RD_RETIREMENT_TASKS;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// The actor facts the retained owner read binds, projected by the
/// binding from its authorized work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetirementWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
}

impl RetirementWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_people_manage(&self) -> bool {
        self.has_permission("people.manage")
    }
}

/// Retained `clearancePermissions[kind]`: the permission a clearance
/// kind additionally requires, or `None` for kinds with no mapped
/// permission (`handover`, `equipment`, and any unknown kind — the
/// retained record lookup is falsy for all of them).
pub fn clearance_permission(kind: &str) -> Option<&'static str> {
    match kind {
        "hr" => Some("people.manage"),
        "directory" => Some("iam.directory.manage"),
        "payroll" => Some("payroll.prepare"),
        "finance" => Some("finance.write"),
        _ => None,
    }
}

/// Kinds the retained completion rule restricts to unscoped contexts.
fn company_scoped_kind(kind: &str) -> bool {
    matches!(kind, "payroll" | "finance" | "directory")
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "RETIREMENT_WORK_ACTOR_INVALID",
        "Use one bounded retirement clearance work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RETIREMENT_WORK_UNAVAILABLE",
        "The retirement clearance work rows are unavailable.",
    )
}

fn bounded_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let Ok(year) = value[0..4].parse::<u32>() else {
        return false;
    };
    let Ok(month) = value[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = value[8..10].parse::<u32>() else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// Epoch milliseconds for `Date.parse(due_date + 'T00:00:00+07:00')`
/// (the retained fixed Asia/Bangkok offset). `None` only for an
/// invalid calendar date, which validation rejects before mapping.
fn due_at_ms(due_date: &str) -> Option<i64> {
    if !valid_date(due_date) {
        return None;
    }
    let parse = |range: std::ops::Range<usize>| due_date[range].parse::<i64>().unwrap_or(0);
    let year = parse(0..4);
    let month = parse(5..7);
    let day = parse(8..10);
    let y_adj = if month <= 2 { year - 1 } else { year };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400_000 - 7 * 3_600_000)
}

/// One retirement clearance task row, as projected by the
/// retirement-tasks plan (`t.*` plus the case person's legal name).
/// Only the columns the retained work mapping reads are retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetirementWorkRow {
    pub id: String,
    pub case_id: String,
    pub title: String,
    pub status: String,
    pub assignee_id: Option<String>,
    pub clearance_type: String,
    pub updated_at: i64,
    pub due_date: Option<String>,
    pub responsibility: Option<String>,
    pub legal_name: String,
}

impl RetirementWorkRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_text(&self.id)
            && bounded_text(&self.case_id)
            && bounded_text(&self.title)
            && bounded_text(&self.legal_name)
            && matches!(
                self.status.as_str(),
                "pending" | "completed" | "not_required" | "cancelled"
            )
            && matches!(
                self.clearance_type.as_str(),
                "hr" | "handover" | "equipment" | "directory" | "payroll" | "finance"
            )
            && (0..=MAX_SAFE).contains(&self.updated_at)
            && self.due_date.as_deref().is_none_or(valid_date)
            && self.assignee_id.as_deref().is_none_or(bounded_text);
        if valid { Ok(()) } else { Err(unavailable()) }
    }

    /// Retained row visibility: assignee, `people.manage` holder, or
    /// holder of the kind's clearance permission.
    pub fn visible_to(&self, actor: &RetirementWorkActor) -> bool {
        self.assignee_id.as_deref() == Some(actor.user_id.as_str())
            || actor.has_people_manage()
            || clearance_permission(&self.clearance_type)
                .is_some_and(|permission| actor.has_permission(permission))
    }

    /// Retained `canCompleteClearance`: assignee only, kind permission
    /// when mapped, and payroll/finance/directory kinds only from an
    /// unscoped (no branch, no department) context.
    pub fn can_complete(&self, actor: &RetirementWorkActor) -> bool {
        self.assignee_id.as_deref() == Some(actor.user_id.as_str())
            && clearance_permission(&self.clearance_type)
                .is_none_or(|permission| actor.has_permission(permission))
            && (!company_scoped_kind(&self.clearance_type)
                || (actor.branch_id.is_none() && actor.department_id.is_none()))
    }
}

/// The exact presentation row of the retained mapping (plus the
/// filter stage's `actionKind`/`nextAction` slots, which stay unset
/// until [`filter_retirement_work_items`] rewrites the item).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetirementWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub action_kind: Option<&'static str>,
    pub category: &'static str,
    pub setup_reason: Option<String>,
    pub responsible_queue: String,
    pub next_action: Option<String>,
    pub due_at: Option<i64>,
    pub relationships: Vec<&'static str>,
}

/// Byte-exact Rust port of the retained per-row mapping in
/// `retirementWork` (visibility filtering is
/// [`retirement_work_items`]' job, exactly as retained).
pub fn retirement_work_item(
    row: &RetirementWorkRow,
    actor: &RetirementWorkActor,
) -> RetirementWorkItem {
    let assigned = row.assignee_id.is_some();
    RetirementWorkItem {
        id: row.id.clone(),
        kind: RETIREMENT_WORK_TYPE,
        title: format!("{} · {}", row.legal_name, row.title),
        detail: if assigned {
            format!("{} clearance", row.clearance_type)
        } else {
            format!("Assign {} owner", row.clearance_type)
        },
        href: format!("/people/clearance/{}", row.case_id),
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if matches!(
            row.status.as_str(),
            "completed" | "not_required" | "cancelled"
        ) {
            "completed"
        } else if row.can_complete(actor) {
            "todo"
        } else {
            "waiting"
        },
        can_act: row.status == "pending" && row.can_complete(actor),
        action_kind: None,
        category: if assigned { "operational" } else { "setup" },
        setup_reason: if assigned {
            None
        } else {
            Some(format!("Assign {} owner", row.clearance_type))
        },
        responsible_queue: row
            .responsibility
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| row.clearance_type.clone()),
        next_action: None,
        due_at: row.due_date.as_deref().and_then(due_at_ms),
        relationships: vec![
            if row.assignee_id.as_deref() == Some(actor.user_id.as_str()) {
                "assigned"
            } else {
                "team"
            },
        ],
    }
}

/// Map scoped rows to the visible work items, applying the retained
/// visibility filter in row order.
pub fn retirement_work_items(
    rows: &[RetirementWorkRow],
    actor: &RetirementWorkActor,
) -> Vec<RetirementWorkItem> {
    rows.iter()
        .filter(|row| row.visible_to(actor))
        .map(|row| retirement_work_item(row, actor))
        .collect()
}

/// One row of the enforced people-work source read
/// (`peopleWorkSourceAccess`): whether the source carries history
/// for the item and whether the current assignment may act on it.
/// Rows the source read does not return are dropped upstream.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetirementSourceFact {
    pub history: bool,
    pub can_act: bool,
}

/// Retained `filterPeopleLifecycleWork` rewrite stage. `None` means
/// enforcement is disabled or shadow (the retained access read
/// returns `null`) and leaves items untouched. Otherwise: items
/// whose id is absent from `visible` or whose fact lacks history
/// drop; granted items keep untouched; every other item is rewritten
/// to not-actable (`canAct=false`, `actionKind="work"`, queue
/// completed-stays-else-waiting, next action
/// `"Review retained People work"`, `assigned`/`approval`
/// relationships removed).
pub fn filter_retirement_work_items(
    items: Vec<RetirementWorkItem>,
    visible: Option<&BTreeMap<String, RetirementSourceFact>>,
) -> Vec<RetirementWorkItem> {
    let Some(visible) = visible else {
        return items;
    };
    items
        .into_iter()
        .filter_map(|mut item| {
            let fact = visible.get(&item.id)?;
            if !fact.history {
                return None;
            }
            if fact.can_act {
                return Some(item);
            }
            item.can_act = false;
            item.action_kind = Some("work");
            if item.queue != "completed" {
                item.queue = "waiting";
            }
            item.next_action = Some("Review retained People work".to_owned());
            item.relationships
                .retain(|value| !matches!(*value, "assigned" | "approval"));
            Some(item)
        })
        .collect()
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

fn map_row(row: sqlx::postgres::PgRow) -> Result<RetirementWorkRow, Error> {
    let mapped = (|| -> Result<RetirementWorkRow, sqlx::Error> {
        Ok(RetirementWorkRow {
            id: row.try_get("id")?,
            case_id: row.try_get("case_id")?,
            title: row.try_get("title")?,
            status: row.try_get("status")?,
            assignee_id: row.try_get("assignee_id")?,
            clearance_type: row.try_get("clearance_type")?,
            updated_at: row.try_get("updated_at")?,
            due_date: row.try_get("due_date")?,
            responsibility: row.try_get("responsibility")?,
            legal_name: row.try_get("legal_name")?,
        })
    })();
    let row = mapped.map_err(Error::from)?;
    row.validate_source().map_err(Error::from)?;
    Ok(row)
}

/// Read the typed retirement-clearance rows in scope for the actor on
/// the caller's connection (the caller owns the Holding transaction;
/// no transaction is opened, locked or committed here).
pub async fn read_retirement_work_rows(
    connection: &mut PgConnection,
    actor: &RetirementWorkActor,
) -> Result<Vec<RetirementWorkRow>, Error> {
    CompanyId::new(actor.company_id.clone()).map_err(Error::from)?;
    UserId::new(actor.user_id.clone()).map_err(Error::from)?;
    if actor.user_id.is_empty() {
        return Err(invalid_actor().into());
    }
    let statement =
        read_statement(RETIREMENT_TASKS_KIND).ok_or_else(|| Error::from(unavailable()))?;
    if statement.bind_count != 5 {
        return Err(unavailable().into());
    }
    let branch = actor.branch_id.as_deref();
    let department = actor.department_id.as_deref();
    let rows = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(&actor.company_id)
        .bind(branch)
        .bind(branch)
        .bind(department)
        .bind(department)
        .fetch_all(&mut *connection)
        .await?;
    let mut work = Vec::with_capacity(rows.len());
    for row in rows {
        work.push(map_row(row)?);
    }
    Ok(work)
}

/// Read the visible retirement work items for the actor on the
/// caller's connection: the scoped rows read plus the retained
/// visibility filter and presentation mapping.
///
/// Binding contract for Work Projection: project the authorized work
/// context onto [`RetirementWorkActor`] (Company/branch/department
/// scope, verified permissions incl. `people.manage` and the kind
/// permissions), call this on the Holding transaction, then apply
/// the enforced purchase filter stage
/// ([`filter_retirement_work_items`]) with the people-work source
/// read resolved on the same connection (enforced mode only;
/// disabled/shadow passes `None`). Beta-skip and the production
/// `people_payroll` module gate are decided by the caller before
/// invoking this port.
pub async fn read_retirement_work_items(
    connection: &mut PgConnection,
    actor: &RetirementWorkActor,
) -> Result<Vec<RetirementWorkItem>, Error> {
    let rows = read_retirement_work_rows(connection, actor).await?;
    Ok(retirement_work_items(&rows, actor))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> RetirementWorkActor {
        RetirementWorkActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn row(status: &str, kind: &str, assignee: Option<&str>) -> RetirementWorkRow {
        RetirementWorkRow {
            id: "task-1".into(),
            case_id: "case-1".into(),
            title: "Collect equipment".into(),
            status: status.into(),
            assignee_id: assignee.map(str::to_owned),
            clearance_type: kind.into(),
            updated_at: 100,
            due_date: Some("2026-11-20".into()),
            responsibility: Some("IT desk".into()),
            legal_name: "Niran Retiree".into(),
        }
    }

    #[test]
    fn base_presentation_matches_retirement_work_exactly() {
        let holder = actor(&["people.manage"]);
        let shown = retirement_work_item(&row("pending", "hr", Some("owner")), &holder);
        assert_eq!(shown.id, "task-1");
        assert_eq!(shown.kind, "people_lifecycle");
        assert_eq!(shown.title, "Niran Retiree · Collect equipment");
        assert_eq!(shown.detail, "hr clearance");
        assert_eq!(shown.href, "/people/clearance/case-1");
        assert_eq!(shown.status, "pending");
        assert_eq!(shown.updated_at, 100);
        assert_eq!(shown.queue, "todo");
        assert!(shown.can_act);
        assert_eq!(shown.action_kind, None);
        assert_eq!(shown.category, "operational");
        assert_eq!(shown.setup_reason, None);
        assert_eq!(shown.responsible_queue, "IT desk");
        assert_eq!(shown.next_action, None);
        // 2026-11-20T00:00:00+07:00 in epoch milliseconds.
        assert_eq!(shown.due_at, Some(1_795_107_600_000));
        assert_eq!(shown.relationships, ["assigned"]);

        let unassigned = retirement_work_item(&row("pending", "finance", None), &holder);
        assert_eq!(unassigned.category, "setup");
        assert_eq!(
            unassigned.setup_reason.as_deref(),
            Some("Assign finance owner")
        );
        assert_eq!(unassigned.detail, "Assign finance owner");
        assert_eq!(unassigned.queue, "waiting");
        assert!(!unassigned.can_act);
        assert_eq!(unassigned.relationships, ["team"]);

        for status in ["completed", "not_required", "cancelled"] {
            let done = retirement_work_item(&row(status, "hr", Some("owner")), &holder);
            assert_eq!(done.queue, "completed", "{status}");
            assert!(!done.can_act, "{status}");
        }
    }

    #[test]
    fn can_complete_scope_and_permission_quirks_match() {
        // Payroll tasks complete only from an unscoped context.
        let payroll = row("pending", "payroll", Some("owner"));
        let scoped = RetirementWorkActor {
            branch_id: Some("branch".into()),
            ..actor(&["payroll.prepare"])
        };
        assert!(!payroll.can_complete(&scoped));
        assert!(!retirement_work_item(&payroll, &scoped).can_act);
        assert_eq!(retirement_work_item(&payroll, &scoped).queue, "waiting");
        let unscoped = actor(&["payroll.prepare"]);
        assert!(payroll.can_complete(&unscoped));
        // Without the kind permission the assignee still sees the row
        // but cannot complete it.
        let no_perm = actor(&[]);
        assert!(payroll.visible_to(&no_perm));
        assert!(!payroll.can_complete(&no_perm));
        // Kinds without a mapped permission need none.
        let handover = row("pending", "handover", Some("owner"));
        assert!(handover.can_complete(&actor(&[])));
        // Directory is company-scoped like payroll/finance.
        let directory = row("pending", "directory", Some("owner"));
        assert!(!directory.can_complete(&scoped));
        let directory_holder = actor(&["iam.directory.manage"]);
        assert!(directory.can_complete(&directory_holder));
        assert_eq!(clearance_permission("hr"), Some("people.manage"));
        assert_eq!(clearance_permission("handover"), None);
        assert_eq!(clearance_permission("unknown"), None);
    }

    #[test]
    fn visibility_filter_matches_the_retained_row_filter() {
        let own = row("pending", "hr", Some("owner"));
        let strangers = row("pending", "hr", Some("stranger"));
        let unassigned = row("pending", "finance", None);
        let rows = vec![own, strangers, unassigned];

        let plain = actor(&[]);
        let items = retirement_work_items(&rows, &plain);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "task-1");

        let manager = actor(&["people.manage"]);
        assert_eq!(retirement_work_items(&rows, &manager).len(), 3);

        let finance = actor(&["finance.write"]);
        let items = retirement_work_items(&rows, &finance);
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|item| item.category == "setup"));
    }

    #[test]
    fn responsible_queue_and_due_date_follow_the_retained_fallbacks() {
        let mut bare = row("pending", "equipment", Some("owner"));
        bare.responsibility = Some(String::new());
        bare.due_date = None;
        let shown = retirement_work_item(&bare, &actor(&[]));
        // Empty responsibility falls back to the kind (JS ||), and a
        // missing due date stays null.
        assert_eq!(shown.responsible_queue, "equipment");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.detail, "equipment clearance");
    }

    #[test]
    fn enforced_filter_stage_matches_filter_people_lifecycle_work() {
        let holder = actor(&["people.manage"]);
        let items = retirement_work_items(
            &[
                row("pending", "hr", Some("owner")),
                row("completed", "hr", Some("owner")),
            ],
            &holder,
        );
        // Disabled/shadow access (null) leaves items untouched.
        assert_eq!(filter_retirement_work_items(items.clone(), None), items);

        let visible: BTreeMap<String, RetirementSourceFact> = [(
            "task-1".to_owned(),
            RetirementSourceFact {
                history: true,
                can_act: false,
            },
        )]
        .into_iter()
        .collect();
        let kept = filter_retirement_work_items(items, Some(&visible));
        assert_eq!(kept.len(), 2);
        // Pending: rewritten not-actable, assigned relationship removed.
        assert!(!kept[0].can_act);
        assert_eq!(kept[0].action_kind, Some("work"));
        assert_eq!(kept[0].queue, "waiting");
        assert_eq!(
            kept[0].next_action.as_deref(),
            Some("Review retained People work")
        );
        assert!(kept[0].relationships.is_empty());
        // Completed: queue stays completed under the rewrite.
        assert_eq!(kept[1].queue, "completed");
        assert!(!kept[1].can_act);

        // Granted rows keep untouched; absent/history-less rows drop.
        let granted: BTreeMap<String, RetirementSourceFact> = [(
            "task-1".to_owned(),
            RetirementSourceFact {
                history: true,
                can_act: true,
            },
        )]
        .into_iter()
        .collect();
        let base = retirement_work_items(&[row("pending", "hr", Some("owner"))], &holder);
        assert_eq!(
            filter_retirement_work_items(base.clone(), Some(&granted)),
            base
        );
        let historyless: BTreeMap<String, RetirementSourceFact> = [(
            "task-1".to_owned(),
            RetirementSourceFact {
                history: false,
                can_act: true,
            },
        )]
        .into_iter()
        .collect();
        assert!(filter_retirement_work_items(base, Some(&historyless)).is_empty());
    }

    #[test]
    fn source_validation_rejects_malformed_rows() {
        assert!(
            row("pending", "hr", Some("owner"))
                .validate_source()
                .is_ok()
        );
        for bad in [
            row("archived", "hr", Some("owner")),
            row("pending", "legal", Some("owner")),
            RetirementWorkRow {
                due_date: Some("2026-02-30".into()),
                ..row("pending", "hr", Some("owner"))
            },
            RetirementWorkRow {
                updated_at: -1,
                ..row("pending", "hr", Some("owner"))
            },
        ] {
            assert_eq!(bad.validate_source(), Err(unavailable()), "{bad:?}");
        }
    }

    #[test]
    fn tasks_plan_is_reused_verbatim_with_five_binds() {
        let statement = read_statement(RETIREMENT_TASKS_KIND).expect("registered tasks plan");
        assert_eq!(statement.kind, RD_RETIREMENT_TASKS);
        assert_eq!(statement.bind_count, 5);
        assert_eq!(statement.sql.matches('?').count(), 5);
        assert!(statement.sql.contains("t.clearance_type IS NOT NULL"));
        assert!(statement.sql.contains("p.legal_name"));
        assert!(!numbered(statement.sql).contains('?'));
        assert_eq!(
            numbered("SELECT ?::text IS NULL OR x=?"),
            "SELECT $1::text IS NULL OR x=$2"
        );
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use super::fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','one','Branch One','company','company','branch','active',1),\
             ('dept','department','two','Dept Two','branch','company','branch','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-1','person-user','company','Niran Retiree','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-1','person-1','company','branch','dept','employee','salaried','active','2000-01-01',NULL,'Worker','THB',1,'fixture',0,0);\
             INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,definition,created_by,updated_at) VALUES \
             ('case-1','company','person-1','eng-1','offboarding','scheduled',1,100,'{}','fixture',1),\
             ('case-2','company','person-1','eng-1','offboarding','draft',1,100,'{}','fixture',1);\
             INSERT INTO people_preparation_tasks(id,company_id,case_id,kind,title,status,assignee_id,version,updated_at,due_date,responsibility,privileged,clearance_type) VALUES \
             ('task-hr','company','case-1','lifecycle','Collect equipment','pending','owner',1,300,'2026-11-20','IT desk',false,'hr'),\
             ('task-payroll','company','case-1','lifecycle','Final payroll','pending','owner',1,200,'2026-11-21','',false,'payroll'),\
             ('task-unassigned','company','case-1','lifecycle','Finance review','pending',NULL,1,100,NULL,'',false,'finance'),\
             ('task-done','company','case-1','lifecycle','Handover notes','completed','owner',1,50,'2026-11-18','Team',false,'handover'),\
             ('task-other','company','case-2','lifecycle','Stranger task','pending','stranger',1,400,'2026-11-22','Team',false,'equipment')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn db_actor(
        branch: Option<&str>,
        department: Option<&str>,
        permissions: &[&str],
    ) -> RetirementWorkActor {
        RetirementWorkActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[tokio::test]
    async fn retirement_work_rows_scope_visibility_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Holding-scope owner with people.manage sees every task in
            // scope; own pending tasks are todo/actionable.
            let holder = db_actor(
                None,
                None,
                &["people.manage", "payroll.prepare", "finance.write"],
            );
            let items = read_retirement_work_items(&mut transaction, &holder)
                .await
                .unwrap();
            let by_id = |id: &str| items.iter().find(|item| item.id == id).unwrap().clone();
            assert_eq!(items.len(), 5);
            let hr = by_id("task-hr");
            assert_eq!(hr.title, "Niran Retiree · Collect equipment");
            assert_eq!(hr.queue, "todo");
            assert!(hr.can_act);
            assert_eq!(hr.relationships, ["assigned"]);
            assert_eq!(hr.due_at, Some(1_795_107_600_000));
            let payroll = by_id("task-payroll");
            assert_eq!(payroll.queue, "todo");
            assert!(payroll.can_act);
            assert_eq!(payroll.responsible_queue, "payroll");
            let unassigned = by_id("task-unassigned");
            assert_eq!(unassigned.category, "setup");
            assert_eq!(
                unassigned.setup_reason.as_deref(),
                Some("Assign finance owner")
            );
            assert_eq!(unassigned.due_at, None);
            assert_eq!(unassigned.queue, "waiting");
            assert!(!unassigned.can_act);
            let done = by_id("task-done");
            assert_eq!(done.queue, "completed");
            assert!(!done.can_act);

            // Branch-scoped owner without people.manage: own tasks
            // stay visible, but payroll completion is company-scoped
            // only, and strangers'/unassigned tasks disappear.
            let branched = db_actor(Some("branch"), None, &["payroll.prepare"]);
            let items = read_retirement_work_items(&mut transaction, &branched)
                .await
                .unwrap();
            let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
            assert!(
                ids.contains(&"task-hr")
                    && ids.contains(&"task-payroll")
                    && ids.contains(&"task-done")
            );
            assert!(!ids.contains(&"task-other") && !ids.contains(&"task-unassigned"));
            let payroll = items.iter().find(|item| item.id == "task-payroll").unwrap();
            assert_eq!(payroll.queue, "waiting");
            assert!(!payroll.can_act);
            let hr = items.iter().find(|item| item.id == "task-hr").unwrap();
            assert_eq!(hr.queue, "waiting");
            assert!(!hr.can_act);

            // A foreign department scope reads nothing.
            let foreign_dept = db_actor(None, Some("dept-other"), &["people.manage"]);
            assert!(
                read_retirement_work_items(&mut transaction, &foreign_dept)
                    .await
                    .unwrap()
                    .is_empty()
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
