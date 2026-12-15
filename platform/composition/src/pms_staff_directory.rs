//! PMS staff directory binding (`PmsStaffDirectory` port).
//!
//! Landing (lead applies, draft only in this lane):
//! - save as `platform/composition/src/pms_staff_directory.rs`
//! - add `pub mod pms_staff_directory;` after `pub mod pms_workspace_facts;`
//!   in `platform/composition/src/lib.rs` (wiring patch Hunk B)
//! - add `PC_PMS_COMMAND_RECIPIENTS` to the identity-access
//!   `control_read_plan` public re-export (wiring patch Hunk A)
//!
//! Real replacement for the `PmsStaffDirectoryImpl` stub in `pms.rs`
//! (unconditional `Ok(Vec::new())`). Mirrors the retained TS read exactly:
//! `pmsWorkspace` (`modules/pms/server/src/application/pms.ts:1203`) calls
//! `readAssignments({ companyId, fact1: now, fact2: now, fact3: branch })`,
//! bound in `adapters/pms.ts:64` to identity-access
//! `pmsIdentityAccessFacts.readAssignments`
//! (`modules/identity-access/server/src/adapters/pms-command-facts.ts:7-15`),
//! which plans `pc_pms_command_recipients`
//! (`[companyId, now, now, branch]`, binds `[text, int, int, text-or-null]`)
//! and executes the byte-pinned `SQL_PMS_COMMAND_RECIPIENTS`
//! (`control_read_plan.rs:1463`, hash `8298570d…`, test pin `:5176`):
//! distinct active assignment holders (`holding` scope, or `branch` scope
//! at the selected branch) named from `hr_people.legal_name`, falling back
//! to `user_id`, `ORDER BY name`.
//!
//! Precompute-cache shape after the night-audit guard /
//! `pms_workspace_facts` precedent: the caller runs
//! [`precompute_staff_directory`] on its authorizer-bound connection
//! BEFORE `PgPmsBoardRead` / `PgPmsWorkspaceRead` borrow that connection
//! (two live `&mut PgConnection` borrows cannot coexist across the owner
//! call), then the owner trait reads are served from cache. Any SQL
//! failure collapses to `PMS_UNAVAILABLE` — the retained TS companion
//! read `await`s identically, so a failed read aborts the GET rather
//! than serving an empty `staff` section. A cache miss (company/branch
//! the caller did not precompute) also fails closed; it is never
//! silently `[]`.

use erpx_identity_access_server::public::control_read_plan::{PC_PMS_COMMAND_RECIPIENTS, plan};
use erpx_pms_server::public::room_board::{PmsBoardFuture, PmsStaff, PmsStaffDirectory};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row as _};
use std::collections::BTreeMap;

/// Same closed shape as the composition `unavailable()` helpers
/// (`pms.rs`, `pms_workspace_facts.rs`).
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_UNAVAILABLE",
        "The PMS workspace is unavailable.",
    )
}

/// Renumber planner `?` placeholders to `$n`, mirroring
/// `legacy_placeholders` in `collaboration_handover_facts.rs`.
fn legacy_placeholders(sql: &str) -> String {
    let mut index = 0usize;
    sql.chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect()
}

fn bind_plan_value<'q>(
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: &'q serde_json::Value,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        serde_json::Value::String(text) => query.bind(text.as_str()),
        serde_json::Value::Number(number) => {
            if let Some(i) = number.as_i64() {
                query.bind(i)
            } else {
                query.bind(number.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::Bool(flag) => query.bind(*flag),
        _ => query.bind(Option::<String>::None),
    }
}

/// Retained `readAssignments` rows (`pc_pms_command_recipients` binds:
/// company, now, now, branch) on the caller's connection. The TS caller
/// passes `fact3 = selected.branch_id ?? actor.branchId ?? ""`; the Rust
/// port maps `None` to `""` so the branch-scope arm matches no rows and
/// only `holding`-scope assignments remain, exactly as TS.
async fn staff_rows(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    now: i64,
) -> Result<Vec<PmsStaff>, BusinessError> {
    let values = vec![
        serde_json::Value::String(company_id.to_owned()),
        serde_json::Value::Number(now.into()),
        serde_json::Value::Number(now.into()),
        serde_json::Value::String(branch_id.unwrap_or_default().to_owned()),
    ];
    let planned = plan(PC_PMS_COMMAND_RECIPIENTS, &values)?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(legacy_placeholders(planned.sql)));
    for value in &planned.values {
        query = bind_plan_value(query, value);
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(PmsStaff {
                id: row.try_get("id").map_err(|_| unavailable())?,
                name: row.try_get("name").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

/// Owned-cache `PmsStaffDirectory`: serves the rows
/// [`precompute_staff_directory`] read, keyed by `(company, branch)`.
/// The owner trait carries no timestamp, so `now` is captured at
/// precompute time (both composition call sites already hold the
/// closure `now`); domain `staff()` still applies the `MAX_STAFF`
/// bound, name/id sort and id dedup on serve.
pub struct PrecomputedPmsStaffDirectory {
    rows: BTreeMap<(String, Option<String>), Vec<PmsStaff>>,
}

impl PrecomputedPmsStaffDirectory {
    /// Directory that fails every lookup closed. For views where the
    /// owner gate never calls `staff()` (no precompute ran).
    pub fn empty() -> Self {
        Self {
            rows: BTreeMap::new(),
        }
    }
}

impl PmsStaffDirectory for PrecomputedPmsStaffDirectory {
    type Error = BusinessError;

    fn staff<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsStaff>, Self::Error> {
        Box::pin(async move {
            self.rows
                .get(&(company_id.to_owned(), branch_id.map(str::to_owned)))
                .cloned()
                .ok_or_else(unavailable)
        })
    }
}

/// Read staff rows for each distinct `(company, branch)` the owner may
/// ask for, on the caller's connection, before the workspace/board
/// repository borrows it. Board route: one branch (the actor branch —
/// the board owner calls `staff()` unconditionally). Workspace route:
/// the selected property branch and/or the actor branch (the owner
/// resolves `selected.branch_id ?? actor.branch_id`); pass an empty
/// slice when the owner staff gate is off so no query runs.
pub async fn precompute_staff_directory(
    connection: &mut PgConnection,
    company_id: &str,
    branches: &[Option<String>],
    now: i64,
) -> Result<PrecomputedPmsStaffDirectory, BusinessError> {
    let mut rows = BTreeMap::new();
    for branch in branches {
        let staff = staff_rows(connection, company_id, branch.as_deref(), now).await?;
        rows.insert((company_id.to_owned(), branch.clone()), staff);
    }
    Ok(PrecomputedPmsStaffDirectory { rows })
}
