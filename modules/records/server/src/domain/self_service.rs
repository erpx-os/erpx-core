//! Portable Records self-service summary policy.
//!
//! Ports the retained TypeScript application assembly
//! (`application/self-service.ts`): four owner sources (schedule, leave,
//! overtime, work) settle independently, staff-link failures become setup
//! guidance, other failures become named unavailable sources, and the work
//! slice contributes the my-action attention/recent lists plus the home
//! work count. Cross-owner source reads and session resolution stay
//! composition ports; this module performs no I/O.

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
/// work-projection-ui. The `shifts` action is roster-gated at assembly.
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

/// The current, composition-resolved actor. Only the facts the retained
/// summary reads need are carried; no session or permission is minted here.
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

/// One settled source failure, classified as the retained application did:
/// the staff-link business error drives setup guidance, other business
/// errors contribute their message, and any failure names its source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceFailure {
    StaffLinkRequired,
    Business { message: String },
    Other,
}

impl SourceFailure {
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

/// Next roster shift fact (people-payroll owned read, `NextShift` wire).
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

/// Schedule source outcome: active-staff/roster facts plus the next shift.
#[derive(Clone, Debug, PartialEq)]
pub enum ShiftOutcome {
    Ready {
        roster_required: bool,
        next_shift: Option<NextShift>,
    },
    Failed(SourceFailure),
}

/// Leave source outcome facts.
#[derive(Clone, Debug, PartialEq)]
pub struct LeaveFacts {
    pub setup_required: bool,
    pub policy: Value,
    pub setup_message: Option<String>,
}

/// Leave source outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum LeaveOutcome {
    Ready(LeaveFacts),
    Failed(SourceFailure),
}

/// Overtime source outcome facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OvertimeFacts {
    pub blockers: Vec<String>,
}

/// Overtime source outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum OvertimeOutcome {
    Ready(OvertimeFacts),
    Failed(SourceFailure),
}

/// One work-snapshot item, reduced to the facts the summary slices on.
/// `my_action` is the retained `isMyAction` verdict from composition.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkItemFacts {
    pub my_action: bool,
    pub queue: Option<String>,
    pub relationships: Vec<String>,
    pub updated_at: i64,
    pub wire: Value,
}

/// Work source outcome facts.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkFacts {
    pub items: Vec<WorkItemFacts>,
    pub unavailable_sources: Vec<String>,
}

/// Work source outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkOutcome {
    Ready(WorkFacts),
    Failed(SourceFailure),
}

/// Assembled summary plus the home work count (`X-ERPX-Work-Count`).
#[derive(Clone, Debug, PartialEq)]
pub struct SelfServiceSummary {
    pub data: Value,
    pub work_count: Option<usize>,
}

impl SelfServiceSummary {
    pub fn value(self) -> Value {
        json!({"data": self.data})
    }
}

fn dedup(values: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    values
        .into_iter()
        .filter(|value| seen.insert(value.clone()))
        .collect()
}

/// Assemble the retained summary payload from the four settled sources.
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

    let (attention, recent_requests, work_count) = match &work {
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
            let recent_requests: Vec<Value> = recent
                .iter()
                .take(3)
                .map(|item| item.wire.clone())
                .collect();
            let work_count = if facts.unavailable_sources.is_empty() {
                Some(facts.items.iter().filter(|item| item.my_action).count())
            } else {
                None
            };
            (json!(attention), json!(recent_requests), work_count)
        }
        WorkOutcome::Failed(_) => (Value::Null, Value::Null, None),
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
        work_count,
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

    fn item(
        id: &str,
        mine: bool,
        queue: Option<&str>,
        requested: bool,
        updated_at: i64,
    ) -> WorkItemFacts {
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

    #[test]
    fn happy_path_slices_attention_recent_and_work_count() {
        let summary = assemble(
            &actor(),
            100,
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
            },
            LeaveOutcome::Ready(LeaveFacts {
                setup_required: false,
                policy: json!({"days": 6}),
                setup_message: None,
            }),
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
        assert_eq!(data["attention"], Value::Null);
        assert_eq!(data["recentRequests"], Value::Null);
        assert_eq!(data["nextShift"], Value::Null);
        assert_eq!(summary.work_count, None);
    }

    #[test]
    fn business_and_other_failures_name_sources_and_dedup_setup() {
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
                unavailable_sources: vec!["Work".into()],
            }),
        )
        .unwrap();
        let data = &summary.data;
        assert_eq!(data["setupBlockers"], json!(["Roster down."]));
        assert_eq!(
            data["unavailableSources"],
            json!(["Schedule", "Leave", "Work"])
        );
        assert_eq!(summary.work_count, None);
        assert_eq!(data["attention"], json!([{"id":"a"}]));
    }

    #[test]
    fn actor_scope_is_required() {
        let mut bad = actor();
        bad.company_id = String::new();
        assert!(bad.validate().is_err());
        assert!(actor().validate().is_ok());
    }
}
