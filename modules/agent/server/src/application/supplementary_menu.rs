use crate::domain::menu_impact::{
    MenuHumanDecision, MenuImpact, MenuImpactAssessment, MenuImpactDecision, MenuImpactLevel,
    MenuImpactReason, classify_menu_impact,
};
use crate::domain::supplementary_menu::{MenuDefinition, MenuDefinitionState};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::future::Future;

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

pub trait SupplementaryMenuPorts {
    type Error: From<BusinessError> + Send;

    fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> impl Future<Output = Result<Option<MenuDefinition>, Self::Error>> + Send;

    fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> impl Future<
        Output = Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error>,
    > + Send;

    fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuPublishInput {
    pub draft: Value,
    pub approved_extension_fields: BTreeSet<String>,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
    pub has_publish_permission: bool,
    pub version_in_use: i64,
}

pub async fn publish_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuPublishInput,
) -> Result<MenuPublishGate, P::Error> {
    let draft = parse_menu_definition(&input.draft, &input.approved_extension_fields)?;
    let published = ports
        .published(&draft.id, &draft.company_id)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "MENU_PUBLISH_NO_PUBLISHED_VERSION",
                "Publish a supplementary menu only after a published version exists to classify against.",
            )
        })?;
    let pending = ports.pending_review(&draft.id, &draft.company_id).await?;
    let draft = match pending {
        Some((stored, _)) => {
            if stored != draft {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "MENU_PUBLISH_STORED_DRAFT_MISMATCH",
                    "Publish only the exact stored pending draft; the submitted draft does not match the version under review.",
                )
                .into());
            }
            stored
        }
        None => draft,
    };
    let assessment = classify_menu_impact(&published, &draft);
    let record = assessment.clone().decide(
        input.decision,
        input.actor_id.clone(),
        input.version_in_use,
    );
    let gate = gate_menu_publish(&assessment, &record, input.has_publish_permission);
    match gate.outcome {
        MenuPublishOutcome::Denied => Ok(gate),
        MenuPublishOutcome::RequiresReview => {
            ports.save_pending_review(&draft, &gate).await?;
            Ok(gate)
        }
        MenuPublishOutcome::Allowed => {
            let mut definition = draft;
            definition.state = MenuDefinitionState::Published;
            ports.save_published(&definition, &gate).await?;
            Ok(gate)
        }
    }
}

pub async fn publish_initial_menu_definition<P: SupplementaryMenuPorts>(
    ports: &mut P,
    input: &MenuPublishInput,
) -> Result<MenuPublishGate, P::Error> {
    let draft = parse_menu_definition(&input.draft, &input.approved_extension_fields)?;
    if ports
        .published(&draft.id, &draft.company_id)
        .await?
        .is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MENU_PUBLISH_INITIAL_ALREADY_PUBLISHED",
            "Initial publication applies only when no published version exists; use the diff-path publish for later versions.",
        )
        .into());
    }
    let denied = if input.decision == MenuHumanDecision::PublishDenied {
        Some((
            "MENU_PUBLISH_INITIAL_DENIED",
            "Initial publication was denied by the human decision.",
        ))
    } else if input.decision != MenuHumanDecision::PublishApproved {
        Some((
            "MENU_PUBLISH_INITIAL_AWAITING_DECISION",
            "Initial publication requires an explicit publish-approved human decision.",
        ))
    } else if !input.has_publish_permission {
        Some((
            "MENU_PUBLISH_INITIAL_MISSING_PERMISSION",
            "Initial publication requires publish permission.",
        ))
    } else if !input
        .actor_id
        .as_deref()
        .is_some_and(|actor| !actor.trim().is_empty())
    {
        Some((
            "MENU_PUBLISH_INITIAL_MISSING_ACTOR",
            "Initial publication requires a recorded actor.",
        ))
    } else {
        None
    };
    if let Some((code, message)) = denied {
        return Err(BusinessError::new(FailureKind::Forbidden, code, message).into());
    }
    let gate = MenuPublishGate {
        assessment: MenuImpactAssessment {
            menu_id: draft.id.clone(),
            company_id: draft.company_id.clone(),
            published_version: 0,
            draft_version: draft.version,
            impact: MenuImpact {
                level: MenuImpactLevel::Unknown,
                reasons: vec![MenuImpactReason::InitialPublicationNoBaseline],
            },
        },
        decision: input.decision,
        actor_id: input.actor_id.clone(),
        has_publish_permission: input.has_publish_permission,
        version_in_use: 0,
        outcome: MenuPublishOutcome::Allowed,
        reason: MenuPublishGateReason::ApprovedToPublish,
    };
    let mut definition = draft;
    definition.state = MenuDefinitionState::Published;
    ports.save_published(&definition, &gate).await?;
    Ok(gate)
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

    struct Fake {
        published: Option<MenuDefinition>,
        published_gate: Option<MenuPublishGate>,
        pending: Option<(MenuDefinition, MenuPublishGate)>,
    }

    impl SupplementaryMenuPorts for Fake {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .published
                .clone()
                .filter(|value| value.id == menu_id && value.company_id == company_id))
        }

        async fn pending_review(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(self.pending.clone().filter(|(value, _)| {
                value.id == menu_id && value.company_id == company_id
            }))
        }

        async fn save_pending_review(
            &mut self,
            draft: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.pending = Some((draft.clone(), gate.clone()));
            Ok(())
        }

        async fn save_published(
            &mut self,
            value: &MenuDefinition,
            gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            self.published = Some(value.clone());
            self.published_gate = Some(gate.clone());
            Ok(())
        }
    }

    fn approved_fields() -> BTreeSet<String> {
        ["shift.note".to_owned(), "shift.extra".to_owned()]
            .into_iter()
            .collect()
    }

    fn store() -> Fake {
        Fake {
            published: Some(definition(MenuDefinitionState::Published, 1)),
            published_gate: None,
            pending: None,
        }
    }

    fn publish_input(
        draft: &MenuDefinition,
        decision: MenuHumanDecision,
        actor_id: Option<String>,
        permission: bool,
        version_in_use: i64,
    ) -> MenuPublishInput {
        MenuPublishInput {
            draft: serde_json::to_value(draft).unwrap(),
            approved_extension_fields: approved_fields(),
            decision,
            actor_id,
            has_publish_permission: permission,
            version_in_use,
        }
    }

    fn extra_field() -> MenuField {
        MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        }
    }

    async fn reread_published(fake: &mut Fake) -> MenuDefinition {
        fake.published("menu-shift-record", "company")
            .await
            .unwrap()
            .unwrap()
    }

    async fn reread_pending(
        fake: &mut Fake,
    ) -> Option<(MenuDefinition, MenuPublishGate)> {
        fake.pending_review("menu-shift-record", "company")
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn publish_allowed_low_persists_published_with_record() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Low);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(gate.version_in_use, 1);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift notes");
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Low);
        assert!(record
            .assessment
            .impact
            .contains(crate::domain::menu_impact::MenuImpactReason::TitleChanged));
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.assessment.published_version, 1);
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.version_in_use, 1);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_allowed_medium_persists_published() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 2);
        assert_eq!(saved.fields.len(), 2);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_requires_review_medium_lands_pending_with_record() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.reason, MenuPublishGateReason::AwaitingDecision);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift record");
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending.version, 2);
        assert_eq!(pending.fields.len(), 2);
        assert_eq!(record.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Medium);
        assert!(record
            .assessment
            .impact
            .contains(crate::domain::menu_impact::MenuImpactReason::FieldAdded));
        assert_eq!(record.decision, MenuHumanDecision::Pending);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.assessment.published_version, 1);
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.version_in_use, 1);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_requires_review_unknown_never_allows() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].required = false;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        assert_eq!(gate.reason, MenuPublishGateReason::UnknownImpact);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert!(saved.fields[0].required);
        let (pending, record) = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending.version, 2);
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_denied_variants_persist_nothing() {
        let mut low = definition(MenuDefinitionState::Draft, 2);
        low.title = "Shift notes".to_owned();
        let mut fake = store();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &low,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        let mut fake = store();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &low,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                false,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::MissingPermission);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(reread_published(&mut fake).await.title, "Shift record");
        assert!(reread_pending(&mut fake).await.is_none());
        let mut fake = store();
        for actor in [None, Some(String::new()), Some(" ".to_owned())] {
            let gate = publish_menu_definition(
                &mut fake,
                &publish_input(&low, MenuHumanDecision::PublishApproved, actor, true, 1),
            )
            .await
            .unwrap();
            assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
            assert_eq!(gate.reason, MenuPublishGateReason::MissingActor);
        }
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_identity_mismatch_persists_nothing() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                99,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::IdentityMismatch);
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_high_core_binding_never_persists_even_when_approved() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.storage.collection = "core_shift_records".to_owned();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.storage.collection, "ext_shift_records");
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_invalid_draft_persists_nothing() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields[0].extension_field = "shift.other".to_owned();
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_without_published_version_fails_closed() {
        let mut fake = Fake {
            published: None,
            published_gate: None,
            pending: None,
        };
        let draft = definition(MenuDefinitionState::Draft, 1);
        let error = publish_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_NO_PUBLISHED_VERSION");
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert!(reread_pending(&mut fake).await.is_none());
    }

    fn empty_store() -> Fake {
        Fake {
            published: None,
            published_gate: None,
            pending: None,
        }
    }

    #[tokio::test]
    async fn publish_initial_approved_with_permission_persists_published() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let gate = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.published_version, 0);
        assert_eq!(gate.assessment.draft_version, 1);
        assert_eq!(gate.assessment.menu_id, "menu-shift-record");
        assert_eq!(gate.assessment.company_id, "company");
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(gate
            .assessment
            .impact
            .contains(MenuImpactReason::InitialPublicationNoBaseline));
        assert_eq!(
            MenuImpactReason::InitialPublicationNoBaseline.as_str(),
            "initial-publication-no-baseline"
        );
        assert_eq!(gate.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(gate.actor_id.as_deref(), Some("editor-1"));
        assert!(gate.has_publish_permission);
        assert_eq!(gate.version_in_use, 0);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, "Shift record");
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.published_version, 0);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(record
            .assessment
            .impact
            .contains(MenuImpactReason::InitialPublicationNoBaseline));
        assert_eq!(record.version_in_use, 0);
        assert!(reread_pending(&mut fake).await.is_none());
    }

    #[tokio::test]
    async fn publish_initial_pending_and_sent_for_review_persist_nothing() {
        for decision in [
            MenuHumanDecision::Pending,
            MenuHumanDecision::SentForReview,
        ] {
            let mut fake = empty_store();
            let draft = definition(MenuDefinitionState::Draft, 1);
            let error = publish_initial_menu_definition(
                &mut fake,
                &publish_input(&draft, decision, Some("editor-1".to_owned()), true, 0),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "MENU_PUBLISH_INITIAL_AWAITING_DECISION");
            assert!(fake
                .published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none());
            assert!(reread_pending(&mut fake).await.is_none());
            assert!(fake.published_gate.is_none());
        }
    }

    #[tokio::test]
    async fn publish_initial_denied_persists_nothing() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_INITIAL_DENIED");
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_initial_without_permission_persists_nothing() {
        let mut fake = empty_store();
        let draft = definition(MenuDefinitionState::Draft, 1);
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                false,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_INITIAL_MISSING_PERMISSION");
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_initial_blank_actor_persists_nothing() {
        for actor in [None, Some(String::new()), Some(" ".to_owned())] {
            let mut fake = empty_store();
            let draft = definition(MenuDefinitionState::Draft, 1);
            let error = publish_initial_menu_definition(
                &mut fake,
                &publish_input(&draft, MenuHumanDecision::PublishApproved, actor, true, 0),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "MENU_PUBLISH_INITIAL_MISSING_ACTOR");
            assert!(fake
                .published("menu-shift-record", "company")
                .await
                .unwrap()
                .is_none());
            assert!(reread_pending(&mut fake).await.is_none());
            assert!(fake.published_gate.is_none());
        }
    }

    #[tokio::test]
    async fn publish_initial_with_existing_published_fails_closed() {
        let mut fake = store();
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.title = "Shift notes".to_owned();
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_PUBLISH_INITIAL_ALREADY_PUBLISHED");
        assert_eq!(reread_published(&mut fake).await.version, 1);
        assert_eq!(reread_published(&mut fake).await.title, "Shift record");
        assert!(reread_pending(&mut fake).await.is_none());
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_initial_invalid_draft_persists_nothing() {
        let mut fake = empty_store();
        let mut draft = definition(MenuDefinitionState::Draft, 1);
        draft.fields[0].extension_field = "shift.other".to_owned();
        let error = publish_initial_menu_definition(
            &mut fake,
            &publish_input(
                &draft,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                0,
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(fake
            .published("menu-shift-record", "company")
            .await
            .unwrap()
            .is_none());
        assert!(reread_pending(&mut fake).await.is_none());
    }

    fn medium_draft() -> MenuDefinition {
        let mut draft = definition(MenuDefinitionState::Draft, 2);
        draft.fields.push(extra_field());
        draft
    }

    async fn land_pending(fake: &mut Fake, draft: &MenuDefinition) -> MenuPublishGate {
        let gate = publish_menu_definition(
            fake,
            &publish_input(
                draft,
                MenuHumanDecision::Pending,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::RequiresReview);
        gate
    }

    #[tokio::test]
    async fn publish_with_pending_forged_body_fails_closed_and_persists_nothing() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        assert_eq!(pending_before.0, stored);
        let mut forged_title = stored.clone();
        forged_title.title = "Forged title".to_owned();
        let mut forged_version = stored.clone();
        forged_version.version = 3;
        for forged in [forged_title, forged_version] {
            let error = publish_menu_definition(
                &mut fake,
                &publish_input(
                    &forged,
                    MenuHumanDecision::PublishApproved,
                    Some("editor-1".to_owned()),
                    true,
                    1,
                ),
            )
            .await
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "MENU_PUBLISH_STORED_DRAFT_MISMATCH");
        }
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.title, "Shift record");
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(reread_pending(&mut fake).await.unwrap(), pending_before);
        assert!(fake.published_gate.is_none());
    }

    #[tokio::test]
    async fn publish_with_pending_identical_body_publishes_stored_draft() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishApproved,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Allowed);
        assert_eq!(gate.reason, MenuPublishGateReason::ApprovedToPublish);
        assert_eq!(gate.assessment.published_version, 1);
        assert_eq!(gate.assessment.draft_version, 2);
        assert_eq!(gate.assessment.impact.level, MenuImpactLevel::Medium);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, stored.version);
        assert_eq!(saved.state, MenuDefinitionState::Published);
        assert_eq!(saved.title, stored.title);
        assert_eq!(saved.storage, stored.storage);
        assert_eq!(saved.fields, stored.fields);
        let record = fake.published_gate.clone().unwrap();
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
    }

    #[tokio::test]
    async fn publish_with_pending_denied_decision_leaves_pending_intact() {
        let mut fake = store();
        let stored = medium_draft();
        land_pending(&mut fake, &stored).await;
        let pending_before = reread_pending(&mut fake).await.unwrap();
        let gate = publish_menu_definition(
            &mut fake,
            &publish_input(
                &stored,
                MenuHumanDecision::PublishDenied,
                Some("editor-1".to_owned()),
                true,
                1,
            ),
        )
        .await
        .unwrap();
        assert_eq!(gate.outcome, MenuPublishOutcome::Denied);
        assert_eq!(gate.reason, MenuPublishGateReason::PublishDenied);
        let saved = reread_published(&mut fake).await;
        assert_eq!(saved.version, 1);
        assert_eq!(saved.title, "Shift record");
        assert_eq!(reread_pending(&mut fake).await.unwrap(), pending_before);
        assert!(fake.published_gate.is_none());
    }
}
