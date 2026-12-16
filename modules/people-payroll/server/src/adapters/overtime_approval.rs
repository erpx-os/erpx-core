//! Full-parity owner-local [`OvertimeApprovalPort`] for overtime
//! work rows: retained Workflow `approvalView('overtime', id,
//! actor)` semantics over the shared approval-view core.
//!
//! Census of the retained read (`getOvertime` in
//! `application/overtime.ts` `createOvertimeRead`, over
//! `approvals.ts` `approvalView`):
//!
//! * the row is read first (404 `NOT_FOUND` when absent — the
//!   owner row read, not this port), then **one**
//!   `approvalView('overtime', id, actor)`; permitted actions are
//!   assembled by the work presentation from `canDecide` + row
//!   state (own draft/rejected `save,submit`; own
//!   authorized/returned `save,actuals`; own non-terminal
//!   `withdraw`; deciding `authorize/reject`,
//!   `verify/return`, `approve/return` by pending stage — all
//!   already in `overtime_work::OvertimeWorkRow::permitted_actions`).
//! * **No people-route blocked overwrite**: unlike `getLeave`
//!   (draft/rejected rows overwrite `blockedReason` with
//!   `peopleRequestRoute`), overtime surfaces the route only in
//!   `overtimeSetup`/`previewOvertime` blockers. The approval
//!   fact's blocked reason is the view's alone. There is also no
//!   cancellation branch (leave-only) and no override actions in
//!   `getOvertime` — the override branch lives in
//!   `applyCommand`'s command path, whose `canOverride` the
//!   existing [`OvertimeApprovalFact`] shape cannot surface
//!   (see Documented non-parity).
//!
//! This port delegates to the shared kind-parameterized core
//! [`approval_view_for`] (`super::expense_approval`, the exact
//! port of the generic retained `approvalView`): current
//! instance + steps, expense-only pool revalidation (never run
//! for overtime — the seed is the singleton saved approver,
//! identity-expanded), step-block rules (department-policy /
//! appointed-HR eligibility, self-approval, HR/holding-owner
//! authority), active assignment scope, workflow permission /
//! policy-step decidability, and department override. Actor
//! `role`/`permissions` are projected by the binding exactly as
//! the expense/leave work actors carry them.
//!
//! Documented non-parity (precise, mirroring the siblings):
//!
//! * `initializeLegacyApproval` is a write-side lazy
//!   initialization the retained view performs for blocked,
//!   step-less legacy instances. This read port never writes:
//!   such instances surface with their stored `blocked_reason`.
//! * `canOverride` **is** computed by the shared core
//!   (`can_override_department`); the existing
//!   [`OvertimeApprovalFact`] carries no field for it and
//!   `getOvertime` never consumes it, so the full port drops it
//!   in mapping (surfacing it needs a trait-fact extension —
//!   lead decision). The command-side override path keeps its
//!   composition-bound workflow view until then.
//! * `hasWorkflowPermission` evaluates `workflow.<role>` against
//!   the actor's projected effective permissions, as with every
//!   other owner port here.
//!
//! Binding contract (composition, on the caller's Holding
//! transaction): construct [`PgOvertimeApprovalFull`] and pass it
//! to `read_overtime_work_rows(conn, actor, purchase,
//! &mut PgOvertimeApprovalFull)` in place of the narrow
//! [`PgOvertimeApproval`](super::overtime_work::PgOvertimeApproval).
//! `read_overtime_work_rows_pg` deliberately keeps binding the
//! narrow fallback, exactly as the expense/leave `_pg`
//! conveniences keep theirs. The actor projection gains
//! `role: assignment.role` and
//! `permissions: current.command_iam_metadata().permissions`
//! (the work_probe overtime actor literal—see the slice report).
use crate::adapters::expense_approval::approval_view_for;
use crate::adapters::overtime_work::{
    OvertimeApprovalFact, OvertimeApprovalFuture, OvertimeApprovalPort, OvertimeWorkActor,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Contract version of this port.
pub const CONTRACT_VERSION: &str = "people-payroll.overtime-approval.v1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE",
        "The overtime approval view is unavailable.",
    )
}

/// Full-parity PG overtime approval port. See module docs for
/// provenance and the precise remaining narrowing.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgOvertimeApprovalFull;

impl PgOvertimeApprovalFull {
    pub fn new() -> Self {
        Self
    }
}

impl OvertimeApprovalPort for PgOvertimeApprovalFull {
    fn view<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
        record_id: &'a str,
        actor: &'a OvertimeWorkActor,
    ) -> OvertimeApprovalFuture<'a, OvertimeApprovalFact> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Err(Error::from(unavailable()));
            };
            let view = approval_view_for(
                connection,
                &actor.user_id,
                &actor.assignment_id,
                &actor.role,
                company_id,
                &actor.permissions,
                "overtime",
                record_id,
            )
            .await?;
            Ok(OvertimeApprovalFact {
                can_decide: view.can_decide,
                current_approver_name: view.current_approver_name,
                blocked_reason: view.blocked_reason,
            })
        })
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

    fn actor(user: &str, assignment: &str, permissions: &[&str]) -> OvertimeWorkActor {
        OvertimeWorkActor {
            user_id: user.into(),
            company_id: "company".into(),
            assignment_id: assignment.into(),
            role: "work_role".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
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
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','main-company','Company',NULL,'company',NULL,'active',1),\
             ('branch-1','branch','one','Branch One','company','company','branch-1','active',1),\
             ('branch-2','branch','two','Branch Two','company','company','branch-2','active',1),\
             ('dept','department','dept','Dept','branch-1','company','branch-1','active',1);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('person-claimant','claimant','company','Claimant Person','TH','active',1,'fixture',0,0),\
             ('person-approver','approver','company','Approver Person','TH','active',1,'fixture',0,0),\
             ('person-superior','superior','company','Superior Person','TH','active',1,'fixture',0,0),\
             ('person-hr','hr-user','company','HR Person','TH','active',1,'fixture',0,0);\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','work_role','Overtime work role',false,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','work_role',1,'[\"workflow.people_manager\",\"workflow.hr_admin\",\"workflow.holding_owner\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','approver','local:approver','person-approver','active','local',1),\
             ('company','claimant','local:claimant','person-claimant','active','local',1),\
             ('company','superior','local:superior','person-superior','active','local',1),\
             ('company','hr-user','local:hr-user','person-hr','active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
             ('assignment-approver','approver','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('assignment-approver-branch2','approver','work_role','[]','company','branch-2',0,9007199254740991,1,'branch','branch-2'),\
             ('assignment-claimant','claimant','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('assignment-superior','superior','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL),\
             ('assignment-hr','hr-user','work_role','[]','company','branch-1',0,9007199254740991,1,'holding',NULL);\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('level-1','company','L1','Level 1',60,1,1,0,0,1),\
             ('level-2','company','L2','Level 2',50,1,1,0,0,2),\
             ('level-3','company','L3','Level 3',40,1,1,0,0,3);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id) VALUES \
             ('eng-claimant','person-claimant','company','branch-1','dept','employee','salaried','active','2000-01-01',NULL,'person-approver','Worker','THB',1,'fixture',0,0,'level-3'),\
             ('eng-approver','person-approver','company','branch-1','dept','employee','salaried','active','2000-01-01',NULL,'person-superior','Worker','THB',1,'fixture',0,0,'level-3'),\
             ('eng-superior','person-superior','company','branch-1','dept','employee','salaried','active','2000-01-01',NULL,NULL,'Worker','THB',1,'fixture',0,0,'level-1'),\
             ('eng-hr','person-hr','company','branch-1','dept','employee','salaried','active','2000-01-01',NULL,'person-superior','Worker','THB',1,'fixture',0,0,'level-2');\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','hr','company','person-hr',1),\
             ('company','ceo','company','person-superior',1) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
             ('ot-draft','company','eng-claimant','person-claimant','branch-1','dept','claimant','advance','draft','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1),\
             ('ot-authorize','company','eng-claimant','person-claimant','branch-1','dept','claimant','advance','pending_authorization','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1),\
             ('ot-self','company','eng-claimant','person-claimant','branch-1','dept','claimant','advance','pending_authorization','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1),\
             ('ot-hr','company','eng-claimant','person-claimant','branch-1','dept','claimant','retrospective','pending_hr','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1),\
             ('ot-blocked','company','eng-claimant','person-claimant','branch-1','dept','claimant','advance','pending_authorization','UTC','2026-02-01T09:00','2026-02-01T11:00',1000,2000,0,120,'Reason',1,1,1);\
             INSERT INTO approval_instances(id,company_id,branch_id,department_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,blocked_reason,version,created_at,updated_at) VALUES \
             ('inst-authorize','company','branch-1','dept','overtime','ot-authorize','start',1,'claimant','hr-user','pending',0,NULL,1,1,1),\
             ('inst-self','company','branch-1','dept','overtime','ot-self','start',1,'claimant','approver','pending',0,NULL,1,1,1),\
             ('inst-hr','company','branch-1','dept','overtime','ot-hr','request',1,'claimant','approver','pending',1,NULL,1,1,1),\
             ('inst-blocked','company','branch-1','dept','overtime','ot-blocked','start',1,'claimant',NULL,'blocked',0,'Route broken',1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,approver_pool_json,required_role,stage,route_snapshot_json) VALUES \
             ('step-auth0','inst-authorize',0,'approver','department','pending',NULL,NULL,'department_approval','{}'),\
             ('step-auth1','inst-authorize',1,'hr-user','hr_admin','pending',NULL,NULL,'hr_approval','{\"appointedPersonId\":\"person-hr\"}'),\
             ('step-self0','inst-self',0,'approver','department','pending',NULL,NULL,'department_approval','{}'),\
             ('step-hr0','inst-hr',0,'approver','department','approved',NULL,NULL,'department_approval','{}'),\
             ('step-hr1','inst-hr',1,'hr-user','hr_admin','pending',NULL,NULL,'hr_approval','{\"appointedPersonId\":\"person-hr\"}'),\
             ('step-blocked0','inst-blocked',0,'approver','department','pending',NULL,NULL,'department_approval','{}')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn connectionless_full_port_fails_loud() {
        let mut port = PgOvertimeApprovalFull::new();
        let granted = actor(
            "approver",
            "assignment-approver",
            &["workflow.people_manager"],
        );
        let error = port
            .view(None, "company", "ot-authorize", &granted)
            .await
            .unwrap_err();
        match error {
            Error::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "PEOPLE_OVERTIME_APPROVAL_PORT_UNAVAILABLE");
            }
            Error::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[tokio::test]
    async fn full_overtime_view_draft_blocked_decide_denials_self_and_hr_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut port = PgOvertimeApprovalFull::new();
            let granted = actor(
                "approver",
                "assignment-approver",
                &["workflow.people_manager"],
            );

            // Own draft with no instance: empty fact (no route
            // blocked overwrite exists for overtime).
            let draft = port
                .view(Some(&mut transaction), "company", "ot-draft", &granted)
                .await
                .unwrap();
            assert_eq!(draft, OvertimeApprovalFact::NONE);

            // Stored blocked reason surfaces verbatim, undecidable.
            let blocked = port
                .view(Some(&mut transaction), "company", "ot-blocked", &granted)
                .await
                .unwrap();
            assert!(!blocked.can_decide);
            assert_eq!(blocked.blocked_reason.as_deref(), Some("Route broken"));
            assert_eq!(blocked.current_approver_name, None);

            // Decidable pending authorization: named department
            // step, workflow.people_manager held, holding scope.
            let decided = port
                .view(Some(&mut transaction), "company", "ot-authorize", &granted)
                .await
                .unwrap();
            assert!(
                decided.can_decide,
                "decidable step must decide: {decided:?}"
            );
            assert_eq!(decided.blocked_reason, None);
            assert_eq!(
                decided.current_approver_name.as_deref(),
                Some("Approver Person")
            );

            // Permission denial: same assignment, no permission.
            let ungranted = actor("approver", "assignment-approver", &[]);
            let denied = port
                .view(
                    Some(&mut transaction),
                    "company",
                    "ot-authorize",
                    &ungranted,
                )
                .await
                .unwrap();
            assert!(!denied.can_decide);
            assert_eq!(denied.blocked_reason, None);

            // Scope denial: branch-2 assignment vs branch-1 instance.
            let scoped_out = actor(
                "approver",
                "assignment-approver-branch2",
                &["workflow.people_manager"],
            );
            let scoped = port
                .view(
                    Some(&mut transaction),
                    "company",
                    "ot-authorize",
                    &scoped_out,
                )
                .await
                .unwrap();
            assert!(!scoped.can_decide);

            // Self-approval: assignee is the step approver.
            let self_row = port
                .view(Some(&mut transaction), "company", "ot-self", &granted)
                .await
                .unwrap();
            assert!(!self_row.can_decide);
            assert_eq!(
                self_row.blocked_reason.as_deref(),
                Some("This approval would be a self-approval.")
            );

            // Appointed HR policy step: decidable without the
            // workflow permission (policy step), HR seat eligible.
            let hr_actor = actor("hr-user", "assignment-hr", &[]);
            let hr = port
                .view(Some(&mut transaction), "company", "ot-hr", &hr_actor)
                .await
                .unwrap();
            assert!(hr.can_decide, "policy HR step must decide: {hr:?}");
            assert_eq!(hr.current_approver_name.as_deref(), Some("HR Person"));

            // Override: the shared core computes can_override for
            // the superior (level 1 over the level-3 approver,
            // appointed CEO seat) even though the fact mapping
            // drops it (existing trait shape; see module docs).
            let superior = actor("superior", "assignment-superior", &[]);
            let view = approval_view_for(
                &mut transaction,
                &superior.user_id,
                &superior.assignment_id,
                &superior.role,
                "company",
                &superior.permissions,
                "overtime",
                "ot-authorize",
            )
            .await
            .unwrap();
            assert!(view.can_override, "superior must override: {view:?}");
            assert!(!view.can_decide);

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
