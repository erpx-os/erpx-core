//! Native Talent work-queue public-surface tests.
//!
//! The production SQL is executed only by the `PgTalentWork` adapter
//! over the registered `talent_rd_work_applications` plan; this file
//! pins the stable owner port, the 403→empty binding convention and
//! the exact presentation/purchase facts of the retained
//! `talentWorkItems` mapping against a probe reader.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use erpx_talent_server::public::native_talent_read_sql::{RD_WORK_APPLICATIONS, read_statement};
use erpx_talent_server::public::requisition::TalentActor;
use erpx_talent_server::public::talent_work::{
    OWNER_INELIGIBLE_BLOCKER, TALENT_WORK_TYPE, TalentApplicationsPurchase, TalentWorkFuture,
    TalentWorkRead, TalentWorkRow, purchase_visible, talent_work, talent_work_items,
};
use std::sync::Mutex;

const NOW: i64 = 1_800_000_000_000;

fn actor(
    user: &str,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[&str],
) -> TalentActor {
    TalentActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company-1").unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        assignment_id: AssignmentId::new(format!("assignment-{user}")).unwrap(),
        role: Some("people_manager".into()),
        authority_revision: Some(3),
        assignment_version: Some(2),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: NOW + 60_000,
    }
}

fn reviewer(user: &str) -> TalentActor {
    actor(
        user,
        Some("branch-1"),
        None,
        &["records.read", "records.review"],
    )
}

fn row(id: &str, status: &str, owner: &str, eligible: bool, updated_at: i64) -> TalentWorkRow {
    TalentWorkRow {
        id: id.into(),
        candidate_name: "Anong Candidate".into(),
        job_title: "Service specialist".into(),
        status: status.into(),
        owner_id: owner.into(),
        owner_eligible: eligible,
        updated_at,
    }
}

struct Fake {
    result: Result<Vec<TalentWorkRow>, BusinessError>,
    calls: Mutex<usize>,
    scopes: Mutex<Vec<(String, Option<String>, Option<String>)>>,
}

impl Fake {
    fn new(result: Result<Vec<TalentWorkRow>, BusinessError>) -> Self {
        Self {
            result,
            calls: Mutex::new(0),
            scopes: Mutex::new(Vec::new()),
        }
    }
}

impl TalentWorkRead for Fake {
    fn work_rows<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> TalentWorkFuture<'a, Vec<TalentWorkRow>> {
        *self.calls.lock().unwrap() += 1;
        self.scopes.lock().unwrap().push((
            actor.company_id.as_str().to_owned(),
            actor.branch_id.as_ref().map(|v| v.as_str().to_owned()),
            actor.department_id.as_ref().map(|v| v.as_str().to_owned()),
        ));
        let result = std::mem::replace(&mut self.result, Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

#[tokio::test]
async fn allow_returns_owner_and_team_rows_with_exact_presentation() {
    let own = row("app-1", "applied", "recruiter", true, 100);
    let stuck = row("app-2", "interview", "revoked-owner", false, 90);
    let mut fake = Fake::new(Ok(vec![own.clone(), stuck.clone()]));
    let rows = talent_work(&mut fake, &reviewer("recruiter"), NOW)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        fake.scopes.lock().unwrap().as_slice(),
        &[("company-1".into(), Some("branch-1".into()), None)]
    );

    let shown = rows[0].presentation();
    assert_eq!(shown.title, "Talent · Anong Candidate");
    assert_eq!(shown.detail, "Service specialist · applied");
    assert_eq!(shown.status, "applied");
    assert_eq!(shown.due_at, None);
    assert_eq!(shown.next_action, "Schedule interview");
    assert_eq!(shown.blocker, None);
    assert_eq!(shown.href, "/talent/app-1");
    assert_eq!(rows[0].queue("recruiter"), "todo");
    assert!(rows[0].can_act("recruiter"));
    assert_eq!(rows[0].relationship("recruiter"), "assigned");
    assert_eq!(rows[0].updated_at, 100);

    let other = rows[1].presentation();
    assert_eq!(other.next_action, "Record proposal");
    assert_eq!(other.blocker.as_deref(), Some(OWNER_INELIGIBLE_BLOCKER));
    assert_eq!(rows[1].queue("recruiter"), "waiting");
    assert!(!rows[1].can_act("recruiter"));
    assert_eq!(rows[1].relationship("recruiter"), "team");
    // The ineligible owner themself queues todo but cannot act.
    assert_eq!(rows[1].queue("revoked-owner"), "todo");
    assert!(!rows[1].can_act("revoked-owner"));
}

#[tokio::test]
async fn department_scope_propagates_to_owner_read() {
    let mut fake = Fake::new(Ok(vec![row("app-1", "applied", "recruiter", true, 1)]));
    let dept_actor = actor(
        "recruiter",
        None,
        Some("dept-1"),
        &["records.read", "records.review"],
    );
    let rows = talent_work(&mut fake, &dept_actor, NOW).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        fake.scopes.lock().unwrap().as_slice(),
        &[("company-1".into(), None, Some("dept-1".into()))]
    );
}

#[test]
fn consolidated_items_apply_history_gate_and_purchase_overlay() {
    let rows = vec![
        row("app-1", "applied", "recruiter", true, 100),
        row("app-2", "offered", "recruiter", true, 90),
    ];
    let draining = TalentApplicationsPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
    };
    let items = talent_work_items(&rows, "recruiter", Some(&draining));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].kind, TALENT_WORK_TYPE);
    assert_eq!(items[0].kind, "talent_application");
    assert_eq!(items[0].title, "Talent · Anong Candidate");
    assert_eq!(items[0].detail, "Service specialist · applied");
    assert_eq!(items[0].href, "/talent/app-1");
    assert_eq!(items[0].queue, "waiting");
    assert!(!items[0].can_act);
    assert_eq!(items[0].relationships, ["assigned"]);
    assert_eq!(items[1].queue, "todo");
    assert!(items[1].can_act);
    assert_eq!(items[1].next_action, "Complete offer");

    let historyless = TalentApplicationsPurchase {
        history: false,
        ..draining
    };
    assert!(talent_work_items(&rows, "recruiter", Some(&historyless)).is_empty());
    assert_eq!(talent_work_items(&rows, "recruiter", None).len(), 2);
}

#[tokio::test]
async fn deny_is_empty_and_never_reads() {
    let mut fake = Fake::new(Ok(vec![row("app-1", "applied", "recruiter", true, 1)]));
    let claimant = actor("claimant", Some("branch-1"), None, &["records.read"]);
    assert!(
        talent_work(&mut fake, &claimant, NOW)
            .await
            .unwrap()
            .is_empty()
    );
    let no_read = actor("claimant", Some("branch-1"), None, &["records.review"]);
    assert!(
        talent_work(&mut fake, &no_read, NOW)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(*fake.calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn empty_scope_is_empty_not_an_error() {
    let mut fake = Fake::new(Ok(Vec::new()));
    assert!(
        talent_work(&mut fake, &reviewer("recruiter"), NOW)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(*fake.calls.lock().unwrap(), 1);
}

#[tokio::test]
async fn owner_refusals_map_to_empty_other_failures_propagate() {
    let who = reviewer("recruiter");
    for refusal in [
        BusinessError::new(FailureKind::Forbidden, "TALENT_PRIVACY_FORBIDDEN", "denied"),
        BusinessError::new(FailureKind::NotFound, "TALENT_RECORD_NOT_FOUND", "missing"),
    ] {
        let mut fake = Fake::new(Err(refusal));
        assert!(talent_work(&mut fake, &who, NOW).await.unwrap().is_empty());
    }
    let mut fake = Fake::new(Err(BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_WORK_SOURCE_INVALID",
        "unavailable",
    )));
    assert!(talent_work(&mut fake, &who, NOW).await.is_err());
}

#[test]
fn purchase_overlay_keeps_offered_settle_existing_and_hides_without_history() {
    let draining = TalentApplicationsPurchase {
        new_work: false,
        settle_existing: true,
        history: true,
    };
    let applied = row("app-1", "applied", "recruiter", true, 1);
    let offered = row("app-2", "offered", "recruiter", true, 1);
    assert!(!applied.purchase_can_act("recruiter", Some(&draining)));
    assert_eq!(
        applied.purchase_queue("recruiter", Some(&draining)),
        "waiting"
    );
    assert!(offered.purchase_can_act("recruiter", Some(&draining)));
    assert_eq!(offered.purchase_queue("recruiter", Some(&draining)), "todo");
    assert!(!purchase_visible(Some(&TalentApplicationsPurchase {
        history: false,
        ..draining
    })));
    assert!(purchase_visible(None));
    assert_eq!(
        row("app-3", "selected", "recruiter", true, 1).next_action(),
        "Complete offer"
    );
}

#[test]
fn registered_plan_is_the_exact_work_read() {
    let statement = read_statement(RD_WORK_APPLICATIONS).expect("registered work plan");
    assert_eq!(statement.kind, "talent_rd_work_applications");
    assert_eq!(statement.bind_count, 5);
    assert!(
        statement
            .sql
            .starts_with("SELECT a.*,r.job_title,c.legal_name candidate_name")
    );
    assert!(
        statement
            .sql
            .contains("a.status NOT IN ('accepted','rejected','withdrawn')")
    );
    assert!(statement.sql.contains("ORDER BY a.updated_at DESC"));
    assert!(read_statement("talent_rd_work_applications_missing").is_none());
    assert!(read_statement("SELECT * FROM talent_applications").is_none());
}
