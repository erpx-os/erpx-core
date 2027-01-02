//! Original Maintenance work-state policy. These facts and projections are not
//! current authorization, an inventory capability or an owner write command.
use erpx_platform_shared_server::public::{BusinessError, FailureKind, UserId};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceWorkFacts {
    pub owner_id: String,
    pub status: String,
    pub owner_eligible: bool,
    pub reviewer_eligible: bool,
    pub scheduled_at: Option<i64>,
    pub downtime_started_at: Option<i64>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceActorFacts {
    pub user_id: UserId,
    pub can_review: bool,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MaintenanceTransition {
    Schedule { owner_id: String, scheduled_at: i64 },
    Start,
    Block,
    Resume,
    Complete,
    IssuePart,
    Cancel,
}
impl MaintenanceTransition {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Schedule { .. } => "schedule",
            Self::Start => "start",
            Self::Block => "block",
            Self::Resume => "resume",
            Self::Complete => "complete",
            Self::IssuePart => "issue-part",
            Self::Cancel => "cancel",
        }
    }
    pub fn allowed_states(&self) -> &'static [&'static str] {
        match self {
            Self::Schedule { .. } | Self::Start => &["open", "scheduled"],
            Self::Block | Self::Complete | Self::IssuePart => &["in_progress"],
            Self::Resume => &["blocked"],
            Self::Cancel => &["open", "scheduled", "in_progress", "blocked"],
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaintenanceState {
    pub status: &'static str,
    pub owner_id: String,
    pub scheduled_at: Option<i64>,
    pub downtime_started_at: Option<i64>,
    pub downtime_ended_at: Option<i64>,
}
/// Preserve owner/reviewer refusal before current-state refusal. Operational
/// eligibility must come from actual retained People/IAM owner ports; callers
/// cannot use these plain facts as proof to mutate an inventory source.
pub fn require_maintenance_transition(
    actor: &MaintenanceActorFacts,
    source: &MaintenanceWorkFacts,
    transition: &MaintenanceTransition,
) -> Result<(), BusinessError> {
    let own = source.owner_id == actor.user_id.as_str() && source.owner_eligible;
    let review = actor.can_review && source.reviewer_eligible;
    if !own && !review {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MAINTENANCE_OWNER_REQUIRED",
            "The current owner or an eligible reviewer must perform this action.",
        ));
    }
    if !transition
        .allowed_states()
        .contains(&source.status.as_str())
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MAINTENANCE_STATE_CHANGED",
            "Refresh the work order before continuing.",
        ));
    }
    Ok(())
}
/// Pure Work aggregate projection only. Asset changes, reason/evidence,
/// request/schema/version, purchases and atomic owner effects are separate.
pub fn maintenance_state(
    source: &MaintenanceWorkFacts,
    transition: &MaintenanceTransition,
    now: i64,
) -> MaintenanceState {
    let status = match transition {
        MaintenanceTransition::Schedule { .. } => "scheduled",
        MaintenanceTransition::Start
        | MaintenanceTransition::Resume
        | MaintenanceTransition::IssuePart => "in_progress",
        MaintenanceTransition::Block => "blocked",
        MaintenanceTransition::Complete => "completed",
        MaintenanceTransition::Cancel => "cancelled",
    };
    let (owner_id, scheduled_at) = match transition {
        MaintenanceTransition::Schedule {
            owner_id,
            scheduled_at,
        } => (owner_id.clone(), Some(*scheduled_at)),
        _ => (source.owner_id.clone(), source.scheduled_at),
    };
    let downtime_started_at = if matches!(transition, MaintenanceTransition::Start) {
        Some(now)
    } else {
        source.downtime_started_at
    };
    // B0's nullable epoch field uses JavaScript truthiness. Epoch zero is
    // retained as a start value but does not create completion/cancel downtime.
    let downtime_ended_at = if matches!(
        transition,
        MaintenanceTransition::Complete | MaintenanceTransition::Cancel
    ) && source.downtime_started_at.is_some_and(|v| v != 0)
    {
        Some(now)
    } else {
        None
    };
    MaintenanceState {
        status,
        owner_id,
        scheduled_at,
        downtime_started_at,
        downtime_ended_at,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn facts(status: &str) -> MaintenanceWorkFacts {
        MaintenanceWorkFacts {
            owner_id: "owner-1".into(),
            status: status.into(),
            owner_eligible: true,
            reviewer_eligible: true,
            scheduled_at: Some(50),
            downtime_started_at: Some(100),
        }
    }
    fn actor(user_id: &str, can_review: bool) -> MaintenanceActorFacts {
        MaintenanceActorFacts {
            user_id: UserId::new(user_id).unwrap(),
            can_review,
        }
    }
    #[test]
    fn complete_requires_in_progress_state() {
        for status in ["open", "scheduled", "blocked", "completed", "cancelled"] {
            let error = require_maintenance_transition(
                &actor("owner-1", false),
                &facts(status),
                &MaintenanceTransition::Complete,
            )
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict, "{status}");
            assert_eq!(error.code, "MAINTENANCE_STATE_CHANGED", "{status}");
        }
        assert!(require_maintenance_transition(
            &actor("owner-1", false),
            &facts("in_progress"),
            &MaintenanceTransition::Complete,
        )
        .is_ok());
        assert_eq!(MaintenanceTransition::Complete.action(), "complete");
        assert_eq!(MaintenanceTransition::Complete.allowed_states(), &["in_progress"]);
    }
    #[test]
    fn owner_refusal_precedes_state_refusal_for_complete() {
        let error = require_maintenance_transition(
            &actor("stranger", false),
            &facts("completed"),
            &MaintenanceTransition::Complete,
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "MAINTENANCE_OWNER_REQUIRED");
    }
    #[test]
    fn eligible_reviewer_can_complete_but_ineligible_owner_cannot() {
        assert!(require_maintenance_transition(
            &actor("reviewer-1", true),
            &facts("in_progress"),
            &MaintenanceTransition::Complete,
        )
        .is_ok());
        let mut source = facts("in_progress");
        source.owner_eligible = false;
        source.reviewer_eligible = false;
        let error = require_maintenance_transition(
            &actor("owner-1", false),
            &source,
            &MaintenanceTransition::Complete,
        )
        .unwrap_err();
        assert_eq!(error.code, "MAINTENANCE_OWNER_REQUIRED");
    }
    #[test]
    fn completed_state_ends_real_downtime_and_preserves_facts() {
        let state = maintenance_state(&facts("in_progress"), &MaintenanceTransition::Complete, 200);
        assert_eq!(state.status, "completed");
        assert_eq!(state.owner_id, "owner-1");
        assert_eq!(state.scheduled_at, Some(50));
        assert_eq!(state.downtime_started_at, Some(100));
        assert_eq!(state.downtime_ended_at, Some(200));
    }
    #[test]
    fn completed_state_has_no_downtime_end_without_real_start() {
        for started_at in [None, Some(0)] {
            let mut source = facts("in_progress");
            source.downtime_started_at = started_at;
            let state = maintenance_state(&source, &MaintenanceTransition::Complete, 200);
            assert_eq!(state.status, "completed");
            assert_eq!(state.downtime_started_at, started_at);
            assert_eq!(state.downtime_ended_at, None, "{started_at:?}");
        }
    }
}
