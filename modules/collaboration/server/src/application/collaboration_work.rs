//! A Collaboration mutation runs inside the caller's one retained owner unit.
use crate::domain::collaboration_work::{
    AuthorizedActor, CardAction, Change, CurrentCard, CurrentRelation, OwnerPlan, Receipt,
    WriterPartition, authorize_card_change, card_partition, js_trim, relation_partition,
    relation_sources, validate_text,
};
use erpx_platform_shared_server::public::record_source_contract::{
    SourceKind, SourceRecord, SourceReference,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;

/// Owner-supplied display facts for one resolved source. The title may be
/// omitted because [`CollaborationSourcePort::prepare`] already returns it;
/// the destination is only known to the source owner.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SourcePresentation {
    pub title: Option<String>,
    pub href: Option<String>,
}
/// Collaboration owns this port; composition delegates it to Records and the source owner.
pub trait CollaborationSourcePort: Send {
    type Error: From<BusinessError> + Send;
    type Witness: Send;
    fn prepare(
        &mut self,
        source: &SourceReference,
    ) -> impl Future<Output = Result<(SourceRecord, Self::Witness), Self::Error>> + Send;
    /// Connection-carrying variant for ports that resolve through the caller's
    /// serializable transaction. Ports that own their handle keep the default.
    fn prepare_with<'a>(
        &'a mut self,
        _connection: &'a mut sqlx::PgConnection,
        source: &'a SourceReference,
    ) -> impl Future<Output = Result<(SourceRecord, Self::Witness), Self::Error>> + Send {
        self.prepare(source)
    }
    fn require_current(
        &mut self,
        witness: &Self::Witness,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Connection-carrying revalidation for ports that must recheck the owner
    /// row on the caller's transaction before commit.
    fn require_current_with<'a>(
        &'a mut self,
        _connection: &'a mut sqlx::PgConnection,
        witness: &'a Self::Witness,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        self.require_current(witness)
    }
    /// Additive display-only hook. The default keeps every existing implementor
    /// compiling and defers the destination to the prepared record title.
    fn present(
        &mut self,
        _source: &SourceReference,
    ) -> impl Future<Output = Result<SourcePresentation, Self::Error>> + Send {
        async { Ok(SourcePresentation::default()) }
    }
}
struct PreparedSource<W> {
    record: SourceRecord,
    witness: W,
}
impl<W> PreparedSource<W> {
    async fn require_current<P: CollaborationSourcePort<Witness = W>>(
        &self,
        port: &mut P,
    ) -> Result<(), P::Error> {
        port.require_current(&self.witness).await
    }
}
pub trait CollaborationUnit: CollaborationSourcePort {
    /// Must establish current records.write, Collaboration module and selected IAM.
    fn authorize(&mut self) -> impl Future<Output = Result<AuthorizedActor, Self::Error>> + Send;
    fn replay(
        &mut self,
        change: &Change,
    ) -> impl Future<Output = Result<Option<Receipt>, Self::Error>> + Send;
    fn relation(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<CurrentRelation, Self::Error>> + Send;
    fn card(&mut self, id: &str) -> impl Future<Output = Result<CurrentCard, Self::Error>> + Send;
    /// Stage owner rows, notices, events, ledger/audit/outbox; never commit here.
    fn apply(
        &mut self,
        actor: &AuthorizedActor,
        plan: OwnerPlan,
    ) -> impl Future<Output = Result<Receipt, Self::Error>> + Send;
    /// Flush deferred database constraints and owner effects before currentness.
    fn flush_deferred(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Revalidate the complete selected IAM and all Collaboration-owned witnesses.
    fn require_unit_current(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COLLABORATION_INPUT_INVALID",
        "Provide a valid collaboration value.",
    )
}
/// Largest integer the retained JS number contract carries exactly; the wire
/// decoder and owner receipt planner enforce the same bound.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
fn safe_positive(value: i64) -> bool {
    (1..=MAX_SAFE_INTEGER).contains(&value)
}
async fn source<P: CollaborationUnit>(
    p: &mut P,
    a: &AuthorizedActor,
    r: &SourceReference,
) -> Result<PreparedSource<P::Witness>, P::Error> {
    if r.id.is_empty() {
        return Err(invalid().into());
    }
    if !matches!(
        r.kind,
        SourceKind::FieldServiceOrder | SourceKind::SupportTicket
    ) {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "COLLABORATION_NATIVE_SOURCE_UNSUPPORTED",
            "This source is not part of the native Collaboration capability.",
        )
        .into());
    }
    let (record, witness) = p.prepare(r).await?;
    if record.kind != r.kind || record.id != r.id || record.company_id != a.company_id {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "SOURCE_RECORD_NOT_FOUND",
            "Source record is unavailable in this work scope.",
        )
        .into());
    }
    if r.expected_version.is_some_and(|v| v != record.version) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "SOURCE_RECORD_CHANGED",
            "The source version changed. Reload its owning workspace before handing it off.",
        )
        .into());
    }
    Ok(PreparedSource { record, witness })
}
/// No transaction is opened or committed here. All reads, effects and retained
/// witnesses must use the same caller-owned serializable transaction.
pub async fn execute<P: CollaborationUnit>(p: &mut P, change: Change) -> Result<Receipt, P::Error> {
    let actor = p.authorize().await?;
    let reason = match &change {
        Change::CreateRelation { reason, .. }
        | Change::RemoveRelation { reason, .. }
        | Change::CreateCard { reason, .. }
        | Change::ChangeCard { reason, .. } => reason,
    };
    validate_text(reason, 3, 3000)?;
    // Schema fields validate before the replay lookup, as in the retained
    // command parsers; only stored-row classification waits for the loads.
    match &change {
        Change::CreateRelation { left, right, .. } => {
            if left.id.is_empty() || right.id.is_empty() {
                return Err(invalid().into());
            }
        }
        Change::RemoveRelation {
            expected_version, ..
        } => {
            if !safe_positive(*expected_version) {
                return Err(invalid().into());
            }
        }
        Change::CreateCard {
            source,
            title,
            owner_id,
            due_at,
            ..
        } => {
            validate_text(title, 3, 160)?;
            if owner_id.is_empty() || !safe_positive(*due_at) || source.id.is_empty() {
                return Err(invalid().into());
            }
        }
        Change::ChangeCard {
            expected_version,
            action,
            owner_id,
            due_at,
            evidence,
            ..
        } => {
            if !safe_positive(*expected_version) {
                return Err(invalid().into());
            }
            match action {
                CardAction::Complete => {
                    validate_text(evidence.as_deref().ok_or_else(invalid)?, 3, 4000)?
                }
                CardAction::Reassign => {
                    if owner_id.as_deref().is_none_or(str::is_empty)
                        || due_at.is_none_or(|n| !safe_positive(n))
                    {
                        return Err(invalid().into());
                    }
                }
                CardAction::Cancel => {}
            }
        }
    }
    let supported = match &change {
        Change::CreateRelation { left, right, .. } => {
            relation_partition(left.kind, right.kind) == WriterPartition::NativeField
        }
        Change::CreateCard { source, .. } => {
            card_partition(source.kind) == WriterPartition::NativeField
        }
        // Existing records must be classified from their immutable stored source.
        Change::RemoveRelation { .. } | Change::ChangeCard { .. } => true,
    };
    if !supported {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "COLLABORATION_NATIVE_SOURCE_UNSUPPORTED",
            "This source is not part of the native Collaboration capability.",
        )
        .into());
    }
    let prior = p.replay(&change).await?;
    let (plan, guards) = match &change {
        Change::CreateRelation {
            left,
            right,
            relation,
            reason,
        } => {
            let l = source(p, &actor, left).await?;
            let r = source(p, &actor, right).await?;
            let (left, right) = relation_sources(l.record.clone(), r.record.clone(), *relation)?;
            (
                OwnerPlan::CreateRelation {
                    left,
                    right,
                    relation: *relation,
                    reason: js_trim(reason).into(),
                },
                vec![l, r],
            )
        }
        Change::RemoveRelation {
            id,
            expected_version,
            reason,
        } => {
            let current = p.relation(id).await?;
            if relation_partition(current.left.kind, current.right.kind)
                != WriterPartition::NativeField
            {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "COLLABORATION_NATIVE_SOURCE_UNSUPPORTED",
                    "This stored record belongs to another Collaboration capability.",
                )
                .into());
            }
            let l = source(p, &actor, &current.left).await?;
            let r = source(p, &actor, &current.right).await?;
            if prior.is_none() && (!current.active || current.version != *expected_version) {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RECORD_RELATION_CHANGED",
                    "Refresh the relation.",
                )
                .into());
            }
            (
                OwnerPlan::RemoveRelation {
                    current,
                    reason: reason.clone(),
                },
                vec![l, r],
            )
        }
        Change::CreateCard {
            source: reference,
            title,
            owner_id,
            due_at,
            reason,
        } => {
            let s = source(p, &actor, reference).await?;
            (
                OwnerPlan::CreateCard {
                    source: s.record.clone(),
                    title: js_trim(title).into(),
                    owner_id: owner_id.clone(),
                    due_at: *due_at,
                    reason: js_trim(reason).into(),
                },
                vec![s],
            )
        }
        Change::ChangeCard {
            id,
            expected_version,
            action,
            owner_id,
            due_at,
            evidence,
            reason,
        } => {
            let current = p.card(id).await?;
            if card_partition(current.source.kind) != WriterPartition::NativeField {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "COLLABORATION_NATIVE_SOURCE_UNSUPPORTED",
                    "This stored record belongs to another Collaboration capability.",
                )
                .into());
            }
            let s = source(p, &actor, &current.source).await?;
            if prior.is_none() {
                authorize_card_change(&actor, &current, *action, *expected_version)?;
            }
            (
                OwnerPlan::ChangeCard {
                    current,
                    action: *action,
                    owner_id: if *action == CardAction::Reassign {
                        owner_id.clone()
                    } else {
                        None
                    },
                    due_at: if *action == CardAction::Reassign {
                        *due_at
                    } else {
                        None
                    },
                    evidence: if *action == CardAction::Complete {
                        evidence.as_ref().map(|v| js_trim(v).into())
                    } else {
                        None
                    },
                    reason: js_trim(reason).into(),
                },
                vec![s],
            )
        }
    };
    let result = match prior {
        Some(receipt) => receipt,
        None => p.apply(&actor, plan).await?,
    };
    p.flush_deferred().await?;
    for guard in &guards {
        guard.require_current(p).await?;
    }
    p.require_unit_current().await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::collaboration_work::RelationKind;

    struct FakeUnit {
        steps: Vec<&'static str>,
        actor: AuthorizedActor,
        replay: Option<Receipt>,
        relation: CurrentRelation,
        card: CurrentCard,
        foreign_company: bool,
        applied: Option<OwnerPlan>,
    }
    impl CollaborationSourcePort for FakeUnit {
        type Error = BusinessError;
        type Witness = String;
        async fn prepare(
            &mut self,
            r: &SourceReference,
        ) -> Result<(SourceRecord, String), BusinessError> {
            self.steps.push("source");
            Ok((
                SourceRecord {
                    kind: r.kind,
                    id: r.id.clone(),
                    company_id: if self.foreign_company {
                        "other-company".into()
                    } else {
                        self.actor.company_id.clone()
                    },
                    branch_id: None,
                    department_id: None,
                    version: 3,
                    title: "Source title".into(),
                    status: "open".into(),
                },
                r.id.clone(),
            ))
        }
        async fn require_current(&mut self, _: &String) -> Result<(), BusinessError> {
            self.steps.push("current");
            Ok(())
        }
    }
    impl CollaborationUnit for FakeUnit {
        async fn authorize(&mut self) -> Result<AuthorizedActor, BusinessError> {
            self.steps.push("authorize");
            Ok(self.actor.clone())
        }
        async fn replay(&mut self, _: &Change) -> Result<Option<Receipt>, BusinessError> {
            self.steps.push("replay");
            Ok(self.replay.clone())
        }
        async fn relation(&mut self, _: &str) -> Result<CurrentRelation, BusinessError> {
            self.steps.push("relation");
            Ok(self.relation.clone())
        }
        async fn card(&mut self, _: &str) -> Result<CurrentCard, BusinessError> {
            self.steps.push("card");
            Ok(self.card.clone())
        }
        async fn apply(
            &mut self,
            _: &AuthorizedActor,
            plan: OwnerPlan,
        ) -> Result<Receipt, BusinessError> {
            self.steps.push("apply");
            self.applied = Some(plan);
            Ok(Receipt {
                id: "applied-receipt".into(),
                version: 9,
                status: "active",
            })
        }
        async fn flush_deferred(&mut self) -> Result<(), BusinessError> {
            self.steps.push("flush");
            Ok(())
        }
        async fn require_unit_current(&mut self) -> Result<(), BusinessError> {
            self.steps.push("authority");
            Ok(())
        }
    }
    fn field(id: &str) -> SourceReference {
        SourceReference {
            kind: SourceKind::FieldServiceOrder,
            id: id.into(),
            expected_version: None,
        }
    }
    fn ticket(id: &str) -> SourceReference {
        SourceReference {
            kind: SourceKind::SupportTicket,
            id: id.into(),
            expected_version: None,
        }
    }
    fn prepared(id: &str) -> SourceRecord {
        SourceRecord {
            kind: SourceKind::FieldServiceOrder,
            id: id.into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            version: 3,
            title: "Source title".into(),
            status: "open".into(),
        }
    }
    fn unit() -> FakeUnit {
        FakeUnit {
            steps: vec![],
            actor: AuthorizedActor {
                user_id: "actor-1".into(),
                company_id: "company-1".into(),
                can_review: false,
            },
            replay: None,
            relation: CurrentRelation {
                id: "rel-1".into(),
                version: 1,
                active: true,
                left: field("left-1"),
                right: field("right-1"),
            },
            card: CurrentCard {
                id: "card-1".into(),
                version: 1,
                open: true,
                owner_id: "actor-1".into(),
                due_at: 1234,
                owner_eligible: true,
                source: field("field-1"),
            },
            foreign_company: false,
            applied: None,
        }
    }
    fn retained() -> Receipt {
        Receipt {
            id: "retained".into(),
            version: 2,
            status: "removed",
        }
    }

    #[tokio::test]
    async fn create_relation_trims_reason_and_applies_in_step_order() {
        let mut u = unit();
        let receipt = execute(
            &mut u,
            Change::CreateRelation {
                left: field("zebra"),
                right: field("alpha"),
                relation: RelationKind::Blocks,
                reason: "  reviewed case  ".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.id, "applied-receipt");
        assert_eq!(
            u.applied,
            Some(OwnerPlan::CreateRelation {
                left: prepared("zebra"),
                right: prepared("alpha"),
                relation: RelationKind::Blocks,
                reason: "reviewed case".into(),
            })
        );
        assert_eq!(
            u.steps,
            [
                "authorize", "replay", "source", "source", "apply", "flush", "current",
                "current", "authority"
            ]
        );
    }

    #[tokio::test]
    async fn create_related_relation_swaps_into_canonical_order() {
        let mut u = unit();
        execute(
            &mut u,
            Change::CreateRelation {
                left: field("zebra"),
                right: field("alpha"),
                relation: RelationKind::Related,
                reason: "same customer".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            u.applied,
            Some(OwnerPlan::CreateRelation {
                left: prepared("alpha"),
                right: prepared("zebra"),
                relation: RelationKind::Related,
                reason: "same customer".into(),
            })
        );
    }

    #[tokio::test]
    async fn create_relation_empty_source_id_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::CreateRelation {
                left: field("one"),
                right: field(""),
                relation: RelationKind::Related,
                reason: "reviewed case".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn create_relation_to_itself_fails_after_sources_without_apply() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::CreateRelation {
                left: field("same"),
                right: field("same"),
                relation: RelationKind::Blocks,
                reason: "reviewed case".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_SELF_RELATION");
        assert_eq!(u.steps, ["authorize", "replay", "source", "source"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn create_card_trims_title_and_reason() {
        let mut u = unit();
        execute(
            &mut u,
            Change::CreateCard {
                source: field("field-1"),
                title: "  Call the customer  ".into(),
                owner_id: "owner-2".into(),
                due_at: 1730000000000,
                reason: "  follow up soon  ".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            u.applied,
            Some(OwnerPlan::CreateCard {
                source: prepared("field-1"),
                title: "Call the customer".into(),
                owner_id: "owner-2".into(),
                due_at: 1730000000000,
                reason: "follow up soon".into(),
            })
        );
        assert_eq!(
            u.steps,
            [
                "authorize", "replay", "source", "apply", "flush", "current", "authority"
            ]
        );
    }

    #[tokio::test]
    async fn create_card_short_title_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::CreateCard {
                source: field("field-1"),
                title: "ab".into(),
                owner_id: "owner-2".into(),
                due_at: 1730000000000,
                reason: "follow up soon".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn create_card_due_at_beyond_safe_integer_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::CreateCard {
                source: field("field-1"),
                title: "Call the customer".into(),
                owner_id: "owner-2".into(),
                due_at: 9_007_199_254_740_992,
                reason: "follow up soon".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn create_card_invalid_title_precedes_native_partition() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::CreateCard {
                source: ticket("ticket-1"),
                title: "ab".into(),
                owner_id: "owner-2".into(),
                due_at: 1730000000000,
                reason: "follow up soon".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn remove_relation_stale_version_conflicts_without_apply() {
        let mut u = unit();
        u.relation.version = 2;
        let error = execute(
            &mut u,
            Change::RemoveRelation {
                id: "rel-1".into(),
                expected_version: 1,
                reason: "no longer related".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "RECORD_RELATION_CHANGED");
        assert_eq!(
            u.steps,
            ["authorize", "replay", "relation", "source", "source"]
        );
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn remove_relation_replay_skips_version_check_but_revalidates() {
        let mut u = unit();
        u.replay = Some(retained());
        u.relation.version = 2;
        let receipt = execute(
            &mut u,
            Change::RemoveRelation {
                id: "rel-1".into(),
                expected_version: 1,
                reason: "  no longer related  ".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt, retained());
        assert_eq!(u.applied, None);
        assert_eq!(
            u.steps,
            [
                "authorize", "replay", "relation", "source", "source", "flush", "current",
                "current", "authority"
            ]
        );
    }

    #[tokio::test]
    async fn remove_relation_expected_beyond_safe_integer_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::RemoveRelation {
                id: "rel-1".into(),
                expected_version: 9_007_199_254_740_992,
                reason: "no longer related".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_complete_short_evidence_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Complete,
                owner_id: None,
                due_at: None,
                evidence: Some("ab".into()),
                reason: "work finished".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_reassign_without_due_fails_before_replay() {
        let mut u = unit();
        u.actor.can_review = true;
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Reassign,
                owner_id: Some("next-owner".into()),
                due_at: None,
                evidence: None,
                reason: "owner unavailable".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_zero_expected_version_fails_before_replay() {
        let mut u = unit();
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 0,
                action: CardAction::Cancel,
                owner_id: None,
                due_at: None,
                evidence: None,
                reason: "created in error".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_INPUT_INVALID");
        assert_eq!(u.steps, ["authorize"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_complete_by_other_owner_is_forbidden() {
        let mut u = unit();
        u.card.owner_id = "other-owner".into();
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Complete,
                owner_id: None,
                due_at: None,
                evidence: Some("visit evidence recorded".into()),
                reason: "work finished".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ACTION_CARD_OWNER_REQUIRED");
        assert_eq!(u.steps, ["authorize", "replay", "card", "source"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_complete_on_closed_card_reports_state_changed() {
        let mut u = unit();
        u.card.open = false;
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Complete,
                owner_id: None,
                due_at: None,
                evidence: Some("visit evidence recorded".into()),
                reason: "work finished".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ACTION_CARD_STATE_CHANGED");
        assert_eq!(u.steps, ["authorize", "replay", "card", "source"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn change_card_replay_skips_owner_and_state_checks() {
        let mut u = unit();
        u.replay = Some(retained());
        u.card.open = false;
        u.card.owner_id = "other-owner".into();
        let receipt = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Complete,
                owner_id: None,
                due_at: None,
                evidence: Some("visit evidence recorded".into()),
                reason: "work finished".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt, retained());
        assert_eq!(u.applied, None);
        assert_eq!(
            u.steps,
            [
                "authorize", "replay", "card", "source", "flush", "current", "authority"
            ]
        );
    }

    #[tokio::test]
    async fn foreign_company_source_is_not_found() {
        let mut u = unit();
        u.foreign_company = true;
        let error = execute(
            &mut u,
            Change::CreateCard {
                source: field("field-1"),
                title: "Call the customer".into(),
                owner_id: "owner-2".into(),
                due_at: 1730000000000,
                reason: "follow up soon".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SOURCE_RECORD_NOT_FOUND");
        assert_eq!(u.steps, ["authorize", "replay", "source"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn stored_card_with_legacy_source_is_unsupported_before_prepare() {
        let mut u = unit();
        u.card.source = ticket("ticket-1");
        let error = execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Cancel,
                owner_id: None,
                due_at: None,
                evidence: None,
                reason: "created in error".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COLLABORATION_NATIVE_SOURCE_UNSUPPORTED");
        assert_eq!(u.steps, ["authorize", "replay", "card"]);
        assert_eq!(u.applied, None);
    }

    #[tokio::test]
    async fn reassign_keeps_only_reassign_fields_in_the_plan() {
        let mut u = unit();
        u.actor.can_review = true;
        execute(
            &mut u,
            Change::ChangeCard {
                id: "card-1".into(),
                expected_version: 1,
                action: CardAction::Reassign,
                owner_id: Some("next-owner".into()),
                due_at: Some(555),
                evidence: Some("ignored evidence text".into()),
                reason: "  owner unavailable  ".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            u.applied,
            Some(OwnerPlan::ChangeCard {
                current: CurrentCard {
                    id: "card-1".into(),
                    version: 1,
                    open: true,
                    owner_id: "actor-1".into(),
                    due_at: 1234,
                    owner_eligible: true,
                    source: field("field-1"),
                },
                action: CardAction::Reassign,
                owner_id: Some("next-owner".into()),
                due_at: Some(555),
                evidence: None,
                reason: "owner unavailable".into(),
            })
        );
        assert_eq!(
            u.steps,
            [
                "authorize", "replay", "card", "source", "apply", "flush", "current",
                "authority"
            ]
        );
    }
}
