//! Records self-service summary use case.
//!
//! Ports the retained TypeScript application assembly
//! (`application/self-service.ts`): the schedule source reads active-staff
//! facts and, only for roster-required staff, the next published shift; the
//! leave, overtime and work sources are cross-owner reads. Each source
//! settles independently (the retained `Promise.allSettled`): a staff-link
//! business error becomes setup guidance, another business error
//! contributes its message, and the pure domain assembly
//! (`domain::self_service::assemble`) owns the response shaping. Session
//! resolution and every cross-owner source stay composition ports; this
//! layer issues no SQL and reads no HTTP beyond the actor port inputs.

use crate::adapters::self_service_http::{SelfServiceHttpBackend, SelfServiceHttpFuture};
use crate::domain::self_service::{
    LeaveFacts, LeaveOutcome, NextShift, OvertimeFacts, OvertimeOutcome, SelfServiceActor,
    SelfServiceSummary, ShiftOutcome, SourceFailure, WorkFacts, WorkOutcome, assemble,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type SelfServiceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Active-staff facts the schedule source needs (Operations `activeStaff`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Staff {
    pub roster_required: bool,
    pub engagement_id: String,
}

/// Composition-owned session resolution: the current WorkContext actor for
/// one registered Holding target. The retained handler resolved it with
/// `requireWorkContext`; this layer never mints a session or permission.
pub trait ActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> SelfServiceFuture<'a, SelfServiceActor>;
}

/// Operations active-staff read. Fails with code `STAFF_LINK_REQUIRED`
/// when the account has no single active staff profile.
pub trait StaffPort: Send + Sync {
    fn active_staff<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> SelfServiceFuture<'a, Staff>;
}

/// Records-owned next-shift read (people-payroll roster tables behind the
/// owner statement in `adapters::self_service`).
pub trait ShiftPort: Send + Sync {
    fn next_shift<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        now_ms: i64,
    ) -> SelfServiceFuture<'a, Option<NextShift>>;
}

/// People-payroll leave summary read.
pub trait LeavePort: Send + Sync {
    fn leave<'a>(&'a self, actor: &'a SelfServiceActor) -> SelfServiceFuture<'a, LeaveFacts>;
}

/// People-payroll overtime setup read.
pub trait OvertimePort: Send + Sync {
    fn overtime<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> SelfServiceFuture<'a, OvertimeFacts>;
}

/// Work-projection work snapshot read.
pub trait WorkPort: Send + Sync {
    fn work<'a>(&'a self, actor: &'a SelfServiceActor) -> SelfServiceFuture<'a, WorkFacts>;
}

fn classify(error: BusinessError) -> SourceFailure {
    if error.code == "STAFF_LINK_REQUIRED" {
        SourceFailure::StaffLinkRequired
    } else {
        SourceFailure::Business {
            message: error.message.to_owned(),
        }
    }
}

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// The retained summary assembly over composition ports, ready to serve as
/// the [`SelfServiceHttpBackend`] for [`crate::adapters::self_service_http`].
pub struct SelfServiceApplication {
    pub actor: Arc<dyn ActorPort>,
    pub staff: Arc<dyn StaffPort>,
    pub shift: Arc<dyn ShiftPort>,
    pub leave: Arc<dyn LeavePort>,
    pub overtime: Arc<dyn OvertimePort>,
    pub work: Arc<dyn WorkPort>,
    pub clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl SelfServiceApplication {
    pub fn new(
        actor: Arc<dyn ActorPort>,
        staff: Arc<dyn StaffPort>,
        shift: Arc<dyn ShiftPort>,
        leave: Arc<dyn LeavePort>,
        overtime: Arc<dyn OvertimePort>,
        work: Arc<dyn WorkPort>,
    ) -> Self {
        Self {
            actor,
            staff,
            shift,
            leave,
            overtime,
            work,
            clock: Arc::new(system_now_ms),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    /// Settle the four sources for one resolved actor and assemble the
    /// retained payload. Sources settle independently and sequentially;
    /// the retained `Promise.allSettled` carries no ordering side effects
    /// between reads, so isolation and shaping match the TypeScript.
    pub async fn summary_for(
        &self,
        actor: &SelfServiceActor,
    ) -> Result<SelfServiceSummary, BusinessError> {
        let now = (self.clock)();
        let shift = match self
            .staff
            .active_staff(&actor.company_id, &actor.user_id)
            .await
        {
            Ok(staff) if staff.roster_required => {
                match self
                    .shift
                    .next_shift(&actor.company_id, &staff.engagement_id, now)
                    .await
                {
                    Ok(next_shift) => ShiftOutcome::Ready {
                        roster_required: true,
                        next_shift,
                    },
                    Err(error) => ShiftOutcome::Failed(classify(error)),
                }
            }
            Ok(_) => ShiftOutcome::Ready {
                roster_required: false,
                next_shift: None,
            },
            Err(error) => ShiftOutcome::Failed(classify(error)),
        };
        let leave = match self.leave.leave(actor).await {
            Ok(facts) => LeaveOutcome::Ready(facts),
            Err(error) => LeaveOutcome::Failed(classify(error)),
        };
        let overtime = match self.overtime.overtime(actor).await {
            Ok(facts) => OvertimeOutcome::Ready(facts),
            Err(error) => OvertimeOutcome::Failed(classify(error)),
        };
        let work = match self.work.work(actor).await {
            Ok(facts) => WorkOutcome::Ready(facts),
            Err(error) => WorkOutcome::Failed(classify(error)),
        };
        assemble(actor, now, shift, leave, overtime, work)
    }
}

impl SelfServiceHttpBackend for SelfServiceApplication {
    fn summary<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> SelfServiceHttpFuture<'a, SelfServiceSummary> {
        Box::pin(async move {
            let actor = self.actor.resolve(host, holding_slug, headers).await?;
            self.summary_for(&actor).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::self_service::{STAFF_LINK_MESSAGE, WorkItemFacts};
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::{Value, json};
    use std::sync::Mutex;

    fn actor() -> SelfServiceActor {
        SelfServiceActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
        }
    }

    fn staff_link() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        )
    }

    struct ActorFake {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl ActorPort for ActorFake {
        fn resolve<'a>(
            &'a self,
            host: &'a str,
            holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> SelfServiceFuture<'a, SelfServiceActor> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{host}|{holding_slug}"));
                Ok(SelfServiceActor {
                    company_id: "c1".into(),
                    user_id: "u1".into(),
                    assignment_id: "a1".into(),
                })
            })
        }
    }

    struct StaffFake(Result<Staff, BusinessError>);

    impl StaffPort for StaffFake {
        fn active_staff<'a>(
            &'a self,
            _company_id: &'a str,
            _user_id: &'a str,
        ) -> SelfServiceFuture<'a, Staff> {
            match &self.0 {
                Ok(staff) => {
                    let staff = staff.clone();
                    Box::pin(async move { Ok(staff) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct ShiftFake {
        result: Result<Option<NextShift>, BusinessError>,
        calls: Arc<Mutex<Vec<(String, String, i64)>>>,
    }

    impl ShiftPort for ShiftFake {
        fn next_shift<'a>(
            &'a self,
            company_id: &'a str,
            engagement_id: &'a str,
            now_ms: i64,
        ) -> SelfServiceFuture<'a, Option<NextShift>> {
            self.calls.lock().unwrap().push((
                company_id.to_owned(),
                engagement_id.to_owned(),
                now_ms,
            ));
            match &self.result {
                Ok(shift) => {
                    let shift = shift.clone();
                    Box::pin(async move { Ok(shift) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct LeaveFake(Result<LeaveFacts, BusinessError>);

    impl LeavePort for LeaveFake {
        fn leave<'a>(
            &'a self,
            _actor: &'a SelfServiceActor,
        ) -> SelfServiceFuture<'a, LeaveFacts> {
            match &self.0 {
                Ok(facts) => {
                    let facts = facts.clone();
                    Box::pin(async move { Ok(facts) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct OvertimeFake(Result<OvertimeFacts, BusinessError>);

    impl OvertimePort for OvertimeFake {
        fn overtime<'a>(
            &'a self,
            _actor: &'a SelfServiceActor,
        ) -> SelfServiceFuture<'a, OvertimeFacts> {
            match &self.0 {
                Ok(facts) => {
                    let facts = facts.clone();
                    Box::pin(async move { Ok(facts) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct WorkFake(Result<WorkFacts, BusinessError>);

    impl WorkPort for WorkFake {
        fn work<'a>(&'a self, _actor: &'a SelfServiceActor) -> SelfServiceFuture<'a, WorkFacts> {
            match &self.0 {
                Ok(facts) => {
                    let facts = facts.clone();
                    Box::pin(async move { Ok(facts) })
                }
                Err(error) => {
                    let error = BusinessError::new(error.kind, error.code, error.message);
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    fn shift() -> NextShift {
        NextShift {
            id: "s1".into(),
            name: "Morning".into(),
            local_date: "2026-12-11".into(),
            start_time: "09:00".into(),
            end_time: "17:00".into(),
            starts_at: 10,
            ends_at: 20,
            timezone: "Asia/Bangkok".into(),
        }
    }

    fn ready_leave() -> LeaveFacts {
        LeaveFacts {
            setup_required: false,
            policy: json!({"days": 6}),
            setup_message: None,
        }
    }

    fn ready_work() -> WorkFacts {
        WorkFacts {
            items: vec![WorkItemFacts {
                my_action: true,
                queue: None,
                relationships: vec!["requested".into()],
                updated_at: 5,
                wire: json!({"id": "a"}),
            }],
            unavailable_sources: vec![],
        }
    }

    fn app(
        staff: StaffFake,
        shift_calls: Arc<Mutex<Vec<(String, String, i64)>>>,
        shift_result: Result<Option<NextShift>, BusinessError>,
        leave: LeaveFake,
        overtime: OvertimeFake,
        work: WorkFake,
    ) -> SelfServiceApplication {
        SelfServiceApplication::new(
            Arc::new(ActorFake {
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
            Arc::new(staff),
            Arc::new(ShiftFake {
                result: shift_result,
                calls: shift_calls,
            }),
            Arc::new(leave),
            Arc::new(overtime),
            Arc::new(work),
        )
        .with_clock(Arc::new(|| 100))
    }

    fn roster_staff() -> StaffFake {
        StaffFake(Ok(Staff {
            roster_required: true,
            engagement_id: "e1".into(),
        }))
    }

    #[tokio::test]
    async fn happy_path_reads_shift_and_assembles() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = app(
            roster_staff(),
            calls.clone(),
            Ok(Some(shift())),
            LeaveFake(Ok(ready_leave())),
            OvertimeFake(Ok(OvertimeFacts::default())),
            WorkFake(Ok(ready_work())),
        );
        let summary = app.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.work_count, Some(1));
        assert_eq!(summary.data["asOf"], 100);
        assert_eq!(summary.data["nextShift"]["name"], "Morning");
        assert_eq!(summary.data["attention"], json!([{"id": "a"}]));
        assert_eq!(
            *calls.lock().unwrap(),
            vec![("c1".to_owned(), "e1".to_owned(), 100)]
        );
    }

    #[tokio::test]
    async fn staff_link_error_guides_setup_without_naming_schedule() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = app(
            StaffFake(Err(staff_link())),
            calls.clone(),
            Ok(None),
            LeaveFake(Ok(ready_leave())),
            OvertimeFake(Ok(OvertimeFacts::default())),
            WorkFake(Ok(ready_work())),
        );
        let summary = app.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.data["staffSetupRequired"], true);
        assert_eq!(summary.data["setupBlockers"], json!([STAFF_LINK_MESSAGE]));
        assert_eq!(summary.data["unavailableSources"], json!([]));
        assert_eq!(summary.data["nextShift"], Value::Null);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn non_roster_staff_skips_shift_read_and_shifts_action() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = app(
            StaffFake(Ok(Staff {
                roster_required: false,
                engagement_id: "e1".into(),
            })),
            calls.clone(),
            Ok(Some(shift())),
            LeaveFake(Ok(ready_leave())),
            OvertimeFake(Ok(OvertimeFacts::default())),
            WorkFake(Ok(ready_work())),
        );
        let summary = app.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.data["rosterRequired"], false);
        assert_eq!(summary.data["nextShift"], Value::Null);
        let actions = summary.data["actions"].as_array().unwrap();
        assert!(actions.iter().all(|action| action["id"] != "shifts"));
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn shift_read_failure_names_schedule_and_adds_setup_message() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = app(
            roster_staff(),
            calls.clone(),
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "ROSTER_DOWN",
                "Roster is unavailable.",
            )),
            LeaveFake(Ok(ready_leave())),
            OvertimeFake(Ok(OvertimeFacts::default())),
            WorkFake(Ok(ready_work())),
        );
        let summary = app.summary_for(&actor()).await.unwrap();
        assert_eq!(summary.data["unavailableSources"], json!(["Schedule"]));
        assert_eq!(
            summary.data["setupBlockers"],
            json!(["Roster is unavailable."])
        );
        assert_eq!(summary.data["nextShift"], Value::Null);
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn invalid_actor_scope_is_rejected() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = app(
            roster_staff(),
            calls,
            Ok(None),
            LeaveFake(Ok(ready_leave())),
            OvertimeFake(Ok(OvertimeFacts::default())),
            WorkFake(Ok(ready_work())),
        );
        let mut bad = actor();
        bad.user_id = String::new();
        let error = app.summary_for(&bad).await.unwrap_err();
        assert_eq!(error.code, "RECORDS_SELF_SERVICE_REQUEST_INVALID");
    }
}
