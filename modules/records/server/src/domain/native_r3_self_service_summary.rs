//! Pure domain port of the retained self-service summary assembly.
//!
//! Ports `modules/records/server/src/application/self-service.ts`
//! (`createSelfServiceApplication.selfServiceSummary`) and the retained
//! handler's `X-ERPX-Work-Count` derivation
//! (`platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/self-service/summary/route.ts`):
//! four sources (Schedule, Leave, Overtime, Work) settle independently,
//! a `STAFF_LINK_REQUIRED` business failure from Schedule or Overtime
//! drives setup guidance instead of an unavailable-source label, other
//! business failures contribute their message, and the Work slice
//! contributes attention/recent lists plus the home work count. No I/O.
//!
//! Header rule (exact): the handler captured
//! `count = work fulfilled && work.unavailableSources empty
//!   ? work.items.filter(isMyAction).length : null`
//! and emitted `X-ERPX-Work-Count: unknown` when null, else the decimal
//! count. [`work_count_for`] is that rule; the adapter renders it.

use crate::domain::record_search::valid_id;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Contract marker for the native Records self-service summary read.
pub const CONTRACT_VERSION: &str = "records.self-service.v1";
/// Source labels in retained settle order, used for `unavailableSources`.
pub const SOURCE_LABELS: [&str; 4] = ["Schedule", "Leave", "Overtime", "Work"];
/// Setup guidance when the account has no active staff profile.
pub const STAFF_LINK_MESSAGE: &str = "Connect this account to one active employee or contractor profile to unlock personal schedule, leave, and overtime.";
/// Home destination catalogue, mirroring `selfServiceActions` in
/// work-projection-ui (`lib/self-service.ts`). The `shifts` action is
/// roster-gated at assembly. Action `path` keys are not destination
/// keys, so `canonicalDestinationLinks` never rewrites them.
pub const ACTIONS: [(&str, &str, &str, &str); 4] = [
    (
        "shifts",
        "My shifts",
        "Your roster and shift changes",
        "/people/roster?view=mine",
    ),
    (
        "leave",
        "My leave",
        "Balances, time off and history",
        "/leave",
    ),
    (
        "overtime",
        "Overtime",
        "Plan extra work or claim hours",
        "/overtime",
    ),
    (
        "purchase_request",
        "Purchase request",
        "Request what you need for work",
        "/requests/new?kind=purchase",
    ),
];

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub fn request_invalid() -> BusinessError {
    invalid(
        "RECORDS_SELF_SERVICE_REQUEST_INVALID",
        "Choose a valid self-service scope.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_RECORDS_SELF_SERVICE_UNAVAILABLE",
        "The native Records self-service summary is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    invalid(
        "NATIVE_RECORDS_SELF_SERVICE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// The composition-resolved actor (`WorkContext` facts the retained
/// summary reads need). No session or permission is minted here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelfServiceActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
}

impl SelfServiceActor {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.company_id) || !valid_id(&self.user_id) || !valid_id(&self.assignment_id)
        {
            return Err(request_invalid());
        }
        Ok(())
    }
}

/// Retained `isMyAction` (`work-projection-ui/lib/work-item.ts`):
/// `item.queue === "todo" && (item.canAct ?? true)`.
pub fn is_my_action(queue: Option<&str>, can_act: Option<bool>) -> bool {
    queue == Some("todo") && can_act != Some(false)
}

/// One settled source failure, classified as the retained application
/// did: the staff-link business error drives setup guidance, another
/// business error contributes its message, any failure names its source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceFailure {
    StaffLinkRequired,
    Business { message: String },
    Other,
}

impl SourceFailure {
    pub fn classify(error: &BusinessError) -> Self {
        if error.code == "STAFF_LINK_REQUIRED" {
            Self::StaffLinkRequired
        } else {
            Self::Business {
                message: error.message.to_owned(),
            }
        }
    }

    fn is_staff_link(&self) -> bool {
        matches!(self, Self::StaffLinkRequired)
    }

    fn business_message(&self) -> Option<&str> {
        match self {
            Self::Business { message } => Some(message),
            _ => None,
        }
    }
}

/// Next roster shift fact. Wire keys stay snake_case: the retained
/// handler returned the raw SQL row inside `nextShift`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NextShift {
    pub id: String,
    pub name: String,
    pub local_date: String,
    pub start_time: String,
    pub end_time: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub timezone: String,
}

impl NextShift {
    pub fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "local_date": self.local_date,
            "start_time": self.start_time,
            "end_time": self.end_time,
            "starts_at": self.starts_at,
            "ends_at": self.ends_at,
            "timezone": self.timezone,
        })
    }
}

/// Schedule source outcome: active-staff/roster facts plus next shift.
#[derive(Clone, Debug, PartialEq)]
pub enum ShiftOutcome {
    Ready {
        roster_required: bool,
        next_shift: Option<NextShift>,
    },
    Failed(SourceFailure),
}

/// Leave source outcome facts (`leaveSummary` retained shape).
#[derive(Clone, Debug, PartialEq)]
pub struct LeaveFacts {
    pub setup_required: bool,
    pub policy: Value,
    pub setup_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LeaveOutcome {
    Ready(LeaveFacts),
    Failed(SourceFailure),
}

/// Overtime source outcome facts (`overtimeSetup` retained `blockers`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OvertimeFacts {
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OvertimeOutcome {
    Ready(OvertimeFacts),
    Failed(SourceFailure),
}

/// One work-snapshot item, reduced to the facts the summary slices on.
/// `my_action` is the retained `isMyAction` verdict from composition;
/// `wire` is the full retained item JSON, emitted verbatim.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkItemFacts {
    pub my_action: bool,
    pub queue: Option<String>,
    pub relationships: Vec<String>,
    pub updated_at: i64,
    pub wire: Value,
}

/// Work source outcome facts (`workSnapshot` retained shape).
#[derive(Clone, Debug, PartialEq)]
pub struct WorkFacts {
    pub items: Vec<WorkItemFacts>,
    pub unavailable_sources: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkOutcome {
    Ready(WorkFacts),
    Failed(SourceFailure),
}

/// Assembled summary plus the home work count. `work_count: None`
/// renders as the literal header value `unknown`, never `0`.
#[derive(Clone, Debug, PartialEq)]
pub struct SelfServiceSummary {
    pub data: Value,
    pub work_count: Option<usize>,
}

impl SelfServiceSummary {
    /// Retained envelope: `Response.json(canonicalDestinationLinks({data}))`.
    pub fn value(self) -> Value {
        json!({"data": self.data})
    }
}

/// The exact `X-ERPX-Work-Count` derivation. Retained handler:
/// `count === null ? 'unknown' : String(count)` where count came from
/// `work fulfilled && !work.unavailableSources.length
///   ? work.items.filter(isMyAction).length : null`.
/// A fulfilled Work source with named unavailable sources still yields
/// `unknown` so no client reads a false zero.
pub fn work_count_for(work: &WorkOutcome) -> Option<usize> {
    match work {
        WorkOutcome::Ready(facts) if facts.unavailable_sources.is_empty() => {
            Some(facts.items.iter().filter(|item| item.my_action).count())
        }
        _ => None,
    }
}

/// Header value for one work count: decimal, or `unknown` when None.
pub fn work_count_header(work_count: Option<usize>) -> String {
    work_count.map_or_else(|| "unknown".to_owned(), |count| count.to_string())
}

fn dedup(values: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    values
        .into_iter()
        .filter(|value| seen.insert(value.clone()))
        .collect()
}

/// Assemble the retained summary payload from the four settled sources.
/// Line-for-line port of `application/self-service.ts:58-73`.
pub fn assemble(
    actor: &SelfServiceActor,
    now_ms: i64,
    shift: ShiftOutcome,
    leave: LeaveOutcome,
    overtime: OvertimeOutcome,
    work: WorkOutcome,
) -> Result<SelfServiceSummary, BusinessError> {
    actor.validate()?;
    let failures: [&SourceFailure; 4] = [
        match &shift {
            ShiftOutcome::Failed(failure) => failure,
            ShiftOutcome::Ready { .. } => &SourceFailure::Other,
        },
        match &leave {
            LeaveOutcome::Failed(failure) => failure,
            LeaveOutcome::Ready(_) => &SourceFailure::Other,
        },
        match &overtime {
            OvertimeOutcome::Failed(failure) => failure,
            OvertimeOutcome::Ready(_) => &SourceFailure::Other,
        },
        match &work {
            WorkOutcome::Failed(failure) => failure,
            WorkOutcome::Ready(_) => &SourceFailure::Other,
        },
    ];
    let settled = [
        matches!(shift, ShiftOutcome::Ready { .. }),
        matches!(leave, LeaveOutcome::Ready(_)),
        matches!(overtime, OvertimeOutcome::Ready(_)),
        matches!(work, WorkOutcome::Ready(_)),
    ];
    let staff_setup_required = (!settled[0] && failures[0].is_staff_link())
        || (!settled[2] && failures[2].is_staff_link());

    let mut setup: Vec<String> = (0..4)
        .filter(|index| !settled[*index])
        .filter_map(|index| failures[index].business_message())
        .map(str::to_owned)
        .collect();
    if staff_setup_required {
        setup.push(STAFF_LINK_MESSAGE.to_owned());
    }
    if let LeaveOutcome::Ready(facts) = &leave
        && let Some(message) = &facts.setup_message
        && !staff_setup_required
    {
        setup.push(message.clone());
    }
    if let OvertimeOutcome::Ready(facts) = &overtime {
        setup.extend(facts.blockers.iter().cloned());
    }

    let mut unavailable: Vec<String> = (0..4)
        .filter(|index| !settled[*index] && !failures[*index].is_staff_link())
        .map(|index| SOURCE_LABELS[index].to_owned())
        .collect();
    if let WorkOutcome::Ready(facts) = &work {
        unavailable.extend(facts.unavailable_sources.iter().cloned());
    }

    let (roster_required, next_shift) = match &shift {
        ShiftOutcome::Ready {
            roster_required,
            next_shift,
        } => (
            *roster_required,
            next_shift
                .as_ref()
                .map(NextShift::to_wire)
                .unwrap_or(Value::Null),
        ),
        ShiftOutcome::Failed(_) => (true, Value::Null),
    };
    let actions: Vec<Value> = ACTIONS
        .iter()
        .filter(|(id, ..)| *id != "shifts" || roster_required && settled[0])
        .map(|(id, label, description, path)| {
            json!({"id": id, "label": label, "description": description, "path": path})
        })
        .collect();

    let (attention, recent_requests) = match &work {
        WorkOutcome::Ready(facts) => {
            let attention: Vec<Value> = facts
                .items
                .iter()
                .filter(|item| item.my_action)
                .take(3)
                .map(|item| item.wire.clone())
                .collect();
            let mut recent: Vec<&WorkItemFacts> = facts
                .items
                .iter()
                .filter(|item| {
                    item.relationships.iter().any(|value| value == "requested")
                        && item.queue.as_deref() != Some("completed")
                })
                .collect();
            recent.sort_by_key(|item| std::cmp::Reverse(item.updated_at));
            let recent_requests: Vec<Value> =
                recent.iter().take(3).map(|item| item.wire.clone()).collect();
            (json!(attention), json!(recent_requests))
        }
        WorkOutcome::Failed(_) => (Value::Null, Value::Null),
    };

    let leave_wire = match &leave {
        LeaveOutcome::Ready(facts) => json!({
            "setupRequired": facts.setup_required,
            "policy": facts.policy,
        }),
        LeaveOutcome::Failed(_) => Value::Null,
    };

    Ok(SelfServiceSummary {
        data: json!({
            "asOf": now_ms,
            "companyId": actor.company_id,
            "actions": actions,
            "rosterRequired": roster_required,
            "staffSetupRequired": staff_setup_required,
            "setupBlockers": dedup(setup),
            "unavailableSources": dedup(unavailable),
            "nextShift": next_shift,
            "attention": attention,
            "recentRequests": recent_requests,
            "leave": leave_wire,
        }),
        work_count: work_count_for(&work),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> SelfServiceActor {
        SelfServiceActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
        }
    }

    fn item(id: &str, mine: bool, queue: Option<&str>, requested: bool, updated_at: i64) -> WorkItemFacts {
        WorkItemFacts {
            my_action: mine,
            queue: queue.map(str::to_owned),
            relationships: if requested {
                vec!["requested".into()]
            } else {
                vec![]
            },
            updated_at,
            wire: json!({"id": id}),
        }
    }

    fn shift_ready() -> ShiftOutcome {
        ShiftOutcome::Ready {
            roster_required: true,
            next_shift: Some(NextShift {
                id: "s1".into(),
                name: "Morning".into(),
                local_date: "2026-12-11".into(),
                start_time: "09:00".into(),
                end_time: "17:00".into(),
                starts_at: 10,
                ends_at: 20,
                timezone: "Asia/Bangkok".into(),
            }),
        }
    }

    fn leave_ready() -> LeaveOutcome {
        LeaveOutcome::Ready(LeaveFacts {
            setup_required: false,
            policy: json!({"days": 6}),
            setup_message: None,
        })
    }

    #[test]
    fn happy_path_slices_attention_recent_and_work_count() {
        let summary = assemble(
            &actor(),
            100,
            shift_ready(),
            leave_ready(),
            OvertimeOutcome::Ready(OvertimeFacts {
                blockers: vec!["Approval pending".into()],
            }),
            WorkOutcome::Ready(WorkFacts {
                items: vec![
                    item("a", true, None, true, 5),
                    item("b", true, Some("completed"), true, 9),
                    item("c", false, None, true, 7),
                    item("d", true, None, false, 11),
                ],
                unavailable_sources: vec![],
            }),
        )
        .unwrap();
        assert_eq!(summary.work_count, Some(3));
        assert_eq!(work_count_header(summary.work_count), "3");
        let data = &summary.data;
        assert_eq!(data["asOf"], 100);
        assert_eq!(data["companyId"], "c1");
        assert_eq!(data["actions"].as_array().unwrap().len(), 4);
        assert_eq!(data["nextShift"]["name"], "Morning");
        assert_eq!(data["attention"], json!([{"id":"a"},{"id":"b"},{"id":"d"}]));
        assert_eq!(data["recentRequests"], json!([{"id":"c"},{"id":"a"}]));
        assert_eq!(
            data["leave"],
            json!({"setupRequired": false, "policy": {"days": 6}})
        );
        assert_eq!(data["setupBlockers"], json!(["Approval pending"]));
        assert_eq!(data["unavailableSources"], json!([]));
        assert_eq!(data["rosterRequired"], true);
        assert_eq!(data["staffSetupRequired"], false);
    }

    #[test]
    fn work_count_is_unknown_when_work_failed_or_partly_unavailable() {
        // Failed Work source: null count, null slices, source named.
        let summary = assemble(
            &actor(),
            1,
            shift_ready(),
            leave_ready(),
            OvertimeOutcome::Ready(OvertimeFacts::default()),
            WorkOutcome::Failed(SourceFailure::Other),
        )
        .unwrap();
        assert_eq!(summary.work_count, None);
        assert_eq!(work_count_header(summary.work_count), "unknown");
        assert_eq!(summary.data["attention"], Value::Null);
        assert_eq!(summary.data["recentRequests"], Value::Null);
        assert_eq!(summary.data["unavailableSources"], json!(["Work"]));

        // Fulfilled Work with named unavailable sources: still unknown,
        // slices still served (retained behavior).
        let summary = assemble(
            &actor(),
            1,
            shift_ready(),
            leave_ready(),
            OvertimeOutcome::Ready(OvertimeFacts::default()),
            WorkOutcome::Ready(WorkFacts {
                items: vec![item("a", true, None, false, 1)],
                unavailable_sources: vec!["Tasks".into()],
            }),
        )
        .unwrap();
        assert_eq!(summary.work_count, None);
        assert_eq!(work_count_header(summary.work_count), "unknown");
        assert_eq!(summary.data["attention"], json!([{"id":"a"}]));
        assert_eq!(summary.data["unavailableSources"], json!(["Tasks"]));

        // Zero my-actions with complete Work is a real zero, not unknown.
        let summary = assemble(
            &actor(),
            1,
            shift_ready(),
            leave_ready(),
            OvertimeOutcome::Ready(OvertimeFacts::default()),
            WorkOutcome::Ready(WorkFacts {
                items: vec![item("a", false, None, false, 1)],
                unavailable_sources: vec![],
            }),
        )
        .unwrap();
        assert_eq!(summary.work_count, Some(0));
        assert_eq!(work_count_header(summary.work_count), "0");
    }

    #[test]
    fn staff_link_failure_hides_shifts_and_guides_setup() {
        let summary = assemble(
            &actor(),
            1,
            ShiftOutcome::Failed(SourceFailure::StaffLinkRequired),
            LeaveOutcome::Ready(LeaveFacts {
                setup_required: true,
                policy: Value::Null,
                setup_message: Some("Set up leave.".into()),
            }),
            OvertimeOutcome::Failed(SourceFailure::StaffLinkRequired),
            WorkOutcome::Failed(SourceFailure::Other),
        )
        .unwrap();
        let data = &summary.data;
        assert_eq!(data["staffSetupRequired"], true);
        assert_eq!(data["actions"].as_array().unwrap().len(), 3);
        assert_eq!(data["rosterRequired"], true);
        assert_eq!(data["setupBlockers"], json!([STAFF_LINK_MESSAGE]));
        assert_eq!(data["unavailableSources"], json!(["Work"]));
        assert_eq!(data["nextShift"], Value::Null);
        assert_eq!(summary.work_count, None);
    }

    #[test]
    fn business_failures_name_sources_and_dedup_setup() {
        let summary = assemble(
            &actor(),
            1,
            ShiftOutcome::Failed(SourceFailure::Business {
                message: "Roster down.".into(),
            }),
            LeaveOutcome::Failed(SourceFailure::Other),
            OvertimeOutcome::Ready(OvertimeFacts {
                blockers: vec!["Roster down.".into(), "Roster down.".into()],
            }),
            WorkOutcome::Ready(WorkFacts {
                items: vec![item("a", true, None, false, 1)],
                unavailable_sources: vec![],
            }),
        )
        .unwrap();
        assert_eq!(summary.data["setupBlockers"], json!(["Roster down."]));
        assert_eq!(
            summary.data["unavailableSources"],
            json!(["Schedule", "Leave"])
        );
        assert_eq!(summary.data["leave"], Value::Null);
        assert_eq!(summary.work_count, Some(1));
    }

    #[test]
    fn classify_and_is_my_action_match_the_retained_rules() {
        let link = BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        );
        assert_eq!(
            SourceFailure::classify(&link),
            SourceFailure::StaffLinkRequired
        );
        let other = BusinessError::new(FailureKind::Unavailable, "DOWN", "Down.");
        assert_eq!(
            SourceFailure::classify(&other),
            SourceFailure::Business {
                message: "Down.".into()
            }
        );
        assert!(is_my_action(Some("todo"), None));
        assert!(is_my_action(Some("todo"), Some(true)));
        assert!(!is_my_action(Some("todo"), Some(false)));
        assert!(!is_my_action(Some("waiting"), None));
        assert!(!is_my_action(None, None));
    }

    #[test]
    fn invalid_actor_is_rejected_before_assembly() {
        let bad = SelfServiceActor {
            company_id: "bad\u{1}id".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
        };
        let error = assemble(
            &bad,
            1,
            shift_ready(),
            leave_ready(),
            OvertimeOutcome::Ready(OvertimeFacts::default()),
            WorkOutcome::Failed(SourceFailure::Other),
        )
        .unwrap_err();
        assert_eq!(error.code, "RECORDS_SELF_SERVICE_REQUEST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }
}
