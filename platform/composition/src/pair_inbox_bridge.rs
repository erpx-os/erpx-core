use crate::pair_command_transport::PairCommandBackend;
use erpx_collaboration_server::public::pair_outcome_inbox::{
    Actor, Case, OpenCase, ensure_schema, open_case, read_case, record_receipt,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandIntent, CommandReceipt, CommandStatus, CommandTransportOutcome, PairCommandRepository,
    PgFieldSharing, ProjectedField, transport_command_not_found,
};
use erpx_identity_access_server::public::field_sharing_replay::{
    QueuedReplayOutcome, QueuedReplayReport, QueuedReplayTrigger,
};
use erpx_identity_access_server::public::pair_inbox_sync::InboxSyncOutcome;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, UserId};
use std::sync::Arc;

const PAYLOAD_MAX: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseScope {
    pub branch_id: Option<String>,
    pub assignee: UserId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairInboxSync {
    pub command_id: String,
    pub status: CommandStatus,
    pub held: Option<String>,
    pub case: Option<Case>,
}

pub struct PairInboxBridge {
    backend: Arc<PairCommandBackend>,
}

#[derive(Debug)]
struct RecordPlan {
    outcome: &'static str,
    reason: Option<String>,
    at: i64,
}

#[derive(Debug)]
struct Plan {
    open: bool,
    record: Option<RecordPlan>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_INBOX_UNAVAILABLE",
        "The pair outcome Inbox is unavailable.",
    )
}

fn outcome_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_INBOX_OUTCOME_INVALID",
        "The pair command outcome is inconsistent with the stored command.",
    )
}

fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_INBOX_ACTOR_COMPANY_MISMATCH",
        "The actor Company does not match the command Company.",
    )
}

fn pair_mismatch() -> BusinessError {
    BusinessError::invalid(
        "PAIR_INBOX_PAIR_MISMATCH",
        "The stored command belongs to a different pair.",
    )
}

fn payload_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_INBOX_PAYLOAD_INVALID",
        "The pair command payload cannot be stored in an Inbox case.",
    )
}

fn case_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_OUTCOME_CASE_CONFLICT",
        "This command ID already has a different Inbox case.",
    )
}

fn receipt_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAIR_OUTCOME_RECEIPT_CONFLICT",
        "This case already carries different receipt evidence.",
    )
}

fn inbox_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn payload(intent: &CommandIntent) -> Result<String, BusinessError> {
    let mut fields: Vec<&ProjectedField<i64>> = intent.fields.iter().collect();
    fields.sort_by(|left, right| {
        left.key
            .app_id
            .cmp(&right.key.app_id)
            .then_with(|| left.key.module_id.cmp(&right.key.module_id))
            .then_with(|| left.key.record_type.cmp(&right.key.record_type))
            .then_with(|| left.key.field_id.cmp(&right.key.field_id))
    });
    let fields: Vec<serde_json::Value> = fields
        .iter()
        .map(|field| {
            serde_json::json!({
                "app_id": field.key.app_id,
                "field_id": field.key.field_id,
                "masked": field.masked,
                "module_id": field.key.module_id,
                "record_type": field.key.record_type,
                "value": field.value,
            })
        })
        .collect();
    let value = serde_json::json!({
        "command_id": intent.command_id,
        "fields": fields,
        "grant_revision": intent.grant_revision,
        "kind": intent.kind,
        "package_id": intent.package_id,
        "payload_hash": intent.payload_hash,
        "pair_id": intent.pair_id.as_str(),
        "purpose": intent.purpose,
    });
    let text = serde_json::to_string(&value).map_err(|_| payload_invalid())?;
    if text.len() > PAYLOAD_MAX {
        return Err(payload_invalid());
    }
    Ok(text)
}

fn matches(intent: &CommandIntent, receipt: &CommandReceipt) -> bool {
    receipt.command_id == intent.command_id
        && receipt.pair_id == intent.pair_id
        && receipt.package_id == intent.package_id
        && receipt.kind == intent.kind
        && receipt.payload_hash == intent.payload_hash
}

fn check_company(actor: &Actor, intent: &CommandIntent) -> Result<(), BusinessError> {
    if intent.company_id != actor.company {
        return Err(company_mismatch());
    }
    Ok(())
}

fn check_hash(intent: &CommandIntent, outcome_hash: &str) -> Result<(), BusinessError> {
    if intent.payload_hash != outcome_hash {
        return Err(outcome_invalid());
    }
    Ok(())
}

fn check_pair(intent: &CommandIntent, expected: Option<&str>) -> Result<(), BusinessError> {
    if let Some(pair) = expected {
        if intent.pair_id.as_str() != pair {
            return Err(pair_mismatch());
        }
    }
    Ok(())
}

fn plan(
    intent: &CommandIntent,
    status: CommandStatus,
    receipt: Option<&CommandReceipt>,
    held: Option<&str>,
) -> Result<Plan, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(match status {
            CommandStatus::NotYetSent => Plan {
                open: false,
                record: None,
            },
            CommandStatus::AwaitingOutcome | CommandStatus::Conflicted => Plan {
                open: true,
                record: None,
            },
            CommandStatus::Denied | CommandStatus::Partial | CommandStatus::Confirmed => {
                return Err(outcome_invalid());
            }
        });
    };
    if status == CommandStatus::NotYetSent || status == CommandStatus::AwaitingOutcome {
        return Err(outcome_invalid());
    }
    receipt.validate()?;
    if matches(intent, receipt) && receipt.outcome.status() == status {
        if held.is_some() && status == CommandStatus::Confirmed {
            return Ok(Plan {
                open: true,
                record: None,
            });
        }
        return Ok(Plan {
            open: status == CommandStatus::Conflicted,
            record: Some(RecordPlan {
                outcome: receipt.outcome.as_str(),
                reason: receipt.reason.clone(),
                at: receipt.checked_at,
            }),
        });
    }
    Ok(Plan {
        open: true,
        record: Some(RecordPlan {
            outcome: "conflicted",
            reason: receipt
                .reason
                .clone()
                .or_else(|| Some(receipt.outcome.as_str().to_owned())),
            at: receipt.checked_at,
        }),
    })
}

async fn sync_outcome(
    pool: DatabasePool,
    command_id: String,
    status: CommandStatus,
    outcome_hash: String,
    receipt: Option<CommandReceipt>,
    held: Option<String>,
    expected_pair: Option<String>,
    actor: Actor,
    scope: CaseScope,
    now: i64,
) -> Result<Option<Case>, BusinessError> {
    PgUnitOfWork::new(pool)
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let command_id = command_id.clone();
            let outcome_hash = outcome_hash.clone();
            let receipt = receipt.clone();
            let held = held.clone();
            let expected_pair = expected_pair.clone();
            let actor = actor.clone();
            let scope = scope.clone();
            Box::pin(async move {
                let intent = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_command_intent(&command_id).await?
                };
                let Some(intent) = intent else {
                    return Err(transport_command_not_found().into());
                };
                intent.validate()?;
                check_company(&actor, &intent)?;
                check_pair(&intent, expected_pair.as_deref())?;
                check_hash(&intent, &outcome_hash)?;
                let plan = plan(&intent, status, receipt.as_ref(), held.as_deref())?;
                let text = payload(&intent)?;
                ensure_schema(&mut *connection).await?;
                let existing = read_case(&mut *connection, &actor, &command_id).await?;
                if let Some(current) = existing {
                    if current.company_id != intent.company_id.as_str()
                        || current.pair_id != intent.pair_id.as_str()
                        || current.package_id != intent.package_id
                        || current.kind != intent.kind
                        || current.payload != text
                    {
                        return Err(case_conflict().into());
                    }
                    let mut current = current;
                    let mut recorded = false;
                    if let Some(record) = &plan.record {
                        if let Some(outcome) = &current.receipt_outcome {
                            if outcome.as_str() != record.outcome
                                || current.receipt_reason.as_deref() != record.reason.as_deref()
                            {
                                return Err(receipt_conflict().into());
                            }
                        } else {
                            current = record_receipt(
                                &mut *connection,
                                &actor,
                                &command_id,
                                record.outcome,
                                record.reason.as_deref(),
                                record.at,
                            )
                            .await?;
                            recorded = true;
                        }
                    }
                    if !recorded {
                        let assignee = match UserId::new(current.assignee.clone()) {
                            Ok(user) => user,
                            Err(error) => return Err(error.into()),
                        };
                        let touch = OpenCase {
                            command_id: current.command_id.clone(),
                            pair_id: current.pair_id.clone(),
                            branch_id: current.branch_id.clone(),
                            package_id: current.package_id.clone(),
                            kind: current.kind.clone(),
                            payload: current.payload.clone(),
                            sent_at: current.sent_at,
                            queried_at: now,
                            assignee,
                        };
                        current = open_case(&mut *connection, &actor, &touch).await?;
                    }
                    return Ok(Some(current));
                }
                if !plan.open {
                    return Ok(None);
                }
                let open = OpenCase {
                    command_id: command_id.clone(),
                    pair_id: intent.pair_id.as_str().to_owned(),
                    branch_id: scope.branch_id.clone(),
                    package_id: intent.package_id.clone(),
                    kind: intent.kind.clone(),
                    payload: text,
                    sent_at: intent.sent_at.unwrap_or(intent.prepared_at),
                    queried_at: now,
                    assignee: scope.assignee.clone(),
                };
                let case = open_case(&mut *connection, &actor, &open).await?;
                if let Some(record) = &plan.record {
                    let case = record_receipt(
                        &mut *connection,
                        &actor,
                        &command_id,
                        record.outcome,
                        record.reason.as_deref(),
                        record.at,
                    )
                    .await?;
                    return Ok(Some(case));
                }
                Ok(Some(case))
            })
        })
        .await
        .map_err(inbox_business)
}

pub async fn sync_transport_outcome(
    pool: DatabasePool,
    outcome: &CommandTransportOutcome,
    actor: &Actor,
    scope: &CaseScope,
    now: i64,
) -> Result<Option<Case>, BusinessError> {
    sync_outcome(
        pool,
        outcome.command_id.clone(),
        outcome.status,
        outcome.payload_hash.clone(),
        outcome.receipt.clone(),
        outcome.held.clone(),
        None,
        actor.clone(),
        scope.clone(),
        now,
    )
    .await
}

pub async fn sync_replay_outcome(
    pool: DatabasePool,
    outcome: &QueuedReplayOutcome,
    actor: &Actor,
    scope: &CaseScope,
    now: i64,
) -> Result<Option<Case>, BusinessError> {
    sync_outcome(
        pool,
        outcome.command_id.clone(),
        outcome.status,
        outcome.payload_hash.clone(),
        outcome.receipt.clone(),
        outcome.held.clone(),
        None,
        actor.clone(),
        scope.clone(),
        now,
    )
    .await
}

pub async fn sync_replay_report(
    pool: DatabasePool,
    report: &QueuedReplayReport,
    actor: &Actor,
    scope: &CaseScope,
    now: i64,
) -> Result<Vec<PairInboxSync>, BusinessError> {
    let mut syncs = Vec::with_capacity(report.outcomes.len());
    for outcome in &report.outcomes {
        let case = sync_replay_outcome(pool.clone(), outcome, actor, scope, now).await?;
        syncs.push(PairInboxSync {
            command_id: outcome.command_id.clone(),
            status: outcome.status,
            held: outcome.held.clone(),
            case,
        });
    }
    Ok(syncs)
}

impl PairInboxBridge {
    pub fn new(backend: Arc<PairCommandBackend>) -> Self {
        Self { backend }
    }

    pub fn backend(&self) -> &PairCommandBackend {
        &self.backend
    }

    pub async fn verify_and_sync(
        &self,
        pool: DatabasePool,
        pair_id: &str,
        command_id: &str,
        actor: &Actor,
        scope: &CaseScope,
        now: i64,
    ) -> Result<PairInboxSync, BusinessError> {
        let outcome = self
            .backend
            .verify_pair_command(pair_id, command_id, now)
            .await?;
        let held = outcome.held.clone();
        let case = sync_outcome(
            pool,
            outcome.command_id.clone(),
            outcome.status,
            outcome.payload_hash.clone(),
            outcome.receipt.clone(),
            held.clone(),
            Some(pair_id.to_owned()),
            actor.clone(),
            scope.clone(),
            now,
        )
        .await?;
        Ok(PairInboxSync {
            command_id: outcome.command_id,
            status: outcome.status,
            held,
            case,
        })
    }

    pub async fn verify_and_sync_typed(
        &self,
        pool: DatabasePool,
        pair_id: &str,
        command_id: &str,
        actor: &Actor,
        scope: &CaseScope,
        now: i64,
    ) -> Result<(CommandTransportOutcome, InboxSyncOutcome), BusinessError> {
        let outcome = self
            .backend
            .verify_pair_command(pair_id, command_id, now)
            .await?;
        let sync = match sync_outcome(
            pool,
            outcome.command_id.clone(),
            outcome.status,
            outcome.payload_hash.clone(),
            outcome.receipt.clone(),
            outcome.held.clone(),
            Some(pair_id.to_owned()),
            actor.clone(),
            scope.clone(),
            now,
        )
        .await
        {
            Ok(case) => InboxSyncOutcome::synced(&outcome.command_id, case.is_some()),
            Err(error) => InboxSyncOutcome::failed(&outcome.command_id, &error.code),
        };
        Ok((outcome, sync))
    }

    pub async fn replay_and_sync(
        &self,
        pool: DatabasePool,
        pair_id: &str,
        trigger: QueuedReplayTrigger,
        now: i64,
        actor: &Actor,
        scope: &CaseScope,
    ) -> Result<(QueuedReplayReport, Vec<PairInboxSync>), BusinessError> {
        let report = self
            .backend
            .replay_pair_commands(pair_id, trigger, now)
            .await?;
        let syncs = sync_replay_report(pool, &report, actor, scope, now).await?;
        Ok((report, syncs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{FieldSharingKey, ReceiptOutcome};
    use erpx_platform_shared_server::public::{AssignmentId, RecordId};

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "hotel".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        }
    }

    fn intent() -> CommandIntent {
        CommandIntent {
            target: None,
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: "a".repeat(64),
            grant_revision: "b".repeat(64),
            prepared_at: 100,
            sent_at: Some(120),
            fields: vec![ProjectedField {
                key: key(),
                value: 1500,
                masked: false,
            }],
        }
    }

    fn receipt(outcome: ReceiptOutcome) -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-1".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: "a".repeat(64),
            outcome,
            reason: Some("peer_receipt".to_owned()),
            recorded_at: 200,
            checked_at: 200,
        }
    }

    fn actor(company: &str) -> Actor {
        Actor {
            user: UserId::new("user-actor").unwrap(),
            company: CompanyId::new(company).unwrap(),
            assignment: AssignmentId::new("a-actor").unwrap(),
            now: 300,
        }
    }

    #[test]
    fn payload_is_stable_across_times_and_field_order() {
        let first = payload(&intent()).unwrap();
        let mut other = intent();
        other.prepared_at = 999;
        other.sent_at = Some(1000);
        other.fields.push(ProjectedField {
            key: FieldSharingKey {
                app_id: "pos".to_owned(),
                module_id: "hotel".to_owned(),
                record_type: "room_charge".to_owned(),
                field_id: "room_charge.service".to_owned(),
            },
            value: 50,
            masked: true,
        });
        let mut reversed = other.clone();
        reversed.fields.reverse();
        assert_eq!(payload(&other).unwrap(), payload(&reversed).unwrap());
        assert_ne!(first, payload(&other).unwrap());
        let parsed: serde_json::Value = serde_json::from_str(&first).unwrap();
        assert_eq!(parsed["payload_hash"], "a".repeat(64));
        assert_eq!(parsed["kind"], "charge_to_room");
        assert_eq!(parsed["fields"][0]["value"], 1500);
        assert!(serde_json::from_str::<serde_json::Value>(&first).is_ok());
    }

    #[test]
    fn payload_changes_with_amount() {
        let mut changed = intent();
        changed.fields[0].value = 1400;
        assert_ne!(payload(&intent()).unwrap(), payload(&changed).unwrap());
    }

    #[test]
    fn plan_opens_only_unknown_outcomes_without_receipt() {
        let intent = intent();
        let awaiting = plan(&intent, CommandStatus::AwaitingOutcome, None, None).unwrap();
        assert!(awaiting.open);
        assert!(awaiting.record.is_none());
        let conflicted = plan(&intent, CommandStatus::Conflicted, None, None).unwrap();
        assert!(conflicted.open);
        assert!(conflicted.record.is_none());
        let unsent = plan(&intent, CommandStatus::NotYetSent, None, None).unwrap();
        assert!(!unsent.open);
        assert!(unsent.record.is_none());
    }

    #[test]
    fn plan_rejects_terminal_status_without_receipt() {
        let intent = intent();
        for status in [
            CommandStatus::Confirmed,
            CommandStatus::Denied,
            CommandStatus::Partial,
        ] {
            let error = plan(&intent, status, None, None).unwrap_err();
            assert_eq!(error.code, "PAIR_INBOX_OUTCOME_INVALID");
        }
    }

    #[test]
    fn plan_records_matching_receipt_without_opening_case() {
        let intent = intent();
        for outcome in [
            ReceiptOutcome::Confirmed,
            ReceiptOutcome::Denied,
            ReceiptOutcome::Partial,
        ] {
            let found = receipt(outcome);
            let planned = plan(&intent, outcome.status(), Some(&found), None).unwrap();
            assert!(!planned.open);
            let record = planned.record.as_ref().unwrap();
            assert_eq!(record.outcome, outcome.as_str());
            assert_eq!(record.reason.as_deref(), Some("peer_receipt"));
            assert_eq!(record.at, 200);
        }
    }

    #[test]
    fn plan_records_mismatched_receipt_as_conflicted() {
        let intent = intent();
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.payload_hash = "c".repeat(64);
        let planned = plan(&intent, CommandStatus::Conflicted, Some(&drifted), None).unwrap();
        assert!(planned.open);
        let record = planned.record.as_ref().unwrap();
        assert_eq!(record.outcome, "conflicted");
        assert_eq!(record.reason.as_deref(), Some("peer_receipt"));
        assert_eq!(record.at, 200);
        let mut wrong_status = receipt(ReceiptOutcome::Denied);
        let planned = plan(&intent, CommandStatus::Confirmed, Some(&wrong_status), None).unwrap();
        assert!(planned.open);
        assert_eq!(planned.record.as_ref().unwrap().outcome, "conflicted");
        wrong_status.reason = None;
        let planned = plan(&intent, CommandStatus::Conflicted, Some(&wrong_status), None).unwrap();
        assert_eq!(
            planned.record.as_ref().unwrap().reason.as_deref(),
            Some("denied")
        );
    }

    #[test]
    fn plan_rejects_receipt_on_unknown_status_and_invalid_receipt() {
        let intent = intent();
        let found = receipt(ReceiptOutcome::Confirmed);
        for status in [CommandStatus::AwaitingOutcome, CommandStatus::NotYetSent] {
            let error = plan(&intent, status, Some(&found), None).unwrap_err();
            assert_eq!(error.code, "PAIR_INBOX_OUTCOME_INVALID");
        }
        let mut invalid = receipt(ReceiptOutcome::Confirmed);
        invalid.checked_at = 100;
        assert!(plan(&intent, CommandStatus::Confirmed, Some(&invalid), None).is_err());
    }

    #[test]
    fn plan_held_confirmed_opens_without_recording() {
        let intent = intent();
        let found = receipt(ReceiptOutcome::Confirmed);
        let planned = plan(
            &intent,
            CommandStatus::Confirmed,
            Some(&found),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(planned.open);
        assert!(planned.record.is_none());
        let unheld = plan(&intent, CommandStatus::Confirmed, Some(&found), None).unwrap();
        assert!(!unheld.open);
        assert_eq!(unheld.record.as_ref().unwrap().outcome, "confirmed");
        assert_eq!(unheld.record.as_ref().unwrap().at, 200);
    }

    #[test]
    fn plan_held_denied_still_records_denied() {
        let intent = intent();
        let found = receipt(ReceiptOutcome::Denied);
        let planned = plan(
            &intent,
            CommandStatus::Denied,
            Some(&found),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(!planned.open);
        let record = planned.record.as_ref().unwrap();
        assert_eq!(record.outcome, "denied");
        assert_eq!(record.reason.as_deref(), Some("peer_receipt"));
        assert_eq!(record.at, 200);
    }

    #[test]
    fn plan_held_mismatched_receipt_stays_conflicted() {
        let intent = intent();
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.payload_hash = "c".repeat(64);
        let planned = plan(
            &intent,
            CommandStatus::Conflicted,
            Some(&drifted),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(planned.open);
        let record = planned.record.as_ref().unwrap();
        assert_eq!(record.outcome, "conflicted");
        assert_eq!(record.reason.as_deref(), Some("peer_receipt"));
        assert_eq!(record.at, 200);
    }

    #[test]
    fn matches_requires_full_receipt_identity() {
        let intent = intent();
        assert!(matches(&intent, &receipt(ReceiptOutcome::Confirmed)));
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.command_id = "cmd-2".to_owned();
        assert!(!matches(&intent, &drifted));
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.pair_id = RecordId::new("pair-2").unwrap();
        assert!(!matches(&intent, &drifted));
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.package_id = "pms".to_owned();
        assert!(!matches(&intent, &drifted));
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.kind = "other_kind".to_owned();
        assert!(!matches(&intent, &drifted));
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.payload_hash = "c".repeat(64);
        assert!(!matches(&intent, &drifted));
    }

    #[test]
    fn checks_pin_actor_company_pair_and_payload_hash() {
        let intent = intent();
        assert!(check_company(&actor("company-1"), &intent).is_ok());
        let error = check_company(&actor("company-2"), &intent).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PAIR_INBOX_ACTOR_COMPANY_MISMATCH");
        assert!(check_pair(&intent, Some("pair-1")).is_ok());
        assert!(check_pair(&intent, None).is_ok());
        assert_eq!(
            check_pair(&intent, Some("pair-2")).unwrap_err().code,
            "PAIR_INBOX_PAIR_MISMATCH"
        );
        assert!(check_hash(&intent, &"a".repeat(64)).is_ok());
        assert_eq!(
            check_hash(&intent, &"c".repeat(64)).unwrap_err().code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
    }

    #[test]
    fn error_shapes_are_exact() {
        let error = unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PAIR_INBOX_UNAVAILABLE");
        let error = case_conflict();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_OUTCOME_CASE_CONFLICT");
        let error = receipt_conflict();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_OUTCOME_RECEIPT_CONFLICT");
        let error = inbox_business(PgTransactionError::Business(outcome_invalid()));
        assert_eq!(error.code, "PAIR_INBOX_OUTCOME_INVALID");
    }
}
