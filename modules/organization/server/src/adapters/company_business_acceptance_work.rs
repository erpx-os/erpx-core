//! Native Organization Company-business-acceptance work-rows port for
//! Work Projection F4.
//!
//! Owner-local Rust port of the retained TypeScript
//! `companyBusinessAcceptanceWork` read
//! (`application/company-business-acceptance.ts` over the
//! `acceptance_read_current` repository read, reached through
//! `adapters/company-business-acceptance.ts`):
//!
//! 1. deny-to-empty owner gates, in retained order and before any SQL:
//!    a beta actor, a branch- or department-scoped actor, a non-Holding
//!    scope, or an actor without `organization.manage` returns no rows;
//! 2. Company authority: the retained `companyAuthority` predicate
//!    (`ORGANIZATION` `organization.manage` on the actor's current
//!    Holding assignment) revalidated on the caller's connection; a
//!    failed predicate returns no rows — exactly the retained `[]`,
//!    never the 403 the single-workspace read raises;
//! 3. the retained current-acceptance read
//!    ([`CURRENT_SQL`]) executes unchanged on the caller's connection,
//!    Company-keyed, so a foreign Company yields no row; a missing row
//!    and the `draft`/`revoked` lifecycle states also return no rows;
//! 4. [`company_business_acceptance_work_item`] is the byte-exact
//!    presentation mapper of the retained work projection (id/type/title/
//!    detail/href/status/updatedAt/queue/canAct/responsibleQueue/
//!    nextAction/relationships). It emits no blocker, due date or action
//!    kind, matching the retained row.
//!
//! Plan reuse (no SQL is retyped here): both statements are the landed
//! `native_acceptance_read` constants — `CURRENT_SQL` is the same
//! Company-keyed SELECT the registry plan `acceptance_read_current`
//! carries (`organization_owner_write.rs`), and `AUTHORITY_SQL` is the
//! same assignment predicate the native acceptance read bundles. Only
//! the row mapping and the presentation live here.
//!
//! Beta-skip and the production `organization` module gate are Work
//! Projection job-construction concerns (`work-items.ts` builds the
//! "Company setup acceptance" job only for non-beta actors behind the
//! `organization` module gate); the retained owner read additionally
//! denied beta actors itself, so this port keeps that owner-side deny
//! too. The binding contract for the lead is documented on
//! [`read_company_business_acceptance_work_rows`].
use crate::adapters::native_acceptance_read::{
    AUTHORITY_SQL, AcceptanceRow, CURRENT_SQL, valid_id,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// The WorkItem `type` the retained mapper stamps on the row.
pub const COMPANY_BUSINESS_ACCEPTANCE_WORK_TYPE: &str = "company_business_acceptance";

/// The typed acceptance row this port returns: the owner-local
/// `company_business_acceptance` record, exactly as the landed native
/// acceptance read projects it.
pub type CompanyBusinessAcceptanceWorkRow = AcceptanceRow;

/// The actor facts the retained owner read reads, projected by the
/// binding from its authorized work context. `person_user_ids` carries
/// the retained `iam.personUserIds` aliases: [`Self::same_person`] is
/// user-id equality or alias membership, exactly the retained
/// `samePerson` helper. `scope_kind` is the retained scope discriminant
/// (`"holding"` is the only admitted value); `beta` is the retained
/// beta flag the owner read denied on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompanyBusinessAcceptanceWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
    pub beta: bool,
    pub has_organization_manage: bool,
    pub person_user_ids: Vec<String>,
}

impl CompanyBusinessAcceptanceWorkActor {
    /// Retained `samePerson(actor, candidate)`.
    pub fn same_person(&self, candidate: &str) -> bool {
        self.user_id == candidate || self.person_user_ids.iter().any(|id| id == candidate)
    }
}

/// The retained queue vocabulary for this row (`todo`/`waiting` only;
/// the retained mapper never emits `completed` here).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompanyBusinessAcceptanceWorkQueue {
    Todo,
    Waiting,
}

impl CompanyBusinessAcceptanceWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
        }
    }
}

/// The exact presentation row of the retained work mapper.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompanyBusinessAcceptanceWorkItem {
    pub id: String,
    pub kind: &'static str,
    pub title: &'static str,
    pub detail: String,
    pub href: &'static str,
    pub status: String,
    pub updated_at: i64,
    pub queue: CompanyBusinessAcceptanceWorkQueue,
    pub can_act: bool,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub relationships: Vec<&'static str>,
}

/// Owner-side deny-to-empty gate, in retained order: beta, branch or
/// department scope, a non-Holding scope, or a missing
/// `organization.manage` permission returned `[]` before Company
/// authority or the acceptance row were read.
fn denied(actor: &CompanyBusinessAcceptanceWorkActor) -> bool {
    actor.beta
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
        || actor.scope_kind != "holding"
        || !actor.has_organization_manage
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_COMPANY_BUSINESS_ACCEPTANCE_WORK_ACTOR_INVALID",
        "Use one bounded Organization Company acceptance work context.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_COMPANY_BUSINESS_ACCEPTANCE_WORK_UNAVAILABLE",
        "The Organization Company acceptance work rows are unavailable.",
    )
}

/// Byte-exact Rust port of the retained work-row mapper. Returns `None`
/// for the lifecycle states the retained read filters to an empty list
/// (`draft`, `revoked`); every other status projects exactly as
/// retained, including the nullish-only `review_reason` fallback and a
/// `rejected` next action that does not depend on the requester.
pub fn company_business_acceptance_work_item(
    row: &CompanyBusinessAcceptanceWorkRow,
    actor: &CompanyBusinessAcceptanceWorkActor,
) -> Option<CompanyBusinessAcceptanceWorkItem> {
    if matches!(row.status.as_str(), "draft" | "revoked") {
        return None;
    }
    let requester = actor.same_person(&row.requested_by);
    let review = row.status == "submitted" && !requester && actor.has_organization_manage;
    let detail = if row.status == "submitted" {
        if review {
            "Review the Company setup evidence and accept or return it.".to_owned()
        } else {
            "Waiting for an independent Company administrator review.".to_owned()
        }
    } else {
        row.review_reason
            .clone()
            .unwrap_or_else(|| "Company setup acceptance is complete.".to_owned())
    };
    let can_act = review || (requester && row.status == "rejected");
    let mut relationships = Vec::new();
    if requester {
        relationships.push("requested");
    }
    if review {
        relationships.push("approval");
    }
    Some(CompanyBusinessAcceptanceWorkItem {
        id: actor.company_id.clone(),
        kind: COMPANY_BUSINESS_ACCEPTANCE_WORK_TYPE,
        title: "Company setup acceptance",
        detail,
        href: "/settings/business-readiness#company-setup-acceptance",
        status: row.status.clone(),
        updated_at: row.updated_at,
        queue: if review || (requester && row.status == "rejected") {
            CompanyBusinessAcceptanceWorkQueue::Todo
        } else {
            CompanyBusinessAcceptanceWorkQueue::Waiting
        },
        can_act,
        responsible_queue: if review {
            "Company administrator"
        } else {
            "Requester"
        },
        next_action: if review {
            "Accept or return Company setup"
        } else if row.status == "rejected" {
            "Correct the Company setup evidence"
        } else {
            "Review the retained acceptance record"
        },
        relationships,
    })
}

fn map_row(row: sqlx::postgres::PgRow) -> Result<CompanyBusinessAcceptanceWorkRow, Error> {
    let err = || Error::from(unavailable());
    Ok(CompanyBusinessAcceptanceWorkRow {
        company_id: row.try_get("company_id").map_err(|_| err())?,
        status: row.try_get("status").map_err(|_| err())?,
        version: row.try_get("version").map_err(|_| err())?,
        requested_by: row.try_get("requested_by").map_err(|_| err())?,
        reviewed_by: row.try_get("reviewed_by").map_err(|_| err())?,
        requested_at: row.try_get("requested_at").map_err(|_| err())?,
        reviewed_at: row.try_get("reviewed_at").map_err(|_| err())?,
        reason: row.try_get("reason").map_err(|_| err())?,
        review_reason: row.try_get("review_reason").map_err(|_| err())?,
        updated_at: row.try_get("updated_at").map_err(|_| err())?,
    })
}

/// Read the typed Company-business-acceptance work rows for one actor
/// on the caller's connection (the caller owns the Holding transaction;
/// no transaction is opened, locked or committed here). At most one row
/// is returned: the Company's current acceptance record.
///
/// Binding contract for Work Projection: project the authorized work
/// context onto [`CompanyBusinessAcceptanceWorkActor`] (`user_id`,
/// `company_id` from the selected workspace, `assignment_id` from the
/// current assignment, `branch_id`/`department_id`/`scope_kind` from
/// the selected scope, `beta`, `has_organization_manage` from the
/// verified permissions, `person_user_ids` from the retained
/// `iam.personUserIds` aliases) and pass the snapshot time as `now`
/// (epoch milliseconds, bound to the Company-authority assignment
/// validity window exactly as the retained `policyNow` was). A denied
/// actor (beta, branch/department scope, non-Holding scope, missing
/// `organization.manage`, failed Company authority, or a missing/
/// `draft`/`revoked` acceptance row) returns an empty vec, never an
/// error; a failed owner read returns `Unavailable`/persistence so the
/// snapshot degrades this source by its label. Beta/module
/// applicability is decided by the caller before invoking this port
/// (and re-denied owner-side for beta actors). Map each returned row
/// through [`company_business_acceptance_work_item`].
pub async fn read_company_business_acceptance_work_rows(
    connection: &mut PgConnection,
    actor: &CompanyBusinessAcceptanceWorkActor,
    now: i64,
) -> Result<Vec<CompanyBusinessAcceptanceWorkRow>, Error> {
    if denied(actor) {
        return Ok(Vec::new());
    }
    if !valid_id(&actor.company_id)
        || !valid_id(&actor.user_id)
        || !valid_id(&actor.assignment_id)
        || actor.person_user_ids.iter().any(|person| !valid_id(person))
    {
        return Err(invalid_actor().into());
    }
    let authority = sqlx::query_scalar::<_, i32>(AUTHORITY_SQL)
        .bind(actor.assignment_id.as_str())
        .bind(actor.company_id.as_str())
        .bind("organization.manage")
        .bind(now)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    if authority.is_none() {
        return Ok(Vec::new());
    }
    let row = sqlx::query(CURRENT_SQL)
        .bind(actor.company_id.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => {
            let row = map_row(row)?;
            if matches!(row.status.as_str(), "draft" | "revoked") {
                Ok(Vec::new())
            } else {
                Ok(vec![row])
            }
        }
        None => Ok(Vec::new()),
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;

    fn actor() -> CompanyBusinessAcceptanceWorkActor {
        CompanyBusinessAcceptanceWorkActor {
            user_id: "reviewer".into(),
            company_id: "company".into(),
            assignment_id: "assignment-reviewer".into(),
            branch_id: None,
            department_id: None,
            scope_kind: "holding".into(),
            beta: false,
            has_organization_manage: true,
            person_user_ids: Vec::new(),
        }
    }

    fn row(status: &str) -> CompanyBusinessAcceptanceWorkRow {
        CompanyBusinessAcceptanceWorkRow {
            company_id: "company".into(),
            status: status.into(),
            version: 2,
            requested_by: "owner".into(),
            reviewed_by: None,
            requested_at: 100,
            reviewed_at: None,
            reason: "Readiness reviewed".into(),
            review_reason: None,
            updated_at: 100,
        }
    }

    #[test]
    fn presentation_is_exact_for_an_independent_reviewer() {
        let item = company_business_acceptance_work_item(&row("submitted"), &actor()).unwrap();
        assert_eq!(item.id, "company");
        assert_eq!(item.kind, "company_business_acceptance");
        assert_eq!(item.title, "Company setup acceptance");
        assert_eq!(
            item.detail,
            "Review the Company setup evidence and accept or return it."
        );
        assert_eq!(
            item.href,
            "/settings/business-readiness#company-setup-acceptance"
        );
        assert_eq!(item.status, "submitted");
        assert_eq!(item.updated_at, 100);
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Company administrator");
        assert_eq!(item.next_action, "Accept or return Company setup");
        assert_eq!(item.relationships, ["approval"]);
    }

    #[test]
    fn presentation_keeps_the_requester_waiting_on_their_own_submission() {
        let mut requester = actor();
        requester.user_id = "owner".into();
        let item = company_business_acceptance_work_item(&row("submitted"), &requester).unwrap();
        assert_eq!(
            item.detail,
            "Waiting for an independent Company administrator review."
        );
        assert_eq!(item.queue.as_str(), "waiting");
        assert!(!item.can_act);
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.next_action, "Review the retained acceptance record");
        assert_eq!(item.relationships, ["requested"]);

        // Alias membership is the retained same-person rule.
        let mut aliased = actor();
        aliased.person_user_ids = vec!["owner".into()];
        let item = company_business_acceptance_work_item(&row("submitted"), &aliased).unwrap();
        assert_eq!(item.queue.as_str(), "waiting");
        assert_eq!(item.relationships, ["requested"]);
    }

    #[test]
    fn presentation_projects_correction_only_for_the_rejected_requester() {
        let mut rejected = row("rejected");
        rejected.review_reason = Some("Fix the evidence".into());

        let mut requester = actor();
        requester.user_id = "owner".into();
        let item = company_business_acceptance_work_item(&rejected, &requester).unwrap();
        assert_eq!(item.detail, "Fix the evidence");
        assert_eq!(item.queue.as_str(), "todo");
        assert!(item.can_act);
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.next_action, "Correct the Company setup evidence");
        assert_eq!(item.relationships, ["requested"]);

        // A non-requester still sees the retained next action, but
        // waits with no relationship and cannot act.
        let item = company_business_acceptance_work_item(&rejected, &actor()).unwrap();
        assert_eq!(item.detail, "Fix the evidence");
        assert_eq!(item.queue.as_str(), "waiting");
        assert!(!item.can_act);
        assert_eq!(item.next_action, "Correct the Company setup evidence");
        assert!(item.relationships.is_empty());
    }

    #[test]
    fn presentation_for_accepted_rows_uses_the_nullish_review_reason_fallback() {
        let mut requester = actor();
        requester.user_id = "owner".into();
        let item = company_business_acceptance_work_item(&row("accepted"), &requester).unwrap();
        assert_eq!(item.detail, "Company setup acceptance is complete.");
        assert_eq!(item.queue.as_str(), "waiting");
        assert!(!item.can_act);
        assert_eq!(item.responsible_queue, "Requester");
        assert_eq!(item.next_action, "Review the retained acceptance record");
        assert_eq!(item.relationships, ["requested"]);

        let mut reasoned = row("accepted");
        reasoned.review_reason = Some("Reviewed and complete".into());
        let item = company_business_acceptance_work_item(&reasoned, &actor()).unwrap();
        assert_eq!(item.detail, "Reviewed and complete");
        assert!(item.relationships.is_empty());

        // The retained fallback is nullish-only: an empty review reason
        // is kept, not replaced.
        let mut empty = row("accepted");
        empty.review_reason = Some(String::new());
        let item = company_business_acceptance_work_item(&empty, &actor()).unwrap();
        assert_eq!(item.detail, "");
    }

    #[test]
    fn draft_and_revoked_rows_project_no_item() {
        for status in ["draft", "revoked"] {
            assert!(
                company_business_acceptance_work_item(&row(status), &actor()).is_none(),
                "{status}"
            );
        }
    }

    #[test]
    fn deny_to_empty_covers_beta_branch_department_scope_and_permission() {
        assert!(!denied(&actor()));

        let mut beta = actor();
        beta.beta = true;
        assert!(denied(&beta));

        let mut branch = actor();
        branch.branch_id = Some("branch-1".into());
        assert!(denied(&branch));

        let mut department = actor();
        department.department_id = Some("dept-1".into());
        assert!(denied(&department));

        for scope in ["branch", "department", "company", ""] {
            let mut scoped = actor();
            scoped.scope_kind = scope.into();
            assert!(denied(&scoped), "scope {scope}");
        }

        let mut unreadable = actor();
        unreadable.has_organization_manage = false;
        assert!(denied(&unreadable));
    }

    #[test]
    fn statements_reuse_the_landed_acceptance_read_plans() {
        assert_eq!(
            CURRENT_SQL,
            "SELECT * FROM company_business_acceptance WHERE company_id=$1"
        );
        assert!(
            AUTHORITY_SQL
                .trim_start()
                .to_ascii_uppercase()
                .starts_with("SELECT 1 FROM ASSIGNMENTS"),
            "{AUTHORITY_SQL}"
        );
        assert!(AUTHORITY_SQL.contains("$4") && AUTHORITY_SQL.contains("$5"));
        assert_eq!(AUTHORITY_SQL.matches('$').count(), 5);
        assert!(!CURRENT_SQL.contains('?'));
        assert!(!AUTHORITY_SQL.contains('?'));
    }

    // -- DB-gated leased-Postgres coverage -------------------------------

    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 5_000;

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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
             ('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active'),\
             ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','custom_organization','Synthetic organization authority',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','custom_organization',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-owner','owner','company','Owner','TH','active',1,'fixture',0,0),\
             ('person-reviewer','reviewer','company','Reviewer','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','owner','local:owner','person-owner','active','local',1),\
             ('company','reviewer','local:reviewer','person-reviewer','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES \
             ('assignment-owner','owner','custom_organization','[\"people\"]','company',0,9999999999999,1,'holding'),\
             ('assignment-reviewer','reviewer','custom_organization','[\"people\"]','company',0,9999999999999,1,'holding');\
             INSERT INTO company_business_acceptance(company_id,status,version,requested_by,reviewed_by,requested_at,reviewed_at,reason,review_reason,updated_at) VALUES \
             ('company','submitted',2,'owner',NULL,100,NULL,'Readiness reviewed',NULL,100)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn owner_actor() -> CompanyBusinessAcceptanceWorkActor {
        CompanyBusinessAcceptanceWorkActor {
            user_id: "owner".into(),
            assignment_id: "assignment-owner".into(),
            ..actor()
        }
    }

    #[tokio::test]
    async fn acceptance_work_rows_allow_deny_scope_and_lifecycle_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Independent reviewer: the submitted row is actionable
            // `todo` through the approval relationship.
            let rows = read_company_business_acceptance_work_rows(&mut transaction, &actor(), NOW)
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].status, "submitted");
            assert_eq!(rows[0].requested_by, "owner");
            assert_eq!(rows[0].updated_at, 100);
            let item = company_business_acceptance_work_item(&rows[0], &actor()).unwrap();
            assert_eq!(item.queue.as_str(), "todo");
            assert!(item.can_act);
            assert_eq!(item.relationships, ["approval"]);

            // The requester waits on their own submission.
            let rows =
                read_company_business_acceptance_work_rows(&mut transaction, &owner_actor(), NOW)
                    .await
                    .unwrap();
            let item = company_business_acceptance_work_item(&rows[0], &owner_actor()).unwrap();
            assert_eq!(item.queue.as_str(), "waiting");
            assert_eq!(item.relationships, ["requested"]);

            // Company authority: a missing assignment and a foreign
            // Company both deny to empty without an error.
            let mut unknown_assignment = actor();
            unknown_assignment.assignment_id = "assignment-missing".into();
            assert!(
                read_company_business_acceptance_work_rows(
                    &mut transaction,
                    &unknown_assignment,
                    NOW,
                )
                .await
                .unwrap()
                .is_empty()
            );
            let mut foreign = actor();
            foreign.company_id = "foreign".into();
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &foreign, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Owner-side deny-to-empty gates: no error, no rows.
            let mut beta_actor = actor();
            beta_actor.beta = true;
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &beta_actor, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut branch_actor = actor();
            branch_actor.branch_id = Some("branch-1".into());
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &branch_actor, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut department_actor = actor();
            department_actor.department_id = Some("dept-1".into());
            assert!(
                read_company_business_acceptance_work_rows(
                    &mut transaction,
                    &department_actor,
                    NOW,
                )
                .await
                .unwrap()
                .is_empty()
            );
            let mut scoped_actor = actor();
            scoped_actor.scope_kind = "branch".into();
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &scoped_actor, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let mut unreadable = actor();
            unreadable.has_organization_manage = false;
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &unreadable, NOW)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Lifecycle: rejected projects the requester correction,
            // draft/revoked/missing project nothing.
            sqlx::query(
                "UPDATE company_business_acceptance \
                 SET status='rejected',review_reason='Fix the evidence' WHERE company_id='company'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let rows =
                read_company_business_acceptance_work_rows(&mut transaction, &owner_actor(), NOW)
                    .await
                    .unwrap();
            let item = company_business_acceptance_work_item(&rows[0], &owner_actor()).unwrap();
            assert_eq!(item.queue.as_str(), "todo");
            assert!(item.can_act);
            assert_eq!(item.detail, "Fix the evidence");

            for status in ["draft", "revoked"] {
                sqlx::query(
                    "UPDATE company_business_acceptance SET status=$1 WHERE company_id='company'",
                )
                .bind(status)
                .execute(&mut *transaction)
                .await
                .unwrap();
                assert!(
                    read_company_business_acceptance_work_rows(
                        &mut transaction,
                        &owner_actor(),
                        NOW,
                    )
                    .await
                    .unwrap()
                    .is_empty(),
                    "{status}"
                );
            }
            sqlx::query("DELETE FROM company_business_acceptance WHERE company_id='company'")
                .execute(&mut *transaction)
                .await
                .unwrap();
            assert!(
                read_company_business_acceptance_work_rows(&mut transaction, &owner_actor(), NOW,)
                    .await
                    .unwrap()
                    .is_empty()
            );

            // A malformed Company fails closed instead of reaching SQL.
            let mut malformed = actor();
            malformed.company_id = "bad company".into();
            match read_company_business_acceptance_work_rows(&mut transaction, &malformed, NOW)
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::InvalidInput);
                    assert_eq!(
                        error.code,
                        "ORGANIZATION_COMPANY_BUSINESS_ACCEPTANCE_WORK_ACTOR_INVALID"
                    );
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
