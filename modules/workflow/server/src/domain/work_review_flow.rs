//! Work review flow projection (pure).
//!
//! Mirrors the work-projection `FlowFact`/`FlowStepFact` shapes
//! (`modules/work-projection/server/src/domain/work_intake_review.rs:606`)
//! field-for-field, projected from the workflow-owned resolved flow
//! parts (`OrderFlowStepFact` + `FlowViewFacts`) exactly as the
//! retained `getWorkReview` flow branch consumes `resolveFlow`:
//! `recordVersion`, every step's `action`/`primary?.name`/`teamName`/
//! `status`, `current?.action`, and `next` with the retained request
//! special cases (`application/flow-routing.ts:552-553`).
use crate::domain::flow_resolution::OrderFlowStepFact;
use crate::domain::flow_work::FlowViewFacts;
use crate::domain::routing_attention::FlowKind;

/// One `resolveFlow` step as the review assembly reads it;
/// `primary_name` is `primary?.name`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkReviewFlowStepFacts {
    pub action: String,
    pub primary_name: Option<String>,
    pub team_name: String,
    pub status: String,
}

/// The `resolveFlow` projection read by the review assembly.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkReviewFlowFacts {
    pub record_version: i64,
    pub steps: Vec<WorkReviewFlowStepFacts>,
    pub current_action: Option<String>,
    pub next: Option<WorkReviewFlowStepFacts>,
}

/// The flow kinds the retained `getWorkReview` branch passes to
/// `resolveFlow` (`work-review.ts:99`): expense, leave and
/// staff_task keep their review kind, every `*_request` review kind
/// collapses to `request`. Any other value — including the other
/// seven `FlowKind`s — is unmatched here and fails closed with
/// `FLOW_NOT_FOUND` at the adapter, exactly as the retained
/// `flowRecord` read 404s a kind outside its table switch
/// (`adapters/document-sources.ts:8`, `application/flow-routing.ts:670`).
pub fn work_review_flow_kind(value: &str) -> Option<FlowKind> {
    match value {
        "expense" => Some(FlowKind::Expense),
        "leave" => Some(FlowKind::Leave),
        "staff_task" => Some(FlowKind::StaffTask),
        "request" => Some(FlowKind::Request),
        _ => None,
    }
}

fn step_fact(step: &OrderFlowStepFact) -> WorkReviewFlowStepFacts {
    // Retained `FlowStep.primary` is the selected candidate-pool
    // person only; the typed fact carries its id and the name rides
    // on the matching candidate (`flow_view_value` primary rule).
    let primary_name = step.primary_user_id.as_ref().and_then(|user_id| {
        step.candidates
            .iter()
            .find(|candidate| &candidate.user_id == user_id)
            .map(|candidate| candidate.name.clone())
    });
    WorkReviewFlowStepFacts {
        action: step.action.clone(),
        primary_name,
        team_name: step.team_name.clone(),
        status: step.status.clone(),
    }
}

/// Project resolved flow parts onto the review flow facts. `next`
/// keeps the retained derivation: request `in_progress` -> `confirm`,
/// request `waiting_requester` -> `in_progress`, otherwise the step
/// after `current`; no current step means no next.
pub fn work_review_flow_facts(
    kind: FlowKind,
    steps: &[OrderFlowStepFact],
    view: &FlowViewFacts,
) -> WorkReviewFlowFacts {
    let facts: Vec<WorkReviewFlowStepFacts> = steps.iter().map(step_fact).collect();
    let current = steps.iter().position(|step| step.status == "current");
    let next = match (kind, current) {
        (FlowKind::Request, Some(index)) if steps[index].key == "in_progress" => steps
            .iter()
            .position(|step| step.key == "confirm")
            .map(|index| facts[index].clone()),
        (FlowKind::Request, Some(index)) if steps[index].key == "waiting_requester" => steps
            .iter()
            .position(|step| step.key == "in_progress")
            .map(|index| facts[index].clone()),
        (_, Some(index)) => facts.get(index + 1).cloned(),
        (_, None) => None,
    };
    WorkReviewFlowFacts {
        record_version: view.record_version,
        current_action: current.map(|index| facts[index].action.clone()),
        steps: facts,
        next,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::flow_resolution::FlowCandidateFact;

    fn step(key: &str, status: &str, primary: Option<&str>) -> OrderFlowStepFact {
        OrderFlowStepFact {
            key: key.into(),
            primary_user_id: primary.map(str::to_owned),
            primary_name: None,
            blocker: None,
            action: format!("Act {key}"),
            role: "reviewer".into(),
            allowed_roles: vec!["reviewer".into()],
            team_name: "People".into(),
            candidates: vec![FlowCandidateFact {
                user_id: "u1".into(),
                name: "Pat One".into(),
                team_id: Some("dept-1".into()),
                team_name: "People".into(),
            }],
            status: status.into(),
        }
    }

    fn view(record_version: i64) -> FlowViewFacts {
        FlowViewFacts {
            record_version,
            route_version: 0,
            defaults_revision: 0,
            history: Vec::new(),
        }
    }

    #[test]
    fn only_the_four_review_flow_kinds_match() {
        assert_eq!(work_review_flow_kind("expense"), Some(FlowKind::Expense));
        assert_eq!(work_review_flow_kind("leave"), Some(FlowKind::Leave));
        assert_eq!(
            work_review_flow_kind("staff_task"),
            Some(FlowKind::StaffTask)
        );
        assert_eq!(work_review_flow_kind("request"), Some(FlowKind::Request));
        for value in [
            "order",
            "invoice",
            "journal",
            "payroll",
            "record",
            "stock_count",
            "transfer",
            "purchase_request",
            "",
            "EXPENSE",
        ] {
            assert_eq!(work_review_flow_kind(value), None, "{value}");
        }
    }

    #[test]
    fn projection_maps_primary_through_candidates_and_derives_next() {
        let steps = vec![
            step("draft", "recorded", Some("u1")),
            step("work", "current", Some("u1")),
            step("confirm", "upcoming", None),
        ];
        let facts = work_review_flow_facts(FlowKind::StaffTask, &steps, &view(7));
        assert_eq!(facts.record_version, 7);
        assert_eq!(facts.steps[0].primary_name.as_deref(), Some("Pat One"));
        assert_eq!(facts.steps[0].team_name, "People");
        assert_eq!(facts.steps[2].primary_name, None);
        assert_eq!(facts.current_action.as_deref(), Some("Act work"));
        assert_eq!(facts.next.as_ref().unwrap().action, "Act confirm");
    }

    #[test]
    fn primary_outside_candidates_resolves_to_no_name() {
        let steps = vec![step("work", "current", Some("u9"))];
        let facts = work_review_flow_facts(FlowKind::Leave, &steps, &view(1));
        assert_eq!(facts.steps[0].primary_name, None);
    }

    #[test]
    fn request_next_special_cases_match_read_flow() {
        let steps = vec![
            step("queued", "recorded", None),
            step("in_progress", "current", None),
            step("waiting_requester", "upcoming", None),
            step("confirm", "upcoming", None),
        ];
        let facts = work_review_flow_facts(FlowKind::Request, &steps, &view(2));
        assert_eq!(facts.next.as_ref().unwrap().action, "Act confirm");
        let steps = vec![
            step("in_progress", "upcoming", None),
            step("waiting_requester", "current", None),
            step("confirm", "upcoming", None),
        ];
        let facts = work_review_flow_facts(FlowKind::Request, &steps, &view(2));
        assert_eq!(facts.next.as_ref().unwrap().action, "Act in_progress");
    }

    #[test]
    fn no_current_step_means_no_current_action_and_no_next() {
        let steps = vec![
            step("draft", "recorded", None),
            step("work", "upcoming", None),
        ];
        let facts = work_review_flow_facts(FlowKind::Expense, &steps, &view(3));
        assert_eq!(facts.current_action, None);
        assert_eq!(facts.next, None);
        let facts = work_review_flow_facts(FlowKind::Expense, &[], &view(0));
        assert!(facts.steps.is_empty());
        assert_eq!(facts.current_action, None);
    }
}
