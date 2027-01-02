//! Native Learning work read.
//!
//! The work queue is a projection of the owner's scoped assignment rows. Those
//! rows come from the same owner SQL as the workspace/detail ports — `ELIGIBLE`,
//! `ASSIGNMENT_COLUMNS` and `map_assignment` live behind
//! [`learning_workspace`](crate::catalogue::application::learning_workspace) — so
//! the work read inherits the current Holding/Company/branch/department scope
//! and the same eligibility witness. Results-history columns are redacted here
//! when the caller has not purchased `learn.results` history; no raw result
//! leaves the owner without that admission. No commit is performed.
use crate::catalogue::postgres::PgLearning;
use crate::catalogue::application::{LearningReadRepository, workspace_value};
use crate::catalogue::domain::{AssignmentRow, LearningActor};
use crate::purchases::purchase_controls::{LearningPurchaseControls, LearningPurchaseHistory};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::PgConnection;

const RESULT_HISTORY_FIELDS: [&str; 4] = [
    "attendance",
    "score_bps",
    "result_evidence",
    "completion_reason",
];

/// Redact result-history columns on owner assignment rows. Independent of the
/// repository so the admission rule is directly unit-testable.
pub fn redact_result_history(rows: Value) -> Value {
    match rows {
        Value::Array(rows) => Value::Array(
            rows.into_iter()
                .map(|mut row| {
                    if let Some(object) = row.as_object_mut() {
                        for field in RESULT_HISTORY_FIELDS {
                            object.insert(field.to_owned(), Value::Null);
                        }
                    }
                    row
                })
                .collect(),
        ),
        other => other,
    }
}

/// Scoped Learning work rows. `include_results` reflects a purchased
/// `learn.results` history; when false, the four result columns are nulled.
pub async fn learning_work<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    now: i64,
    include_results: bool,
) -> Result<Value, R::Error>
where
    R::Error: From<BusinessError>,
{
    // Caller-decided admission (`include_results`): read the unprojected
    // workspace so the root-read purchase gate does not leak into this port.
    let workspace = workspace_value(repository, actor, false, now).await?;
    let assignments = workspace
        .get("assignments")
        .cloned()
        .unwrap_or(Value::Null);
    let assignments = if include_results {
        assignments
    } else {
        redact_result_history(assignments)
    };
    Ok(json!({ "assignments": assignments }))
}

fn due_millis(date: &str) -> i64 {
    let mut parts = date.split('-');
    let year: i64 = parts.next().and_then(|value| value.parse().ok()).unwrap_or(0);
    let month: i64 = parts.next().and_then(|value| value.parse().ok()).unwrap_or(1);
    let day: i64 = parts.next().and_then(|value| value.parse().ok()).unwrap_or(1);
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) * 86_400_000
}

pub fn project_work_items(
    actor: &LearningActor,
    rows: &[AssignmentRow],
    purchases: Option<&LearningPurchaseControls>,
) -> Vec<Value> {
    let review = actor.has("records.review");
    rows.iter()
        .filter(|row| {
            actor.in_scope(
                &row.company_id,
                Some(row.branch_id.as_str()),
                row.department_id.as_deref(),
            )
        })
        .map(|row| {
            let terminal = matches!(row.status.as_str(), "completed" | "waived" | "cancelled");
            let own = row.learner_id == actor.user_id.as_str() && row.learner_eligible;
            let mut can_act = !terminal && (own || review);
            let mut queue = if terminal {
                "completed"
            } else if own || review {
                "todo"
            } else {
                "waiting"
            };
            if let Some(controls) = purchases {
                let settle = |capability: &str| {
                    controls
                        .get(capability)
                        .is_some_and(|control| control.settle_existing)
                };
                can_act = can_act
                    && actor.has("records.write")
                    && settle("learn.assignments")
                    && (row.status != "in_progress"
                        || review
                        || settle("learn.results")
                            && (row.required_for.is_none() || settle("learn.certificates")));
                if queue == "todo" && !can_act {
                    queue = "waiting";
                }
            }
            json!({
                "id": row.id,
                "type": "learning_assignment",
                "title": format!("Learning \u{00B7} {}", row.course_title),
                "detail": format!(
                    "{} \u{00B7} due {}",
                    row.learner_name.as_deref().unwrap_or("null"),
                    row.due_date
                ),
                "href": format!("/learning/{}", row.id),
                "status": row.status,
                "updatedAt": row.updated_at,
                "dueAt": due_millis(&row.due_date),
                "queue": queue,
                "canAct": can_act,
                "responsibleQueue": "Assigned learner",
                "blocker": if row.learner_eligible {
                    Value::Null
                } else {
                    json!("Assigned learner is no longer eligible; People reviewer must waive or cancel")
                },
                "relationships": [if own {
                    "assigned"
                } else if row.created_by == actor.user_id.as_str() {
                    "requested"
                } else {
                    "team"
                }],
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct LearningWorkRows {
    pub rows: Vec<AssignmentRow>,
    pub purchases: Option<LearningPurchaseControls>,
}

impl LearningWorkRows {
    pub fn empty(purchases: Option<LearningPurchaseControls>) -> Self {
        Self {
            rows: Vec::new(),
            purchases,
        }
    }
}

pub async fn learning_work_rows<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    now: i64,
) -> Result<LearningWorkRows, R::Error>
where
    R::Error: From<BusinessError>,
{
    if !actor.has("records.read") || !actor.has_module() {
        return Ok(LearningWorkRows::empty(None));
    }
    let purchases = repository.purchases(actor, now).await?;
    if purchases
        .as_ref()
        .is_some_and(|controls| !controls.history("learn.assignments"))
    {
        return Ok(LearningWorkRows::empty(purchases));
    }
    let rows = repository.assignments(actor, false).await?;
    Ok(LearningWorkRows { rows, purchases })
}

pub async fn read_learning_work_rows_pg(
    connection: &mut PgConnection,
    actor: &LearningActor,
    now: i64,
) -> Result<LearningWorkRows, PgTransactionError<BusinessError>> {
    learning_work_rows(&mut PgLearning::new(connection), actor, now).await
}

pub async fn learning_work_items<R: LearningReadRepository>(
    repository: &mut R,
    actor: &LearningActor,
    now: i64,
) -> Result<Vec<Value>, R::Error>
where
    R::Error: From<BusinessError>,
{
    let work = learning_work_rows(repository, actor, now).await?;
    Ok(project_work_items(actor, &work.rows, work.purchases.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::application::LearningFuture;
    use crate::catalogue::domain::{CourseRow, EventRow, HandoffRow, PersonRow};
    use crate::purchases::purchase_controls::LearningPurchaseControl;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use std::collections::BTreeMap;

    const NOW: i64 = 1_700_000_000_000;

    fn make_actor(permissions: &[&str]) -> LearningActor {
        LearningActor {
            user_id: UserId::new("learner-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-9").unwrap(),
            role: Some("employee".to_owned()),
            authority_revision: Some(1),
            assignment_version: Some(1),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            modules: vec!["learning".to_owned()],
            expires_at: NOW + 60_000,
        }
    }

    fn row(status: &str) -> AssignmentRow {
        AssignmentRow {
            id: "assignment-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: None,
            course_id: "course-1".to_owned(),
            course_version: 1,
            learner_id: "learner-1".to_owned(),
            due_date: "2026-10-10".to_owned(),
            status: status.to_owned(),
            attendance: None,
            score_bps: None,
            result_evidence: None,
            completion_reason: None,
            created_by: "reviewer-1".to_owned(),
            version: 4,
            created_at: 1,
            updated_at: 99,
            course_title: "Safety".to_owned(),
            required_for: Some("safety".to_owned()),
            person_id: Some("person-1".to_owned()),
            learner_name: Some("Learner One".to_owned()),
            learner_eligible: true,
        }
    }

    fn control(settle_existing: bool, history: bool) -> LearningPurchaseControl {
        LearningPurchaseControl {
            new_work: true,
            settle_existing,
            history,
            revision: "rev-1".to_owned(),
        }
    }

    fn controls(
        assignments: (bool, bool),
        results_settle: bool,
        certificates_settle: bool,
    ) -> LearningPurchaseControls {
        BTreeMap::from([
            (
                "learn.assignments".to_owned(),
                control(assignments.0, assignments.1),
            ),
            (
                "learn.results".to_owned(),
                control(results_settle, true),
            ),
            (
                "learn.certificates".to_owned(),
                control(certificates_settle, true),
            ),
        ])
    }

    struct Fixture {
        rows: Vec<AssignmentRow>,
        purchases: Option<LearningPurchaseControls>,
        calls: usize,
    }

    impl LearningReadRepository for Fixture {
        type Error = BusinessError;

        fn courses<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<CourseRow>, Self::Error> {
            Box::pin(async { Ok(vec![]) })
        }

        fn assignments<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _personal: bool,
        ) -> LearningFuture<'a, Vec<AssignmentRow>, Self::Error> {
            Box::pin(async move {
                self.calls += 1;
                Ok(self.rows.clone())
            })
        }

        fn people<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
        ) -> LearningFuture<'a, Vec<PersonRow>, Self::Error> {
            Box::pin(async { Ok(vec![]) })
        }

        fn assignment<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<AssignmentRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn events<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Vec<EventRow>, Self::Error> {
            Box::pin(async { Ok(vec![]) })
        }

        fn handoff<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<HandoffRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn certificate<'a>(
            &'a mut self,
            _id: &'a str,
        ) -> LearningFuture<'a, Option<crate::catalogue::domain::CertificateRow>, Self::Error> {
            Box::pin(async { Ok(None) })
        }

        fn purchases<'a>(
            &'a mut self,
            _actor: &'a LearningActor,
            _now: i64,
        ) -> LearningFuture<'a, Option<LearningPurchaseControls>, Self::Error> {
            Box::pin(async move { Ok(self.purchases.clone()) })
        }
    }

    #[test]
    fn projection_mirrors_ts_work_item_shape() {
        let actor = make_actor(&["records.read"]);
        let items = project_work_items(&actor, &[row("in_progress")], None);
        assert_eq!(
            items,
            vec![json!({
                "id": "assignment-1",
                "type": "learning_assignment",
                "title": "Learning \u{00B7} Safety",
                "detail": "Learner One \u{00B7} due 2026-10-10",
                "href": "/learning/assignment-1",
                "status": "in_progress",
                "updatedAt": 99,
                "dueAt": 1_791_590_400_000_i64,
                "queue": "todo",
                "canAct": true,
                "responsibleQueue": "Assigned learner",
                "blocker": null,
                "relationships": ["assigned"],
            })]
        );
        assert_eq!(due_millis("1970-01-01"), 0);
    }

    #[test]
    fn projection_terminal_ineligible_and_reviewer_branches() {
        let actor = make_actor(&["records.read"]);
        let mut done = row("completed");
        let mut stale = row("assigned");
        stale.id = "assignment-2".to_owned();
        stale.learner_eligible = false;
        stale.created_by = "learner-1".to_owned();
        let items = project_work_items(&actor, &[done.clone(), stale.clone()], None);
        assert_eq!(items[0]["queue"], "completed");
        assert_eq!(items[0]["canAct"], false);
        assert_eq!(
            items[1]["blocker"],
            "Assigned learner is no longer eligible; People reviewer must waive or cancel"
        );
        assert_eq!(items[1]["queue"], "waiting");
        assert_eq!(items[1]["canAct"], false);
        assert_eq!(items[1]["relationships"], json!(["requested"]));
        done.learner_id = "other-1".to_owned();
        let reviewer = make_actor(&["records.read", "records.review"]);
        let items = project_work_items(&reviewer, &[done], None);
        assert_eq!(items[0]["queue"], "completed");
        let mut open = row("assigned");
        open.learner_id = "other-1".to_owned();
        let items = project_work_items(&reviewer, &[open], None);
        assert_eq!(items[0]["queue"], "todo");
        assert_eq!(items[0]["canAct"], true);
        assert_eq!(items[0]["relationships"], json!(["team"]));
    }

    #[test]
    fn projection_excludes_rows_outside_actor_scope() {
        let mut scoped = make_actor(&["records.read"]);
        scoped.branch_id = Some(
            erpx_platform_shared_server::public::RecordId::new("branch-1").unwrap(),
        );
        let mut foreign = row("assigned");
        foreign.company_id = "company-2".to_owned();
        let mut elsewhere = row("assigned");
        elsewhere.id = "assignment-3".to_owned();
        elsewhere.branch_id = "branch-2".to_owned();
        let items = project_work_items(&scoped, &[foreign, elsewhere, row("assigned")], None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "assignment-1");
    }

    #[tokio::test]
    async fn work_items_gate_never_reads_without_access() {
        let mut fixture = Fixture {
            rows: vec![row("assigned")],
            purchases: None,
            calls: 0,
        };
        let denied = make_actor(&["records.write"]);
        assert!(learning_work_items(&mut fixture, &denied, NOW)
            .await
            .unwrap()
            .is_empty());
        let mut unmoduled = make_actor(&["records.read"]);
        unmoduled.modules = vec![];
        assert!(learning_work_items(&mut fixture, &unmoduled, NOW)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(fixture.calls, 0);
    }

    #[tokio::test]
    async fn work_items_package_required_returns_empty_without_read() {
        let mut fixture = Fixture {
            rows: vec![row("assigned")],
            purchases: Some(controls((true, false), true, true)),
            calls: 0,
        };
        let actor = make_actor(&["records.read", "records.write"]);
        assert!(learning_work_items(&mut fixture, &actor, NOW)
            .await
            .unwrap()
            .is_empty());
        assert_eq!(fixture.calls, 0);
    }

    #[tokio::test]
    async fn work_items_purchase_demotes_can_act_and_queue() {
        let actor = make_actor(&["records.read", "records.write"]);
        let mut fixture = Fixture {
            rows: vec![row("in_progress")],
            purchases: Some(controls((false, true), true, true)),
            calls: 0,
        };
        let items = learning_work_items(&mut fixture, &actor, NOW).await.unwrap();
        assert_eq!(items[0]["canAct"], false);
        assert_eq!(items[0]["queue"], "waiting");
        fixture.purchases = Some(controls((true, true), false, true));
        let items = learning_work_items(&mut fixture, &actor, NOW).await.unwrap();
        assert_eq!(items[0]["canAct"], false);
        assert_eq!(items[0]["queue"], "waiting");
        let reviewer = make_actor(&["records.read", "records.write", "records.review"]);
        let items = learning_work_items(&mut fixture, &reviewer, NOW)
            .await
            .unwrap();
        assert_eq!(items[0]["canAct"], true);
        assert_eq!(items[0]["queue"], "todo");
        fixture.purchases = Some(controls((true, true), true, true));
        let items = learning_work_items(&mut fixture, &actor, NOW).await.unwrap();
        assert_eq!(items[0]["canAct"], true);
        assert_eq!(items[0]["queue"], "todo");
        assert_eq!(fixture.calls, 4);
    }

    #[tokio::test]
    async fn work_rows_gate_never_reads_without_access() {
        let mut fixture = Fixture {
            rows: vec![row("assigned")],
            purchases: Some(controls((true, true), true, true)),
            calls: 0,
        };
        let denied = make_actor(&["records.write"]);
        let work = learning_work_rows(&mut fixture, &denied, NOW).await.unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.purchases, None);
        let mut unmoduled = make_actor(&["records.read"]);
        unmoduled.modules = vec![];
        let work = learning_work_rows(&mut fixture, &unmoduled, NOW)
            .await
            .unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.purchases, None);
        assert_eq!(fixture.calls, 0);
    }

    #[tokio::test]
    async fn work_rows_history_gate_keeps_facts_without_read() {
        let purchases = controls((true, false), true, true);
        let mut fixture = Fixture {
            rows: vec![row("assigned")],
            purchases: Some(purchases.clone()),
            calls: 0,
        };
        let actor = make_actor(&["records.read", "records.write"]);
        let work = learning_work_rows(&mut fixture, &actor, NOW).await.unwrap();
        assert!(work.rows.is_empty());
        assert_eq!(work.purchases, Some(purchases));
        assert_eq!(fixture.calls, 0);
    }

    #[tokio::test]
    async fn work_rows_admit_carries_rows_and_purchases() {
        let actor = make_actor(&["records.read", "records.write"]);
        let mut fixture = Fixture {
            rows: vec![row("assigned"), row("completed")],
            purchases: None,
            calls: 0,
        };
        let work = learning_work_rows(&mut fixture, &actor, NOW).await.unwrap();
        assert_eq!(work.rows.len(), 2);
        assert_eq!(work.rows[0].id, "assignment-1");
        assert_eq!(work.purchases, None);
        assert_eq!(fixture.calls, 1);
        let purchases = controls((false, true), false, false);
        fixture.purchases = Some(purchases.clone());
        let work = learning_work_rows(&mut fixture, &actor, NOW).await.unwrap();
        assert_eq!(work.rows.len(), 2);
        assert_eq!(work.purchases, Some(purchases));
        assert_eq!(fixture.calls, 2);
    }
}
