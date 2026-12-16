//! Support-side PostgreSQL facts for the Files `support_ticket`
//! attachment authority (`erpx_files_server` domain
//! `support_ticket_policy` + application `SupportTicketFactsPort`).
//!
//! Composition binds [`PgSupportTicketFilesFacts`] 1:1 onto that
//! port: the actor/facts shapes below mirror the Files port fields
//! exactly (the files actor plus the work-context `assignment_id` /
//! `role` the retained ticket read binds), and composition copies
//! fields across unchanged. This crate deliberately has no
//! files/records dependency; the linked-source visibility rule is
//! the one injected seam (see
//! [`SupportTicketSourceVisibilityPort`]).
//!
//! Provenance (retained TS `getSupportTicket` +
//! `createSupportEvidenceGuard` composition order):
//!
//! * ticket read: registered plan `SUPPORT_RD_TICKET_BY_ID`
//!   executed verbatim via `read_statement`, binds
//!   `[id, company, branch, branch, department, department,
//!   assignment, user, role]` — the retained visibility predicate
//!   (selected scope + assignment read rule) stays in that SQL.
//!   `owner_eligible` is the plan's computed counter
//!   (`> 0` projection, as retained).
//! * source visibility: absent/empty `source_record_json` reads
//!   visible exactly as the TS shortcut; a present typed link is
//!   delegated to the injected visibility port, whose composition
//!   implementation replays Records `visibleSourceRecord`
//!   (`prepare_source` success visible, BusinessRule 403/404
//!   invisible, anything else propagated). Malformed stored JSON
//!   fails closed here (`SUPPORT_READ_LIMIT`), where TS throws
//!   its parse error — same fail-closed direction, documented.
//! * eligibility: registered plan
//!   `SUPPORT_RD_EVIDENCE_ELIGIBILITY`, binds `[id, user]`.
//! * guard: `GD_EVIDENCE_MANAGER` / `GD_EVIDENCE_OWNER` condition
//!   from `guard_statement`, executed as the assertion INSERT
//!   `INSERT INTO command_assertions(command_id,step,ok)
//!   VALUES($1,$2,CASE WHEN ({condition}) THEN 1 ELSE 0 END)` with
//!   step `support-evidence` and binds
//!   `[key, step, id, company, version, branch, branch,
//!   department, department, user]`; a false condition trips
//!   `CHECK (ok = 1)` and fails the caller's unit, exactly as the
//!   retained descriptors did.
//!
//! The retained purchase gate (`requirePurchase("support.tickets")`
//! inside TS `getSupportTicket`) is NOT re-decided here: it stays
//! composition's read-runtime duty before `read_ticket`, exactly
//! as the Files port contract documents. Nothing here opens or
//! commits a transaction.
use crate::adapters::native_support_read_sql::{
    GD_EVIDENCE_MANAGER, GD_EVIDENCE_OWNER, RD_EVIDENCE_ELIGIBILITY, RD_TICKET_BY_ID,
    guard_statement, read_statement,
};
use crate::adapters::support_ticket_read::{SupportSourceReference, parse_source_link};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{AssertSqlSafe, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn limited() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_READ_LIMIT",
        "The Support read exceeds this bounded response.",
    )
    .into()
}

/// Convert a registered plan's `?` markers to Postgres `$n` binds
/// starting after `offset` already-bound leading parameters (the
/// guard INSERT binds key/step first). Registered statements here
/// contain no literal `?` beyond their markers.
fn positional(sql: &str, offset: usize) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", offset + index + 1));
            out.push_str(chunk);
        }
    }
    out
}

/// Actor facts the ticket read/guard bind, mirroring the Files
/// port actor plus the selected assignment identity the retained
/// `SUPPORT_RD_TICKET_BY_ID` / guard binds require. Composition
/// projects its authorized work context onto these fields 1:1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketFilesActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
}

/// Ticket facts projected field-identically onto the Files port's
/// `SupportTicketFacts` (`owner_eligible` already the `> 0`
/// projection; `source_visible` per the module docs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportTicketFilesFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub owner_id: Option<String>,
    pub owner_eligible: bool,
    pub source_kind: String,
    pub status: String,
    pub source_visible: bool,
}

/// Linked-source visibility seam (TS `visibleSourceRecord`).
/// Composition binds the Records owner read here: prepare-source
/// success is visible, a 403/404 business refusal is invisible,
/// and any other error propagates unchanged.
pub trait SupportTicketSourceVisibilityPort: Sync {
    fn source_visible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketFilesActor,
        source: &'a SupportSourceReference,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

impl<V: SupportTicketSourceVisibilityPort + ?Sized> SupportTicketSourceVisibilityPort for &V {
    fn source_visible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketFilesActor,
        source: &'a SupportSourceReference,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        (**self).source_visible(c, actor, source)
    }
}

/// Support-side PG facts for the Files support-ticket port.
pub struct PgSupportTicketFilesFacts<V> {
    visibility: V,
}

impl<V> PgSupportTicketFilesFacts<V> {
    pub fn new(visibility: V) -> Self {
        Self { visibility }
    }
}

impl<V: SupportTicketSourceVisibilityPort> PgSupportTicketFilesFacts<V> {
    /// Retained `getSupportTicket` ticket read (purchase gate is
    /// composition's, see module docs): `None` when the ticket is
    /// absent in the actor's selected scope.
    pub async fn read_ticket(
        &self,
        c: &mut PgConnection,
        actor: &SupportTicketFilesActor,
        target_id: &str,
    ) -> Result<Option<SupportTicketFilesFacts>, Error> {
        let statement = read_statement(RD_TICKET_BY_ID).ok_or_else(limited)?;
        if statement.bind_count != 9 {
            return Err(limited());
        }
        let row = sqlx::query(AssertSqlSafe(positional(statement.sql, 0)))
            .bind(target_id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(&actor.assignment_id)
            .bind(&actor.user_id)
            .bind(&actor.role)
            .fetch_optional(&mut *c)
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let text = |key: &str| -> Result<String, Error> {
            row.try_get::<String, _>(key).map_err(|_| limited())
        };
        let opt_text = |key: &str| -> Result<Option<String>, Error> {
            row.try_get::<Option<String>, _>(key).map_err(|_| limited())
        };
        let source_record_json = opt_text("source_record_json")?;
        let source_visible = match source_record_json.as_deref() {
            None | Some("") => true,
            Some(raw) => {
                let link = parse_source_link(raw).ok_or_else(limited)?;
                self.visibility
                    .source_visible(c, actor, &link)
                    .await
                    .map_err(Error::from)?
            }
        };
        Ok(Some(SupportTicketFilesFacts {
            company_id: text("company_id")?,
            branch_id: opt_text("branch_id")?,
            department_id: opt_text("department_id")?,
            version: row.try_get::<i64, _>("version").map_err(|_| limited())?,
            owner_id: opt_text("owner_id")?,
            owner_eligible: row
                .try_get::<i32, _>("owner_eligible")
                .map_err(|_| limited())?
                > 0,
            source_kind: text("source_kind")?,
            status: text("status")?,
            source_visible,
        }))
    }

    /// Retained evidence eligibility witness for the requesting
    /// user (`SUPPORT_RD_EVIDENCE_ELIGIBILITY`, binds
    /// `[ticket_id, user_id]`).
    pub async fn evidence_eligible(
        &self,
        c: &mut PgConnection,
        target_id: &str,
        user_id: &str,
    ) -> Result<bool, Error> {
        let statement = read_statement(RD_EVIDENCE_ELIGIBILITY).ok_or_else(limited)?;
        if statement.bind_count != 2 {
            return Err(limited());
        }
        Ok(sqlx::query(AssertSqlSafe(positional(statement.sql, 0)))
            .bind(target_id)
            .bind(user_id)
            .fetch_optional(&mut *c)
            .await?
            .is_some())
    }

    /// Execute the retained evidence guard assertion on the
    /// caller's connection: manager/owner condition by `manager`,
    /// step `support-evidence`, binds `[key, step, id, company,
    /// version, branch, branch, department, department, user]`.
    /// A false condition fails the unit via `CHECK (ok = 1)`.
    pub async fn evidence_guard(
        &self,
        c: &mut PgConnection,
        actor: &SupportTicketFilesActor,
        target_id: &str,
        expected_version: i64,
        key: &str,
        manager: bool,
    ) -> Result<(), Error> {
        let kind = if manager {
            GD_EVIDENCE_MANAGER
        } else {
            GD_EVIDENCE_OWNER
        };
        let guard = guard_statement(kind).ok_or_else(limited)?;
        if guard.bind_count != 8 {
            return Err(limited());
        }
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES($1,$2,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            positional(guard.condition, 2)
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(key)
            .bind("support-evidence")
            .bind(target_id)
            .bind(&actor.company_id)
            .bind(expected_version)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(actor.department_id.as_deref())
            .bind(&actor.user_id)
            .execute(&mut *c)
            .await?;
        Ok(())
    }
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
    use std::sync::Mutex;

    /// Fixed linked-source visibility stub recording the link it
    /// was consulted about (composition binds Records here).
    struct StubVisibility {
        visible: bool,
        seen: Mutex<Vec<(String, String)>>,
    }

    impl SupportTicketSourceVisibilityPort for StubVisibility {
        fn source_visible<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a SupportTicketFilesActor,
            source: &'a SupportSourceReference,
        ) -> PgWorkFuture<'a, bool, BusinessError> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push((source.kind.clone(), source.id.clone()));
                Ok(self.visible)
            })
        }
    }

    fn actor(user: &str, assignment: &str, role: &str, branch: Option<&str>) -> SupportTicketFilesActor {
        SupportTicketFilesActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
            assignment_id: assignment.into(),
            role: role.into(),
        }
    }

    fn owner_actor() -> SupportTicketFilesActor {
        actor("owner-user", "a-owner", "support_agent", Some("branch-1"))
    }

    fn manager_actor() -> SupportTicketFilesActor {
        actor("manager-user", "a-manager", "support_manager", Some("branch-1"))
    }

    #[test]
    fn positional_offset_numbers_after_leading_binds() {
        assert_eq!(
            positional("SELECT 1 WHERE a=? AND b=?", 0),
            "SELECT 1 WHERE a=$1 AND b=$2"
        );
        assert_eq!(
            positional("EXISTS(SELECT 1 FROM t WHERE id=? AND v=?)", 2),
            "EXISTS(SELECT 1 FROM t WHERE id=$3 AND v=$4)"
        );
        assert_eq!(positional("SELECT 1", 2), "SELECT 1");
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
        sqlx::raw_sql(
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-owner','owner-user','company','Owner','TH','active',1,'fixture',0,0),\
             ('person-manager','manager-user','company','Manager','TH','active',1,'fixture',0,0),\
             ('person-outsider','outsider-user','company','Outsider','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('eng-owner','person-owner','company','employee','salaried','active','2020-01-01',NULL,'Support','THB',1,'fixture',0,0),\
             ('eng-manager','person-manager','company','employee','salaried','active','2020-01-01',NULL,'Support','THB',1,'fixture',0,0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','owner-user','local:owner-user','person-owner','active','local',1),\
             ('company','manager-user','local:manager-user','person-manager','active','local',1),\
             ('company','outsider-user','local:outsider-user','person-outsider','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('a-owner','owner-user','support_agent','[\"support\"]','company',0,9007199254740991,1,'holding',NULL),\
             ('a-manager','manager-user','support_manager','[\"support\"]','company',0,9007199254740991,1,'holding',NULL),\
             ('a-outsider','outsider-user','support_agent','[\"support\"]','company',0,9007199254740991,1,'holding',NULL),\
             ('a-owner-branch2','owner-user','support_agent','[\"support\"]','company',0,9007199254740991,1,'branch','branch-2');\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind,source_record_json,resolution) VALUES \
             ('ticket-general','company','branch-1','dept-1','General','Issue','owner-user','2999-01-01','open',3,'owner-user',1,1,'general',NULL,NULL),\
             ('ticket-linked','company','branch-1','dept-1','Linked','Issue','owner-user','2999-01-01','open',2,'owner-user',1,1,'asset','{\"kind\":\"asset\",\"id\":\"asset-1\",\"version\":1}',NULL),\
             ('ticket-resolved','company','branch-1','dept-1','Resolved','Issue','owner-user','2999-01-01','resolved',5,'owner-user',1,1,'general',NULL,'done'),\
             ('ticket-ineligible','company','branch-1','dept-1','Ineligible','Issue','outsider-user','2999-01-01','open',1,'outsider-user',1,1,'general',NULL,NULL)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn files_facts_read_eligibility_and_guard_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let visibility = StubVisibility {
                visible: true,
                seen: Mutex::new(Vec::new()),
            };
            let facts = PgSupportTicketFilesFacts::new(&visibility);

            // Visible general ticket: exact projected facts, no
            // linked-source consultation (no source_record_json).
            let read = facts
                .read_ticket(&mut transaction, &owner_actor(), "ticket-general")
                .await
                .unwrap()
                .expect("general ticket visible to its owner assignment");
            assert_eq!(read.company_id, "company");
            assert_eq!(read.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(read.department_id.as_deref(), Some("dept-1"));
            assert_eq!(read.version, 3);
            assert_eq!(read.owner_id.as_deref(), Some("owner-user"));
            assert!(read.owner_eligible);
            assert_eq!(read.source_kind, "general");
            assert_eq!(read.status, "open");
            assert!(read.source_visible);
            assert!(visibility.seen.lock().unwrap().is_empty());

            // Absent and branch-scope-denied rows read as None.
            assert!(facts
                .read_ticket(&mut transaction, &owner_actor(), "ticket-missing")
                .await
                .unwrap()
                .is_none());
            let scoped = actor("owner-user", "a-owner-branch2", "support_agent", Some("branch-2"));
            assert!(facts
                .read_ticket(&mut transaction, &scoped, "ticket-general")
                .await
                .unwrap()
                .is_none());

            // Ineligible owner counter projects false (outsider has
            // an assignment but no active engagement).
            let ineligible = facts
                .read_ticket(&mut transaction, &manager_actor(), "ticket-ineligible")
                .await
                .unwrap()
                .expect("manager reads the ineligible-owner ticket");
            assert!(!ineligible.owner_eligible);
            assert_eq!(ineligible.owner_id.as_deref(), Some("outsider-user"));

            // Eligibility witness matrix.
            assert!(facts
                .evidence_eligible(&mut transaction, "ticket-general", "owner-user")
                .await
                .unwrap());
            assert!(facts
                .evidence_eligible(&mut transaction, "ticket-general", "manager-user")
                .await
                .unwrap());
            assert!(!facts
                .evidence_eligible(&mut transaction, "ticket-general", "outsider-user")
                .await
                .unwrap());
            assert!(!facts
                .evidence_eligible(&mut transaction, "ticket-missing", "owner-user")
                .await
                .unwrap());

            // Owner guard succeeds and records the assertion row.
            facts
                .evidence_guard(
                    &mut transaction,
                    &owner_actor(),
                    "ticket-general",
                    3,
                    "attachment-policy-ticket-general",
                    false,
                )
                .await
                .unwrap();
            let recorded: Option<i64> = sqlx::query_scalar(
                "SELECT ok FROM command_assertions WHERE command_id='attachment-policy-ticket-general' AND step='support-evidence'",
            )
            .fetch_optional(&mut *transaction)
            .await
            .unwrap();
            assert_eq!(recorded, Some(1));

            // Manager guard succeeds on the same ticket.
            facts
                .evidence_guard(
                    &mut transaction,
                    &manager_actor(),
                    "ticket-general",
                    3,
                    "attachment-policy-ticket-general-mgr",
                    true,
                )
                .await
                .unwrap();
            transaction.rollback().await.unwrap();

            // Linked ticket: visibility port consulted with the
            // typed asset link; false verdict projects invisible.
            let mut transaction = connection.begin().await.unwrap();
            let linked = facts
                .read_ticket(&mut transaction, &owner_actor(), "ticket-linked")
                .await
                .unwrap()
                .expect("linked ticket visible");
            assert!(linked.source_visible);
            assert_eq!(linked.source_kind, "asset");
            assert_eq!(
                visibility.seen.lock().unwrap().clone(),
                vec![("asset".to_owned(), "asset-1".to_owned())]
            );
            transaction.rollback().await.unwrap();

            let hidden_visibility = StubVisibility {
                visible: false,
                seen: Mutex::new(Vec::new()),
            };
            let hidden = PgSupportTicketFilesFacts::new(&hidden_visibility);
            let mut transaction = connection.begin().await.unwrap();
            let linked = hidden
                .read_ticket(&mut transaction, &owner_actor(), "ticket-linked")
                .await
                .unwrap()
                .expect("linked ticket row still reads");
            assert!(!linked.source_visible);
            transaction.rollback().await.unwrap();

            // Deny paths each fail their unit via CHECK (ok = 1):
            // wrong version, outsider owner-guard, resolved status.
            for (label, actor, ticket, version, manager) in [
                ("wrong-version", owner_actor(), "ticket-general", 99_i64, false),
                (
                    "outsider",
                    actor("outsider-user", "a-outsider", "support_agent", Some("branch-1")),
                    "ticket-general",
                    3,
                    false,
                ),
                ("resolved", manager_actor(), "ticket-resolved", 5, true),
            ] {
                let mut transaction = connection.begin().await.unwrap();
                let denied = facts
                    .evidence_guard(
                        &mut transaction,
                        &actor,
                        ticket,
                        version,
                        &format!("attachment-policy-{label}"),
                        manager,
                    )
                    .await;
                assert!(denied.is_err(), "{label} guard must fail the unit");
                transaction.rollback().await.unwrap();
            }
        })
        .await;
    }
}
