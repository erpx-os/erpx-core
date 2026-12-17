use crate::domain::menu_impact::{
    MenuHumanDecision, MenuImpactAssessment, MenuImpactDecision, MenuImpactLevel,
};
use crate::domain::supplementary_menu::MenuDefinition;
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

pub fn parse_menu_definition(
    value: &Value,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<MenuDefinition, BusinessError> {
    let definition = MenuDefinition::parse(value)?;
    definition.validate(approved_extension_fields)?;
    Ok(definition)
}

pub fn validate_menu_definition(
    definition: &MenuDefinition,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    definition.validate(approved_extension_fields)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuPublishOutcome {
    Allowed,
    RequiresReview,
    Denied,
}

impl MenuPublishOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::RequiresReview => "requires-review",
            Self::Denied => "denied",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuPublishGateReason {
    IdentityMismatch,
    HighImpact,
    PublishDenied,
    UnknownImpact,
    AwaitingDecision,
    MissingPermission,
    MissingActor,
    ApprovedToPublish,
}

impl MenuPublishGateReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::IdentityMismatch => "identity-mismatch",
            Self::HighImpact => "high-impact",
            Self::PublishDenied => "publish-denied",
            Self::UnknownImpact => "unknown-impact",
            Self::AwaitingDecision => "awaiting-decision",
            Self::MissingPermission => "missing-publish-permission",
            Self::MissingActor => "missing-actor",
            Self::ApprovedToPublish => "approved-to-publish",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuPublishGate {
    pub assessment: MenuImpactAssessment,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
    pub has_publish_permission: bool,
    pub version_in_use: i64,
    pub outcome: MenuPublishOutcome,
    pub reason: MenuPublishGateReason,
}

fn identity_matches(assessment: &MenuImpactAssessment, decision: &MenuImpactDecision) -> bool {
    decision.assessment == *assessment
        && decision.version_in_use == assessment.published_version
}

fn has_actor(decision: &MenuImpactDecision) -> bool {
    decision
        .actor_id
        .as_deref()
        .is_some_and(|actor| !actor.trim().is_empty())
}

pub fn gate_menu_publish(
    assessment: &MenuImpactAssessment,
    decision: &MenuImpactDecision,
    has_publish_permission: bool,
) -> MenuPublishGate {
    let (outcome, reason) = if !identity_matches(assessment, decision) {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::IdentityMismatch,
        )
    } else if assessment.impact.level == MenuImpactLevel::High {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::HighImpact,
        )
    } else if decision.decision == MenuHumanDecision::PublishDenied {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::PublishDenied,
        )
    } else if assessment.impact.level == MenuImpactLevel::Unknown {
        (
            MenuPublishOutcome::RequiresReview,
            MenuPublishGateReason::UnknownImpact,
        )
    } else if decision.decision != MenuHumanDecision::PublishApproved {
        (
            MenuPublishOutcome::RequiresReview,
            MenuPublishGateReason::AwaitingDecision,
        )
    } else if !has_publish_permission {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::MissingPermission,
        )
    } else if !has_actor(decision) {
        (
            MenuPublishOutcome::Denied,
            MenuPublishGateReason::MissingActor,
        )
    } else {
        (
            MenuPublishOutcome::Allowed,
            MenuPublishGateReason::ApprovedToPublish,
        )
    };
    MenuPublishGate {
        assessment: assessment.clone(),
        decision: decision.decision,
        actor_id: decision.actor_id.clone(),
        has_publish_permission,
        version_in_use: decision.version_in_use,
        outcome,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::menu_impact::{classify_menu_impact, MenuImpact};
    use crate::domain::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use serde_json::json;

    fn assessment(level: MenuImpactLevel) -> MenuImpactAssessment {
        MenuImpactAssessment {
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            published_version: 1,
            draft_version: 2,
            impact: MenuImpact {
                level,
                reasons: Vec::new(),
            },
        }
    }

    fn gated(
        level: MenuImpactLevel,
        decision: MenuHumanDecision,
        permission: bool,
    ) -> MenuPublishGate {
        let found = assessment(level);
        let record = found
            .clone()
            .decide(decision, Some("editor-1".to_owned()), 1);
        gate_menu_publish(&found, &record, permission)
    }

    const DECISIONS: [MenuHumanDecision; 4] = [
        MenuHumanDecision::Pending,
        MenuHumanDecision::PublishApproved,
        MenuHumanDecision::PublishDenied,
        MenuHumanDecision::SentForReview,
    ];

    #[test]
    fn gate_high_always_denied() {
        for decision in DECISIONS {
            for permission in [false, true] {
                let gate = gated(MenuImpactLevel::High, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::Denied, "{decision:?}");
                assert_eq!(gate.reason, MenuPublishGateReason::HighImpact);
            }
        }
    }

    #[test]
    fn gate_unknown_never_allowed() {
        for permission in [false, true] {
            for decision in [
                MenuHumanDecision::Pending,
                MenuHumanDecision::SentForReview,
                MenuHumanDecision::PublishApproved,
            ] {
                let gate = gated(MenuImpactLevel::Unknown, decision, permission);
                assert_eq!(
                    gate.outcome,
                    MenuPublishOutcome::RequiresReview,
                    "{decision:?}"
                );
                assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
            }
            let gate = gated(
                MenuImpactLevel::Unknown,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_medium_matrix() {
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            false,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        for permission in [false, true] {
            for decision in [
                MenuHumanDecision::Pending,
                MenuHumanDecision::SentForReview,
            ] {
                let gate = gated(MenuImpactLevel::Medium, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
                assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
            }
            let gate = gated(
                MenuImpactLevel::Medium,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_low_matrix() {
        let gate = gated(
            MenuImpactLevel::Low,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        let gate = gated(
            MenuImpactLevel::Low,
            MenuHumanDecision::PublishApproved,
            false,
        );
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        for permission in [false, true] {
            for decision in [
                MenuHumanDecision::Pending,
                MenuHumanDecision::SentForReview,
            ] {
                let gate = gated(MenuImpactLevel::Low, decision, permission);
                assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
                assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
            }
            let gate = gated(
                MenuImpactLevel::Low,
                MenuHumanDecision::PublishDenied,
                permission,
            );
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        }
    }

    #[test]
    fn gate_identity_mismatch_never_allowed() {
        let found = assessment(MenuImpactLevel::Low);
        let record = found
            .clone()
            .decide(
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                1,
            );
        let mut other_menu = assessment(MenuImpactLevel::Low);
        other_menu.menu_id = "menu-other".to_owned();
        let gate = gate_menu_publish(&other_menu, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let mut other_company = assessment(MenuImpactLevel::Low);
        other_company.company_id = "company-two".to_owned();
        let gate = gate_menu_publish(&other_company, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let stale = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            2,
        );
        let gate = gate_menu_publish(&found, &stale, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        let medium = assessment(MenuImpactLevel::Medium);
        let gate = gate_menu_publish(&medium, &record, true);
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
    }

    #[test]
    fn gate_requires_recorded_actor_to_allow() {
        for level in [MenuImpactLevel::Low, MenuImpactLevel::Medium] {
            for actor in [None, Some(String::new()), Some(" ".to_owned())] {
                let found = assessment(level);
                let record = found
                    .clone()
                    .decide(MenuHumanDecision::PublishApproved, actor, 1);
                let gate = gate_menu_publish(&found, &record, true);
                assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
                assert_eq!(gate.reason, MenuPublishGateReason::MissingActor);
            }
        }
    }

    #[test]
    fn gate_record_carries_contract_facts() {
        let gate = gated(
            MenuImpactLevel::Medium,
            MenuHumanDecision::PublishApproved,
            true,
        );
        assert_eq!(gate.assessment.menu_id, "menu-shift-record");
        assert_eq!(gate.assessment.company_id, "company");
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(gate.has_publish_permission);
        assert_eq!(gate.version_in_use, 1);
    }

    fn definition(state: MenuDefinitionState, version: i64) -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version,
            state,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "Note".to_owned(),
                kind: MenuFieldKind::Text,
                required: true,
                validation: None,
                default: None,
                audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    #[test]
    fn gate_follows_classified_levels() {
        let published = definition(MenuDefinitionState::Published, 1);
        let mut low = definition(MenuDefinitionState::Draft, 2);
        low.title = "Shift notes".to_owned();
        let found = classify_menu_impact(&published, &low);
        assert_eq!(found.impact.level, MenuImpactLevel::Low);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Allowed
        );
        assert_eq!(
            gate_menu_publish(&found, &record, false).outcome,
            MenuPublishOutcome::Denied
        );
        let mut medium = definition(MenuDefinitionState::Draft, 2);
        medium.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let found = classify_menu_impact(&published, &medium);
        assert_eq!(found.impact.level, MenuImpactLevel::Medium);
        let record = found.clone().decide(
            MenuHumanDecision::Pending,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::RequiresReview
        );
        let mut high = definition(MenuDefinitionState::Draft, 2);
        high.storage.collection = "core_shift_records".to_owned();
        let found = classify_menu_impact(&published, &high);
        assert_eq!(found.impact.level, MenuImpactLevel::High);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::Denied
        );
        let mut unknown = definition(MenuDefinitionState::Draft, 2);
        unknown.fields.clear();
        let found = classify_menu_impact(&published, &unknown);
        assert_eq!(found.impact.level, MenuImpactLevel::Unknown);
        let record = found.clone().decide(
            MenuHumanDecision::PublishApproved,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(
            gate_menu_publish(&found, &record, true).outcome,
            MenuPublishOutcome::RequiresReview
        );
    }

    #[test]
    fn gate_labels_are_stable() {
        assert_eq!(MenuPublishOutcome::Allowed.as_str(), "allowed");
        assert_eq!(
            MenuPublishOutcome::RequiresReview.as_str(),
            "requires-review"
        );
        assert_eq!(MenuPublishOutcome::Denied.as_str(), "denied");
        assert_eq!(
            MenuPublishGateReason::IdentityMismatch.as_str(),
            "identity-mismatch"
        );
        assert_eq!(MenuPublishGateReason::HighImpact.as_str(), "high-impact");
        assert_eq!(
            MenuPublishGateReason::PublishDenied.as_str(),
            "publish-denied"
        );
        assert_eq!(
            MenuPublishGateReason::UnknownImpact.as_str(),
            "unknown-impact"
        );
        assert_eq!(
            MenuPublishGateReason::AwaitingDecision.as_str(),
            "awaiting-decision"
        );
        assert_eq!(
            MenuPublishGateReason::MissingPermission.as_str(),
            "missing-publish-permission"
        );
        assert_eq!(
            MenuPublishGateReason::MissingActor.as_str(),
            "missing-actor"
        );
        assert_eq!(
            MenuPublishGateReason::ApprovedToPublish.as_str(),
            "approved-to-publish"
        );
    }

    #[test]
    fn parses_and_validates_through_the_application_service() {
        let approved: BTreeSet<String> = ["shift.note".to_owned()].into_iter().collect();
        let definition = parse_menu_definition(
            &json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 1,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text", "required": true,
                     "extensionField": "shift.note"}
                ]
            }),
            &approved,
        )
        .unwrap();
        validate_menu_definition(&definition, &approved).unwrap();
        assert!(parse_menu_definition(
            &json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 1,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text",
                     "extensionField": "shift.other"}
                ]
            }),
            &approved,
        )
        .is_err());
    }
}
