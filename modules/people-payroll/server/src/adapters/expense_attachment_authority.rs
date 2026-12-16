//! Owner-local PG authority helpers for expense attachment reads:
//! the parts of the retained `getExpense` chain that the
//! `expense_attachment_read` facade deliberately leaves to
//! composition, landed here so composition binds them 1:1 on its
//! own connection instead of reimplementing predicates.
//!
//! Census (TypeScript oracle):
//! - Visibility (`adapters/expense-read.ts` `visibility()` +
//!   `application/expense-reads.ts` `get`): the row is read through
//!   `people_payroll_rd_expense_visible_row` (17 binds: id, company,
//!   three `iam_same_person` binds, participant probes (user +
//!   assignment), branch/department scope binds, the
//!   `expense.read` flag, the `expense.review.read` assignment
//!   scope binds (assignment, now ×2) and the cancelled-expense
//!   Treasury-duty binds (assignment, user)), then rechecked by
//!   `currentExpenseReader`. Missing/invisible/no-longer-readable
//!   is the single 404 `EXPENSE_NOT_FOUND`.
//! - `iam_same_person(a, b, company)` (PG, `0020_iam.sql`):
//!   `a = b` or both users share a non-null `iam_members.person_id`
//!   in the company. The application-level mirror is
//!   `samePerson(actor, candidate)` in
//!   `@erpx/identity-access-ui/lib/iam`: candidate is a string and
//!   (`actor.userId === candidate` or candidate ∈
//!   `actor.iam.personUserIds`).
//! - Current-reader recheck (`createCurrentExpenseReader` in
//!   `application/expense-projections.ts`): `workflow_version !== 2`
//!   or the actor plainly equals claimant/creator/recorded approver
//!   -> allowed; else audit-reader assignment
//!   (`people_payroll_rd_expense_audit_assignment`, 6 binds:
//!   company, assignment, now ×2, row branch, row department) ->
//!   allowed; else recorded participant
//!   (`people_payroll_rd_expense_participant`, 3 binds: expense id,
//!   company, user; approve/reject decisions) -> allowed; else the
//!   approval view's `can_decide`.
//!
//! The helpers below execute the registered plans verbatim (no SQL
//! is duplicated) on the caller's already-open connection, which
//! must be in a transaction like every People owner read. The
//! `can_decide` step binds the shared full-view core
//! (`approval_view_for` in `expense_approval.rs` — the same core
//! `PgExpenseApprovalFull` executes): current step, no
//! instance/step block (department-policy seat, appointed-HR seat,
//! unavailable approver/assignee, self-approval, HR authority and
//! independence rules), active assignment scope, expense pool
//! revalidation, identity-principal eligibility and the
//! workflow-permission/policy-step term. That supersedes the former
//! narrow `PgExpenseApproval` step read (pending + approver/pool
//! membership + not assignee/requester), whose verdicts differ
//! exactly where revalidation or a step block applies — pinned in
//! the DB tests. `PgExpenseApprovalFull`'s injected flow port is
//! not consulted here (it feeds flow facts, not `can_decide`);
//! composition continues to bind it for decorate consumers. Fresh
//! assignment authority and the purchased-read wrapper stay
//! composition-side too.
use crate::adapters::expense::map_expense_row;
use crate::adapters::expense_approval::approval_view_for;
use crate::adapters::native_read_sql::{
    RD_EXPENSE_AUDIT_ASSIGNMENT, RD_EXPENSE_PARTICIPANT, RD_EXPENSE_VISIBLE_ROW, read_statement,
};
use crate::domain::expense::ExpenseRow;
use crate::domain::workforce::WorkforceCommandActor;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Retained `?` -> `$n` bind renumbering for the registered native
/// read plans, mirroring `expense_work::numbered` (and the copy in
/// `expense_attachment_read`).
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

/// Pure retained `samePerson(actor, candidate)` mirror: the
/// candidate must be a present user id equal to the actor's, or one
/// of the actor's person alias user ids (`actor.iam.personUserIds`
/// in TypeScript; composition supplies the alias set from the
/// retained iam snapshot or [`read_expense_person_aliases`]). A
/// missing candidate is never the same person, matching the
/// TypeScript `typeof userId === "string"` guard (and the PG
/// function's NULL outcome in a WHERE clause).
pub fn expense_same_person(
    actor_user_id: &str,
    candidate: Option<&str>,
    person_user_ids: &[String],
) -> bool {
    candidate.is_some_and(|candidate| {
        candidate == actor_user_id || person_user_ids.iter().any(|alias| alias == candidate)
    })
}

/// Read the actor's person alias user ids in one company: every
/// `iam_members.user_id` sharing the actor's non-null `person_id`
/// (the same join `iam_same_person` performs). Executes the landed
/// PG function indirectly via the members table — no registered
/// plan exists for the alias set, so this is the one statement
/// composed here, mirroring the function body in `0020_iam.sql`:
/// `x.person_id = y.person_id` with `x.user_id` = actor. Returns
/// only the actor's own id when they have no person link (or no
/// member row), which keeps [`expense_same_person`] exact.
pub async fn read_expense_person_aliases(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT y.user_id FROM iam_members x JOIN iam_members y \
         ON y.company_id = x.company_id AND y.person_id = x.person_id \
         WHERE x.company_id = $1 AND x.user_id = $2 AND x.person_id IS NOT NULL \
         ORDER BY y.user_id",
    )
    .bind(company_id)
    .bind(user_id)
    .fetch_all(&mut *connection)
    .await?;
    if rows.is_empty() {
        return Ok(vec![user_id.to_owned()]);
    }
    Ok(rows)
}

/// DB form of the retained alias check: executes the landed PG
/// function `iam_same_person(candidate, user_id, company)` verbatim
/// (NULL candidate -> false, as in a WHERE clause).
pub async fn expense_same_person_pg(
    connection: &mut PgConnection,
    candidate: Option<&str>,
    user_id: &str,
    company_id: &str,
) -> Result<bool, Error> {
    let same = sqlx::query_scalar::<_, Option<bool>>(
        "SELECT COALESCE(iam_same_person($1, $2, $3), false)",
    )
    .bind(candidate)
    .bind(user_id)
    .bind(company_id)
    .fetch_one(&mut *connection)
    .await?;
    Ok(same.unwrap_or(false))
}

/// The `expense.read` visibility bind (TypeScript
/// `canAccountExpenses(actor)` = `hasPermission(actor,
/// "expense.read")`), as the 1/0 integer the visible-row plan
/// binds. Distinct from the facade's broader `is_reader` set.
pub fn expense_can_account(actor: &WorkforceCommandActor) -> bool {
    actor
        .permissions
        .iter()
        .any(|permission| permission == "expense.read")
}

/// Execute the registered visible-row plan verbatim
/// (`people_payroll_rd_expense_visible_row`, 17 binds in the
/// retained order documented in the module header) for one expense
/// id. `None` means missing, foreign-company, or invisible to this
/// actor under *any* clause — same-person (claimant/creator/
/// approver), workflow participant, shared branch/department scope
/// with `expense.read` on a reviewable status, the
/// `expense.review.read` assignment scope on workflow v2, or the
/// cancelled-expense Treasury-duty clause. The current-reader
/// recheck is separate ([`read_expense_current_reader`]), exactly
/// as in `createExpenseReads.get`.
pub async fn read_expense_visible_row(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    id: &str,
    now: TimestampMillis,
) -> Result<Option<ExpenseRow>, Error> {
    let statement = read_statement(RD_EXPENSE_VISIBLE_ROW)
        .expect("expense visible-row plan must be registered");
    let branch = actor.branch_id.as_ref().map(|value| value.as_str());
    let department = actor.department_id.as_ref().map(|value| value.as_str());
    let can_account: i32 = if expense_can_account(actor) { 1 } else { 0 };
    let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.user_id)
        .bind(&actor.assignment_id)
        .bind(branch)
        .bind(branch)
        .bind(department)
        .bind(department)
        .bind(can_account)
        .bind(&actor.assignment_id)
        .bind(now.get())
        .bind(now.get())
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(map_expense_row).transpose().map_err(Error::from)
}

/// Audit-reader probe (retained `auditReader`): the actor's
/// selected assignment is an active `expense.audit.read` assignment
/// in the company whose scope covers the row's Branch/Department
/// (holding scope always covers). Executes
/// `people_payroll_rd_expense_audit_assignment` verbatim (binds:
/// company, assignment, now ×2, row branch, row department).
pub async fn expense_audit_reader(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    row: &ExpenseRow,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let statement = read_statement(RD_EXPENSE_AUDIT_ASSIGNMENT)
        .expect("expense audit-assignment plan must be registered");
    let found = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(actor.company_id.as_str())
        .bind(&actor.assignment_id)
        .bind(now.get())
        .bind(now.get())
        .bind(row.branch_id.as_deref())
        .bind(row.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// Recorded-participant probe (retained `participant`): the actor
/// has an approve/reject `approval_decisions` row on this expense.
/// Executes `people_payroll_rd_expense_participant` verbatim
/// (binds: expense id, company, user id).
pub async fn expense_participant(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    row: &ExpenseRow,
) -> Result<bool, Error> {
    let statement = read_statement(RD_EXPENSE_PARTICIPANT)
        .expect("expense participant plan must be registered");
    let found = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(&row.id)
        .bind(actor.company_id.as_str())
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await?;
    Ok(found.is_some())
}

/// The retained first current-reader shortcut, verbatim (plain
/// identity, *not* same-person aliases, exactly as
/// `createCurrentExpenseReader`): legacy workflow expenses are
/// always recheckable, and workflow v2 rows plainly owned by the
/// actor (claimant, creator or recorded approver) need no further
/// proof.
pub fn expense_current_reader_short_circuit(row: &ExpenseRow, user_id: &str) -> bool {
    row.workflow_version != 2
        || row.claimant_user_id.as_deref() == Some(user_id)
        || row.created_by == user_id
        || row.approved_by.as_deref() == Some(user_id)
}

/// The full retained current-reader recheck
/// (`currentExpenseReader`) on the caller's connection, lazily in
/// oracle order: shortcut -> audit-reader plan -> participant plan
/// -> approval `can_decide` from the shared full-view core
/// (`approval_view_for`, the `PgExpenseApprovalFull` core in
/// `expense_approval.rs`: step blocks, active assignment scope,
/// expense pool revalidation, identity eligibility and the
/// workflow-permission/policy-step term — see module header). The
/// caller combines this with [`read_expense_visible_row`]: row
/// missing OR not current-readable is the single 404
/// `EXPENSE_NOT_FOUND` in `createExpenseReads.get`.
pub async fn read_expense_current_reader(
    connection: &mut PgConnection,
    actor: &WorkforceCommandActor,
    row: &ExpenseRow,
    now: TimestampMillis,
) -> Result<bool, Error> {
    if expense_current_reader_short_circuit(row, &actor.user_id) {
        return Ok(true);
    }
    if expense_audit_reader(connection, actor, row, now).await? {
        return Ok(true);
    }
    if expense_participant(connection, actor, row).await? {
        return Ok(true);
    }
    let view = approval_view_for(
        connection,
        &actor.user_id,
        &actor.assignment_id,
        &actor.role,
        actor.company_id.as_str(),
        &actor.permissions,
        "expense",
        &row.id,
    )
    .await?;
    Ok(view.can_decide)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::expense::ExpenseRow;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, TimestampMillis};
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(user: &str, assignment: &str, permissions: &[&str]) -> WorkforceCommandActor {
        WorkforceCommandActor {
            user_id: user.into(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: assignment.into(),
            role: "employee".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            work_context: "a".repeat(64),
            expires_at: NOW.get() + 100_000,
            beta: true,
        }
    }

    fn row() -> ExpenseRow {
        ExpenseRow {
            id: "expense-1".into(),
            company_id: "company".into(),
            request_kind: "expense".into(),
            payee_party_id: None,
            employee_id: None,
            engagement_id: None,
            branch_id: Some("branch-1".into()),
            department_id: None,
            claimant_user_id: Some("alias-user".into()),
            claimant_name: None,
            legal_name: None,
            expense_date: None,
            merchant: None,
            currency: None,
            amount_minor: None,
            tax_minor: 0,
            category_account_id: None,
            receipt_reference: None,
            business_purpose: String::new(),
            prepared_by: None,
            approved_by: None,
            status: "in_review".into(),
            workflow_version: 2,
            workflow_stage: "department_approval".into(),
            accounting_json: json!({}),
            invoice_id: None,
            journal_id: None,
            rejection_reason: None,
            reversal_journal_id: None,
            cancelled_at: None,
            submitted_at: None,
            posted_at: None,
            reimbursed_at: None,
            version: 3,
            created_by: "alias-user".into(),
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn same_person_mirrors_typescript_guard_and_alias_set() {
        let aliases = vec!["alias-user".to_string(), "main-user".to_string()];
        // Exact identity.
        assert!(expense_same_person("main-user", Some("main-user"), &[]));
        // Alias direction: candidate in the actor's alias set.
        assert!(expense_same_person(
            "main-user",
            Some("alias-user"),
            &aliases
        ));
        // Reverse direction is the caller's set choice, not inferred.
        assert!(!expense_same_person("main-user", Some("alias-user"), &[]));
        // Strangers and missing candidates never match.
        assert!(!expense_same_person(
            "main-user",
            Some("other-user"),
            &aliases
        ));
        assert!(!expense_same_person("main-user", None, &aliases));
        assert!(!expense_same_person("main-user", None, &[]));
    }

    #[test]
    fn current_reader_short_circuit_matches_retained_plain_identity() {
        let record = row();
        // Legacy workflow: always short-circuits.
        let mut legacy = row();
        legacy.workflow_version = 1;
        assert!(expense_current_reader_short_circuit(&legacy, "anyone"));
        // v2 plain claimant/creator/approver matches (no aliases:
        // main-user is the alias of claimant alias-user, and the
        // retained shortcut deliberately does not resolve it).
        assert!(expense_current_reader_short_circuit(&record, "alias-user"));
        assert!(!expense_current_reader_short_circuit(&record, "main-user"));
        assert!(!expense_current_reader_short_circuit(&record, "outsider"));
        let mut approved = row();
        approved.approved_by = Some("approver".into());
        assert!(expense_current_reader_short_circuit(&approved, "approver"));
    }

    #[test]
    fn can_account_binds_only_expense_read() {
        assert!(expense_can_account(&actor(
            "u",
            "a",
            &["expense.prepare", "expense.read"]
        )));
        assert!(!expense_can_account(&actor(
            "u",
            "a",
            &["expense.approve", "expense.pay"]
        )));
    }

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('branch-9','branch','other','Other branch','company','branch-9'),\
             ('dept-1','department','ops','Operations','company','branch-1');\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-alias','alias-user','company','Alias User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-alias','p-alias','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('account-1','chart-1','company','5000','Office expenses','expense',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('company','expense_auditor','Expense Auditor',true,1,'active'),\
             ('company','expense_reviewer','Expense Reviewer',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('company','expense_auditor',1,'[\"expense.audit.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('company','expense_reviewer',1,'[\"expense.review.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id) VALUES \
             ('company','main-user','principal-main','person-1'),\
             ('company','alias-user','principal-alias','person-1'),\
             ('company','other-user','principal-other','person-2');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-main','main-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-out','outsider','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-audit','auditor-user','expense_auditor','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-audit-branch','auditor-branch','expense_auditor','[]','company',NULL,0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
             ('a-audit-branch9','auditor-branch9','expense_auditor','[]','company',NULL,0,9000000000000,NULL,1,'branch','branch-9',NULL,'manual',NULL),\
             ('a-reviewer','reviewer-user','expense_reviewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-reviewer-branch9','reviewer-branch9','expense_reviewer','[]','company',NULL,0,9000000000000,NULL,1,'branch','branch-9',NULL,'manual',NULL),\
             ('a-approver','approver-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-ghost','ghost-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-stale','stale-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hrdec','hr-decider','hr_admin','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-fin','fin-approver-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-approver','approver-user','company','Approver User','TH','active',1,'system',0,0),\
             ('person-hr1','hr-decider','company','Hr Decider','TH','active',1,'system',0,0),\
             ('p-fin','fin-approver-user','company','Fin Approver','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-approver','p-approver','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0),\
             ('e-hrdec','person-hr1','company',NULL,NULL,'employee','salaried','active','2020-01-01',NULL,NULL,'HR','THB',1,'system',0,0),\
             ('e-fin','p-fin','company','branch-1','dept-1','employee','salaried','active','2020-01-01',NULL,NULL,'Finance','THB',1,'system',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('company','finance_approver','Finance Approver',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('company','finance_approver',1,'[\"workflow.finance_approver\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','hr','company','person-hr1',0) \
             ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id, effective_at=EXCLUDED.effective_at;\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,expense_date,merchant,currency,amount_minor,category_account_id,receipt_reference,business_purpose,created_by,prepared_by,status,version,created_at,updated_at,claimant_user_id,branch_id,department_id,workflow_version,workflow_stage,accounting_json) VALUES \
             ('expense-1','company','p-alias','e-alias','2026-02-01','Bookshop','THB',120000,'account-1','RCPT-1','Team reference books','alias-user',NULL,'in_review',3,1,1,'alias-user','branch-1','dept-1',2,'department_approval','{}'),\
             ('expense-3','company',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'Team reference books','owner-3',NULL,'draft',1,1,1,'owner-3',NULL,NULL,1,'draft','{}'),\
             ('expense-P','company','p-alias','e-alias','2026-02-01','Bookshop','THB',120000,'account-1','RCPT-P','Team reference books','owner-p','preparer-p','in_review',4,1,1,'owner-p','branch-1','dept-1',2,'department_approval','{}');\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-1','company','expense','expense-1','request',1,'alias-user',NULL,'pending',0,NULL,1,1,1),\
             ('inst-2','company','expense','expense-2','request',1,'owner-2',NULL,'pending',0,NULL,1,1,1),\
             ('inst-G','company','expense','expense-G','request',1,'owner-g',NULL,'pending',0,NULL,1,1,1),\
             ('inst-P','company','expense','expense-P','request',1,'owner-p',NULL,'pending',0,NULL,1,1,1),\
             ('inst-H','company','expense','expense-H','request',1,'owner-h',NULL,'pending',0,NULL,1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-1','inst-1',0,'someone-else','named','pending',NULL,NULL,NULL,NULL),\
             ('step-2','inst-2',0,'approver-user','named','pending',NULL,NULL,NULL,NULL),\
             ('step-G','inst-G',0,'ghost-user','named','pending',NULL,NULL,NULL,NULL),\
             ('step-P','inst-P',0,'pool-owner-x','named','pending','[\"stale-user\"]','finance_approver',NULL,NULL),\
             ('step-H','inst-H',0,'hr-decider','named','pending',NULL,NULL,'hr_approval','{\"appointedPersonId\":\"person-hr1\"}');\
             INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) VALUES \
             ('dec-1','inst-1','step-1','approve','decider-user','ok',1,'cmd-1',1),\
             ('dec-2','inst-1','step-1','revise','reviser-user','ok',1,'cmd-2',1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn authority_helpers_execute_registered_plans() {
        use sqlx::Connection as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let record = row();
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Same-person: PG function and alias-set read agree.
            assert!(
                expense_same_person_pg(
                    &mut transaction,
                    Some("alias-user"),
                    "main-user",
                    "company",
                )
                .await
                .unwrap()
            );
            assert!(
                !expense_same_person_pg(
                    &mut transaction,
                    Some("other-user"),
                    "main-user",
                    "company",
                )
                .await
                .unwrap()
            );
            assert!(
                !expense_same_person_pg(&mut transaction, None, "main-user", "company",)
                    .await
                    .unwrap()
            );
            let aliases = read_expense_person_aliases(&mut transaction, "company", "main-user")
                .await
                .unwrap();
            assert_eq!(
                aliases,
                vec!["alias-user".to_string(), "main-user".to_string()]
            );
            assert!(expense_same_person(
                "main-user",
                Some("alias-user"),
                &aliases
            ));

            // Visible row: same-person claimant clause (alias-user is
            // main-user's person; main-user plainly matches nobody).
            let main_actor = actor("main-user", "a-main", &[]);
            let visible = read_expense_visible_row(&mut transaction, &main_actor, "expense-1", NOW)
                .await
                .unwrap();
            let visible = visible.expect("alias claimant must be visible");
            assert_eq!(visible.id, "expense-1");
            assert_eq!(visible.claimant_user_id.as_deref(), Some("alias-user"));
            assert_eq!(visible.version, 3);

            // Visible row: expense.review.read assignment scope
            // (holding scope passes; branch-9 scope does not cover
            // the branch-1 expense).
            let reviewer = actor("reviewer-user", "a-reviewer", &[]);
            assert!(
                read_expense_visible_row(&mut transaction, &reviewer, "expense-1", NOW)
                    .await
                    .unwrap()
                    .is_some()
            );
            let reviewer_branch = actor("reviewer-branch9", "a-reviewer-branch9", &[]);
            assert!(
                read_expense_visible_row(&mut transaction, &reviewer_branch, "expense-1", NOW,)
                    .await
                    .unwrap()
                    .is_none()
            );

            // Visible row: outsider and missing id are invisible.
            let outsider = actor("outsider", "a-out", &[]);
            assert!(
                read_expense_visible_row(&mut transaction, &outsider, "expense-1", NOW)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                read_expense_visible_row(&mut transaction, &main_actor, "expense-missing", NOW)
                    .await
                    .unwrap()
                    .is_none()
            );

            // Audit reader: holding and matching-branch scopes pass;
            // branch-9 scope does not cover this branch-1 row.
            let auditor = actor("auditor-user", "a-audit", &[]);
            assert!(
                expense_audit_reader(&mut transaction, &auditor, &record, NOW)
                    .await
                    .unwrap()
            );
            let auditor_branch = actor("auditor-branch", "a-audit-branch", &[]);
            assert!(
                expense_audit_reader(&mut transaction, &auditor_branch, &record, NOW)
                    .await
                    .unwrap()
            );
            let auditor_branch9 = actor("auditor-branch9", "a-audit-branch9", &[]);
            assert!(
                !expense_audit_reader(&mut transaction, &auditor_branch9, &record, NOW)
                    .await
                    .unwrap()
            );

            // Participant: approve/reject decisions count, revise
            // does not.
            let decider = actor("decider-user", "a-out", &[]);
            assert!(
                expense_participant(&mut transaction, &decider, &record)
                    .await
                    .unwrap()
            );
            let reviser = actor("reviser-user", "a-out", &[]);
            assert!(
                !expense_participant(&mut transaction, &reviser, &record)
                    .await
                    .unwrap()
            );

            // Current reader, lazily in oracle order:
            // - legacy v1 row short-circuits for anyone;
            // - alias claimant does NOT short-circuit (plain
            //   identity) and has no audit/participant/approver
            //   proof on expense-1 -> denied;
            // - audit assignment and recorded participant pass;
            // - pending approver passes via can_decide;
            // - outsider is denied on a v2 row.
            let mut legacy = row();
            legacy.id = "expense-3".into();
            legacy.workflow_version = 1;
            assert!(
                read_expense_current_reader(&mut transaction, &outsider, &legacy, NOW)
                    .await
                    .unwrap()
            );
            assert!(
                !read_expense_current_reader(&mut transaction, &main_actor, &record, NOW)
                    .await
                    .unwrap()
            );
            assert!(
                read_expense_current_reader(&mut transaction, &auditor, &record, NOW)
                    .await
                    .unwrap()
            );
            assert!(
                read_expense_current_reader(&mut transaction, &decider, &record, NOW)
                    .await
                    .unwrap()
            );
            let mut second = row();
            second.id = "expense-2".into();
            second.claimant_user_id = Some("owner-2".into());
            second.created_by = "owner-2".into();
            // Full-view can_decide: active assignment (a-approver,
            // role employee == actor role), active staff link, and
            // the workflow.people_manager permission the named step
            // requires (narrow port needed none of these).
            let approver = actor("approver-user", "a-approver", &["workflow.people_manager"]);
            assert!(
                read_expense_current_reader(&mut transaction, &approver, &second, NOW)
                    .await
                    .unwrap()
            );
            assert!(
                !read_expense_current_reader(&mut transaction, &outsider, &second, NOW)
                    .await
                    .unwrap()
            );

            // Full-view pins the narrow port could not express:
            // (a) step-blocked decider — pending named approver with
            // no active staff link is blocked (unavailable step),
            // even with assignment + workflow permission present.
            let mut ghost_row = row();
            ghost_row.id = "expense-G".into();
            ghost_row.claimant_user_id = Some("owner-g".into());
            ghost_row.created_by = "owner-g".into();
            let ghost = actor("ghost-user", "a-ghost", &["workflow.people_manager"]);
            assert!(
                !read_expense_current_reader(&mut transaction, &ghost, &ghost_row, NOW)
                    .await
                    .unwrap()
            );

            // (b) Pool-revalidated decider denied: stale-user is in
            // the stored step pool (narrow in_pool admitted) but is
            // not a revalidated finance_approver role user, so the
            // pool revalidation empties and blocks the step.
            let mut pool_row = row();
            pool_row.id = "expense-P".into();
            pool_row.claimant_user_id = Some("owner-p".into());
            pool_row.created_by = "owner-p".into();
            let stale = actor("stale-user", "a-stale", &["workflow.finance_approver"]);
            assert!(
                !read_expense_current_reader(&mut transaction, &stale, &pool_row, NOW)
                    .await
                    .unwrap()
            );

            // (c) Route-snapshot policy step: hr_approval with an
            // appointed HR seat needs no workflow permission —
            // permissions are empty and the full view still admits
            // the appointed decider.
            let mut hr_row = row();
            hr_row.id = "expense-H".into();
            hr_row.claimant_user_id = Some("owner-h".into());
            hr_row.created_by = "owner-h".into();
            let mut hr_decider = actor("hr-decider", "a-hrdec", &[]);
            hr_decider.role = "hr_admin".into();
            assert!(
                read_expense_current_reader(&mut transaction, &hr_decider, &hr_row, NOW)
                    .await
                    .unwrap()
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
