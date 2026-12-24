use crate::pair_command_transport::PairCommandBackend;
use erpx_collaboration_server::public::pair_outcome_inbox::{
    Actor, Case, OpenCase, ensure_schema, open_case, read_case, record_receipt,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandIntent, CommandReceipt, CommandStatus, CommandTransportOutcome,
    FieldClass, FieldRevocationTombstone, FieldSharingKey, FieldSharingPolicy, InstallationPair,
    PairAppGrant,
    PairAppGrantState, PairCommandRepository, PairDirection, PgFieldSharing, ProjectedField,
    RevocationScope, SharingDisposition, transport_command_not_found,
    validate_revocation_tombstones,
};
use erpx_identity_access_server::public::field_sharing_replay::{
    QueuedReplayOutcome, QueuedReplayReport, QueuedReplayTrigger,
};
use erpx_identity_access_server::public::pair_inbox_sync::{
    InboxSyncOutcome, OfflineDisposition, OfflineSyncFacts, RevocationFacts,
    classify_offline_inbox_sync, offline_disposition, revocation_blocks,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, UserId};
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
    held_confirmed: bool,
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

fn facts_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_INBOX_FACTS_INVALID",
        "The persisted pair rights cannot establish offline facts for this command.",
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

fn receipt_matches(case: &Case, record: &RecordPlan) -> bool {
    case.receipt_outcome.as_deref() == Some(record.outcome)
        && case.receipt_reason.as_deref() == record.reason.as_deref()
        && case.receipt_at == Some(record.at)
}

fn settled_repeat(case: &Case, record: &RecordPlan) -> bool {
    let Some(outcome) = case.receipt_outcome.as_deref() else {
        return false;
    };
    let Some(at) = case.receipt_at else {
        return false;
    };
    (outcome == record.outcome && case.receipt_reason.as_deref() == record.reason.as_deref())
        || (outcome == "confirmed" && record.at < at)
}

fn closes_conflicted(case: &Case, record: &RecordPlan) -> bool {
    case.receipt_outcome.as_deref() == Some("conflicted")
        && record.outcome == "confirmed"
        && case.receipt_at.is_some_and(|at| record.at >= at)
}

fn settled_conflict(case: &Case, record: &RecordPlan) -> bool {
    case.receipt_outcome.is_some()
        && (closes_conflicted(case, record)
            || (!receipt_matches(case, record) && !settled_repeat(case, record)))
}

fn same_case(case: &Case, intent: &CommandIntent, text: &str) -> bool {
    case.command_id == intent.command_id
        && case.company_id == intent.company_id.as_str()
        && case.pair_id == intent.pair_id.as_str()
        && case.package_id == intent.package_id
        && case.kind == intent.kind
        && case.payload == text
}

fn scope_matches(scope: &CaseScope, case: &Case) -> bool {
    case.branch_id == scope.branch_id && case.assignee == scope.assignee.as_str()
}

fn may_touch(plan: &Plan, case: &Case, actor: &Actor, intent: &CommandIntent) -> bool {
    case.company_id == actor.company.as_str()
        && case.company_id == intent.company_id.as_str()
        && plan.open
        && plan.record.is_none()
        && (case.receipt_outcome.is_none()
            || (plan.held_confirmed && case.receipt_outcome.as_deref() == Some("confirmed")))
}

fn retry_case(plan: &Plan, case: &Case, actor: &Actor, intent: &CommandIntent) -> Option<Case> {
    if case.company_id != actor.company.as_str()
        || case.company_id != intent.company_id.as_str()
        || !plan.open
    {
        return None;
    }
    Some(case.clone())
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

#[derive(Debug)]
struct LiveOutcome {
    facts: Option<OfflineSyncFacts>,
    facts_code: Option<&'static str>,
    case: Option<Case>,
    opened: bool,
}

fn opened_case(opened: bool, case: Option<Case>) -> Option<Case> {
    if opened { case } else { None }
}

fn recorded_first(plan: &Plan, case: &Case) -> bool {
    plan.record.is_some() && case.receipt_outcome.is_none()
}

fn held_escalates(plan: &Plan, case: &Case) -> bool {
    plan.held_confirmed
        && (case.receipt_outcome.is_none()
            || case.receipt_outcome.as_deref() == Some("confirmed"))
}

fn offline_facts(
    intent: &CommandIntent,
    pair: &InstallationPair,
    policies: &[FieldSharingPolicy],
    grants: &[PairAppGrant],
    tombstones: &[FieldRevocationTombstone],
    now: i64,
) -> Result<OfflineSyncFacts, BusinessError> {
    intent.validate().map_err(|_| facts_invalid())?;
    if pair.id != intent.pair_id || pair.company_id != intent.company_id {
        return Err(facts_invalid());
    }
    for policy in policies {
        if policy.pair_id != pair.id {
            return Err(facts_invalid());
        }
    }
    for grant in grants {
        if grant.pair_id != pair.id {
            return Err(facts_invalid());
        }
    }
    for tombstone in tombstones {
        if tombstone.pair_id != pair.id {
            return Err(facts_invalid());
        }
    }
    validate_revocation_tombstones(tombstones).map_err(|_| facts_invalid())?;
    let mut grant_matches = grants
        .iter()
        .filter(|grant| grant.package_id == intent.package_id);
    let grant = grant_matches.next();
    if grant_matches.next().is_some() {
        return Err(facts_invalid());
    }
    if let Some(grant) = grant {
        grant.validate().map_err(|_| facts_invalid())?;
    }
    let grant_ok = grant.is_some_and(|grant| {
        grant.state == PairAppGrantState::Active
            && grant.grant_revision == intent.grant_revision
            && (grant.directions.contains(&PairDirection::Transact)
                || grant.directions.contains(&PairDirection::Send))
    });
    let pair_ok = pair.require_active().is_ok()
        && pair.initiator_company_id == pair.company_id
        && pair.peer_company_id == pair.company_id
        && pair.expires_at.is_none_or(|expiry| now < expiry);
    let pair_deny = if pair_ok {
        None
    } else {
        pair.terminal_at.or(pair.expires_at)
    };
    let mut keys: Vec<&FieldSharingKey> = Vec::new();
    for field in &intent.fields {
        if !keys.contains(&&field.key) {
            keys.push(&field.key);
        }
    }
    let mut matched: Vec<&FieldSharingPolicy> = Vec::new();
    let mut missing = false;
    let mut until_open = false;
    let mut from: Option<i64> = None;
    let mut until: Option<i64> = None;
    let mut known_version: i64 = 0;
    let mut all_current = true;
    let mut deny: Vec<i64> = Vec::new();
    for key in keys.iter().copied() {
        let mut found = policies.iter().filter(|policy| policy.key() == *key);
        let Some(policy) = found.next() else {
            missing = true;
            all_current = false;
            continue;
        };
        if found.next().is_some() {
            return Err(facts_invalid());
        }
        policy.validate().map_err(|_| facts_invalid())?;
        matched.push(policy);
        known_version = known_version.max(policy.version);
        match policy.fresh_until {
            Some(value) => until = Some(until.map_or(value, |current| current.min(value))),
            None => until_open = true,
        }
        let same_revision = policy.grant_revision == intent.grant_revision;
        if same_revision {
            from = Some(from.map_or(policy.effective_at, |current| {
                current.max(policy.effective_at)
            }));
        }
        let publishable = matches!(policy.field_class, Some(FieldClass::Normal));
        let current = same_revision
            && pair_ok
            && policy.effective_at <= now
            && policy.fresh_until.is_some_and(|value| now < value)
            && publishable
            && policy.sharing != SharingDisposition::NotShareable
            && policy.purpose == intent.purpose;
        all_current = all_current && current;
        if !current {
            let instant = if !same_revision {
                Some(policy.effective_at)
            } else if !publishable
                || policy.sharing == SharingDisposition::NotShareable
                || policy.purpose != intent.purpose
            {
                Some(policy.effective_at)
            } else if policy.fresh_until.is_some_and(|value| now >= value) {
                policy.fresh_until
            } else if policy.effective_at > now {
                Some(policy.effective_at)
            } else {
                pair_deny
            };
            if let Some(instant) = instant {
                deny.push(instant);
            }
        }
    }
    let proven = !missing
        && grant_ok
        && pair.grant_revision == intent.grant_revision
        && pair.initiator_company_id == pair.company_id
        && pair.peer_company_id == pair.company_id
        && matched.iter().all(|policy| {
            policy.grant_revision == intent.grant_revision
                && matches!(policy.field_class, Some(FieldClass::Normal))
                && policy.sharing != SharingDisposition::NotShareable
                && policy.purpose == intent.purpose
                && policy.effective_at <= intent.prepared_at
                && policy
                    .fresh_until
                    .is_some_and(|until| intent.prepared_at < until)
        });
    let current_allows = proven && all_current && !missing && pair_ok && grant_ok;
    let mut revocation: Option<RevocationFacts> = None;
    let mut revocation_rank: (i64, i64) = (i64::MIN, i64::MIN);
    for tombstone in tombstones {
        let scoped = match &tombstone.scope {
            RevocationScope::Pair => true,
            RevocationScope::App { app_id } => {
                *app_id == intent.package_id || keys.iter().any(|key| &key.app_id == app_id)
            }
            RevocationScope::Field { key } => keys.iter().any(|candidate| *candidate == key),
        };
        if !scoped {
            continue;
        }
        let blocking = matched
            .iter()
            .copied()
            .find(|&policy| tombstone.blocks_replay(policy));
        let candidate = if let Some(policy) = blocking {
            let version = match tombstone.field_version {
                Some(version) => version,
                None => policy.version,
            };
            RevocationFacts {
                revoked_at: tombstone.revoked_at,
                version,
                known_version: version.min(policy.version),
                record_version: policy.version,
                record_effective_at: policy.effective_at,
            }
        } else {
            let policy = match &tombstone.scope {
                RevocationScope::Field { key } => {
                    matched.iter().find(|policy| &policy.key() == key).copied()
                }
                _ => matched.iter().copied().max_by_key(|policy| policy.version),
            };
            RevocationFacts {
                revoked_at: tombstone.revoked_at,
                version: tombstone.field_version.unwrap_or(known_version),
                known_version,
                record_version: policy.map_or(0, |policy| policy.version),
                record_effective_at: policy
                    .map_or(intent.prepared_at, |policy| policy.effective_at),
            }
        };
        let candidate_blocks = revocation_blocks(&candidate);
        let current_blocks = revocation.as_ref().is_some_and(revocation_blocks);
        let rank = (tombstone.revoked_at, candidate.version);
        if revocation.is_none()
            || (candidate_blocks && !current_blocks)
            || (candidate_blocks == current_blocks && rank > revocation_rank)
        {
            revocation_rank = rank;
            revocation = Some(candidate);
        }
    }
    let known_current_from = if !proven {
        Some(intent.prepared_at)
    } else if current_allows {
        matched
            .iter()
            .map(|policy| policy.effective_at)
            .min()
            .or(pair.effective_at)
    } else if deny.is_empty() {
        None
    } else {
        deny.into_iter().min()
    };
    Ok(OfflineSyncFacts {
        created_at: intent.prepared_at,
        authorized_from: from.unwrap_or_else(|| pair.effective_at.unwrap_or(intent.prepared_at)),
        authorized_until: if missing || until_open {
            None
        } else if matched.is_empty() {
            pair.expires_at
        } else {
            until
        },
        current_allows,
        known_current_from,
        revocation,
    })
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
                held_confirmed: false,
            },
            CommandStatus::AwaitingOutcome | CommandStatus::Conflicted => Plan {
                open: true,
                record: None,
                held_confirmed: false,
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
    if !matches(intent, receipt) {
        return Err(outcome_invalid());
    }
    if receipt.outcome.status() == status {
        if held.is_some() && status == CommandStatus::Confirmed {
            return Ok(Plan {
                open: true,
                record: None,
                held_confirmed: true,
            });
        }
        return Ok(Plan {
            open: status == CommandStatus::Conflicted,
            held_confirmed: false,
            record: Some(RecordPlan {
                outcome: receipt.outcome.as_str(),
                reason: receipt.reason.clone(),
                at: receipt.checked_at,
            }),
        });
    }
    Ok(Plan {
        open: true,
        held_confirmed: false,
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

async fn sync_outcome_offline(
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
) -> Result<LiveOutcome, BusinessError> {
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
                let pair = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_pair(intent.pair_id.as_str()).await?
                };
                let policies = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_policies(intent.pair_id.as_str()).await?
                };
                let grants = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_app_grants(intent.pair_id.as_str()).await?
                };
                let tombstones = {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_revocation_tombstones(intent.pair_id.as_str())
                        .await?
                };
                let Some(pair) = pair else {
                    return Ok(LiveOutcome {
                        facts: None,
                        facts_code: Some(facts_invalid().code),
                        case: None,
                        opened: false,
                    });
                };
                let facts =
                    match offline_facts(&intent, &pair, &policies, &grants, &tombstones, now) {
                        Ok(facts) => facts,
                        Err(error) => {
                            return Ok(LiveOutcome {
                                facts: None,
                                facts_code: Some(error.code),
                                case: None,
                                opened: false,
                            });
                        }
                    };
                if offline_disposition(&facts) != OfflineDisposition::Preserve {
                    return Ok(LiveOutcome {
                        facts: Some(facts),
                        facts_code: None,
                        case: None,
                        opened: false,
                    });
                }
                let plan = plan(&intent, status, receipt.as_ref(), held.as_deref())?;
                let text = payload(&intent)?;
                ensure_schema(&mut *connection).await?;
                let existing = read_case(&mut *connection, &actor, &command_id).await?;
                if let Some(current) = existing {
                    if !same_case(&current, &intent, &text) {
                        return Err(case_conflict().into());
                    }
                    if !scope_matches(&scope, &current) {
                        return Ok(LiveOutcome {
                            facts: Some(facts.clone()),
                            facts_code: None,
                            case: None,
                            opened: false,
                        });
                    }
                    let mut current = current;
                    if let Some(record) = &plan.record {
                        if settled_conflict(&current, record) {
                            return Err(receipt_conflict().into());
                        }
                        if current.receipt_outcome.is_some() {
                            return Ok(LiveOutcome {
                                facts: Some(facts.clone()),
                                facts_code: None,
                                case: retry_case(&plan, &current, &actor, &intent),
                                opened: false,
                            });
                        }
                        let opened = recorded_first(&plan, &current);
                        current = record_receipt(
                            &mut *connection,
                            &actor,
                            &command_id,
                            record.outcome,
                            record.reason.as_deref(),
                            record.at,
                        )
                        .await?;
                        return Ok(LiveOutcome {
                            facts: Some(facts.clone()),
                            facts_code: None,
                            case: Some(current),
                            opened,
                        });
                    }
                    if !may_touch(&plan, &current, &actor, &intent) {
                        return Ok(LiveOutcome {
                            facts: Some(facts.clone()),
                            facts_code: None,
                            case: None,
                            opened: false,
                        });
                    }
                    let opened = held_escalates(&plan, &current);
                    {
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
                    return Ok(LiveOutcome {
                        facts: Some(facts.clone()),
                        facts_code: None,
                        case: Some(current),
                        opened,
                    });
                }
                if !plan.open {
                    return Ok(LiveOutcome {
                        facts: Some(facts.clone()),
                        facts_code: None,
                        case: None,
                        opened: false,
                    });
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
                    return Ok(LiveOutcome {
                        facts: Some(facts.clone()),
                        facts_code: None,
                        case: Some(case),
                        opened: true,
                    });
                }
                Ok(LiveOutcome {
                    facts: Some(facts),
                    facts_code: None,
                    case: Some(case),
                    opened: true,
                })
            })
        })
        .await
        .map_err(inbox_business)
}

fn disposition_error(facts: &OfflineSyncFacts) -> Option<BusinessError> {
    match offline_disposition(facts) {
        OfflineDisposition::Preserve => None,
        OfflineDisposition::IsolateInvalid => Some(BusinessError::new(
            FailureKind::Conflict,
            "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION",
            "The pair command is isolated from Inbox sync by offline policy facts.",
        )),
        OfflineDisposition::IsolateConflict => Some(BusinessError::new(
            FailureKind::Conflict,
            "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT",
            "The pair command is isolated from Inbox sync by offline policy facts.",
        )),
    }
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
    let live = sync_outcome_offline(
        pool,
        command_id,
        status,
        outcome_hash,
        receipt,
        held,
        expected_pair,
        actor,
        scope,
        now,
    )
    .await?;
    if live.facts_code.is_some() {
        return Err(facts_invalid());
    }
    if let Some(facts) = &live.facts {
        if let Some(error) = disposition_error(facts) {
            return Err(error);
        }
    }
    Ok(opened_case(live.opened, live.case))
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

fn held_unknown(outcome: &QueuedReplayOutcome) -> bool {
    outcome.receipt.is_none()
        && outcome.held.is_some()
        && matches!(
            outcome.status,
            CommandStatus::AwaitingOutcome | CommandStatus::Conflicted
        )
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
        let case = match sync_outcome_offline(
            pool.clone(),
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
        {
            Ok(live) => {
                if held_unknown(outcome) {
                    if live.facts_code.is_some() {
                        return Err(facts_invalid());
                    }
                    if let Some(facts) = &live.facts {
                        if let Some(error) = disposition_error(facts) {
                            return Err(error);
                        }
                    }
                }
                opened_case(live.opened, live.case)
            }
            Err(error) => {
                if held_unknown(outcome) {
                    return Err(error);
                }
                None
            }
        };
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
        let live = sync_outcome_offline(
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
        if live.facts_code.is_some() {
            return Err(facts_invalid());
        }
        if let Some(facts) = &live.facts {
            if let Some(error) = disposition_error(facts) {
                return Err(error);
            }
        }
        let case = opened_case(live.opened, live.case);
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
        let sync = match sync_outcome_offline(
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
            Ok(live) => {
                let case_opened = live.opened && live.case.is_some();
                match (live.facts, live.facts_code) {
                    (_, Some(code)) => {
                        InboxSyncOutcome::skipped_facts_unavailable(&outcome.command_id, code)
                    }
                    (Some(facts), None) => classify_offline_inbox_sync(
                        &outcome.command_id,
                        &facts,
                        true,
                        true,
                        None,
                        None,
                        case_opened,
                    ),
                    (None, None) => {
                        InboxSyncOutcome::failed(&outcome.command_id, &unavailable().code)
                    }
                }
            }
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
    use erpx_identity_access_server::public::field_sharing::{
        CentralCopyRetention, FieldClass, FieldSharingKey, InstallationId, PairAppGrant,
        PairAppGrantState, PairDirection, PairState, ReceiptOutcome, RevocationScope,
        SharingDecision, SharingDisposition, decide_field_sharing,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, RecordId};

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
        let error = plan(&intent, CommandStatus::Conflicted, Some(&drifted), None).unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_OUTCOME_INVALID");
        let mut wrong_status = receipt(ReceiptOutcome::Denied);
        let planned = plan(&intent, CommandStatus::Confirmed, Some(&wrong_status), None).unwrap();
        assert!(planned.open);
        assert_eq!(planned.record.as_ref().unwrap().outcome, "conflicted");
        wrong_status.reason = None;
        let planned = plan(
            &intent,
            CommandStatus::Conflicted,
            Some(&wrong_status),
            None,
        )
        .unwrap();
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
    fn plan_held_mismatched_receipt_denied() {
        let intent = intent();
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.payload_hash = "c".repeat(64);
        let error = plan(
            &intent,
            CommandStatus::Conflicted,
            Some(&drifted),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_OUTCOME_INVALID");
    }

    #[test]
    fn plan_denies_receipt_with_drifted_identity() {
        let intent = intent();
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.command_id = "cmd-2".to_owned();
        assert_eq!(
            plan(&intent, CommandStatus::Confirmed, Some(&drifted), None)
                .unwrap_err()
                .code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            plan(&intent, CommandStatus::Confirmed, Some(&drifted), None)
                .unwrap_err()
                .code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.package_id = "pms".to_owned();
        assert_eq!(
            plan(&intent, CommandStatus::Confirmed, Some(&drifted), None)
                .unwrap_err()
                .code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.kind = "other_kind".to_owned();
        assert_eq!(
            plan(&intent, CommandStatus::Confirmed, Some(&drifted), None)
                .unwrap_err()
                .code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
        let mut drifted = receipt(ReceiptOutcome::Confirmed);
        drifted.payload_hash = "c".repeat(64);
        assert_eq!(
            plan(&intent, CommandStatus::Denied, Some(&drifted), None)
                .unwrap_err()
                .code,
            "PAIR_INBOX_OUTCOME_INVALID"
        );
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

    fn pair() -> InstallationPair {
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: "f".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: "b".repeat(64),
            state: PairState::Active,
            version: 3,
            initiator_person_id: "person-1".to_owned(),
            initiator_user_id: UserId::new("user-1").unwrap(),
            peer_approver_person_id: Some("person-2".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-2").unwrap()),
            proposed_at: 10,
            effective_at: Some(10),
            expires_at: None,
            decided_at: Some(20),
            terminal_at: None,
        }
    }

    fn policy(
        effective_at: i64,
        fresh_until: i64,
        version: i64,
        revision: &str,
    ) -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "hotel".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-1".to_owned(),
            effective_at,
            grant_revision: revision.to_owned(),
            version,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(fresh_until),
        }
    }

    fn grant(revision: &str) -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.sell".to_owned()],
            grant_revision: revision.to_owned(),
            state: PairAppGrantState::Active,
            version: 1,
        }
    }

    fn tombstone(version: i64, revoked_at: i64) -> FieldRevocationTombstone {
        FieldRevocationTombstone {
            pair_id: RecordId::new("pair-1").unwrap(),
            scope: RevocationScope::Field { key: key() },
            grant_revision: "b".repeat(64),
            field_version: Some(version),
            revoked_at,
            approver_person_id: "person-1".to_owned(),
            reason: "revoked".to_owned(),
            retention: CentralCopyRetention::Retain,
            evidence_under_hold: false,
        }
    }

    fn facts(
        policies: &[FieldSharingPolicy],
        grants: &[PairAppGrant],
        tombstones: &[FieldRevocationTombstone],
        now: i64,
    ) -> OfflineSyncFacts {
        offline_facts(&intent(), &pair(), policies, grants, tombstones, now).unwrap()
    }

    #[test]
    fn offline_facts_preserve_current_valid_record() {
        let revision = "b".repeat(64);
        let mapped = facts(
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        );
        assert_eq!(mapped.created_at, 100);
        assert_eq!(mapped.authorized_from, 50);
        assert_eq!(mapped.authorized_until, Some(500));
        assert!(mapped.current_allows);
        assert_eq!(mapped.known_current_from, Some(50));
        assert_eq!(mapped.revocation, None);
        assert_eq!(offline_disposition(&mapped), OfflineDisposition::Preserve);
    }

    #[test]
    fn unclassified_or_protected_policy_never_shares_but_normal_does() {
        let revision = "b".repeat(64);
        for class in [None, Some(FieldClass::Core), Some(FieldClass::Private)] {
            let mut row = policy(50, 500, 2, &revision);
            row.field_class = class;
            let error = decide_field_sharing(&pair(), &[row], &key(), "charge", &revision, 300)
                .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        }
        let row = policy(50, 500, 2, &revision);
        assert_eq!(row.field_class, Some(FieldClass::Normal));
        assert_eq!(
            decide_field_sharing(&pair(), &[row], &key(), "charge", &revision, 300).unwrap(),
            SharingDecision::Share
        );
    }

    #[test]
    fn offline_facts_isolate_non_publishable_class_instead_of_preserving() {
        let revision = "b".repeat(64);
        for class in [None, Some(FieldClass::Core), Some(FieldClass::Private)] {
            for sharing in [
                SharingDisposition::Shareable,
                SharingDisposition::ShareableMasked,
            ] {
                let mut row = policy(50, 500, 2, &revision);
                row.field_class = class;
                row.sharing = sharing;
                let mapped = facts(&[row], &[grant(&revision)], &[], 300);
                assert!(!mapped.current_allows);
                assert_eq!(mapped.known_current_from, Some(100));
                assert_eq!(
                    offline_disposition(&mapped),
                    OfflineDisposition::IsolateConflict
                );
            }
        }
    }

    #[test]
    fn offline_facts_preserve_record_after_policy_expiry() {
        let revision = "b".repeat(64);
        let mapped = facts(
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            600,
        );
        assert!(!mapped.current_allows);
        assert_eq!(mapped.known_current_from, Some(500));
        assert_eq!(offline_disposition(&mapped), OfflineDisposition::Preserve);
    }

    #[test]
    fn offline_facts_isolate_record_under_superseded_terms() {
        let successor = "c".repeat(64);
        let mapped = facts(
            &[policy(200, 900, 3, &successor)],
            &[grant(&successor)],
            &[],
            300,
        );
        assert!(!mapped.current_allows);
        assert_eq!(mapped.authorized_from, 10);
        assert_eq!(mapped.authorized_until, Some(900));
        assert_eq!(mapped.known_current_from, Some(100));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_isolate_record_created_after_known_successor() {
        let successor = "c".repeat(64);
        let mapped = facts(
            &[policy(80, 900, 3, &successor)],
            &[grant(&successor)],
            &[],
            300,
        );
        assert!(!mapped.current_allows);
        assert_eq!(mapped.known_current_from, Some(100));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
        let outcome = classify_offline_inbox_sync("cmd-1", &mapped, true, true, None, None, false);
        assert_eq!(outcome, InboxSyncOutcome::skipped_policy_conflict("cmd-1"));
        assert!(outcome.is_isolated());
    }

    #[test]
    fn offline_facts_isolate_records_never_valid_at_creation() {
        let revision = "b".repeat(64);
        let expired = facts(
            &[policy(50, 90, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        );
        assert_eq!(expired.authorized_until, Some(90));
        assert_eq!(
            offline_disposition(&expired),
            OfflineDisposition::IsolateInvalid
        );
        let early = facts(
            &[policy(150, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        );
        assert_eq!(early.authorized_from, 150);
        assert_eq!(
            offline_disposition(&early),
            OfflineDisposition::IsolateInvalid
        );
        let outcome = classify_offline_inbox_sync("cmd-1", &early, true, true, None, None, false);
        assert_eq!(
            outcome,
            InboxSyncOutcome::skipped_invalid_at_creation("cmd-1")
        );
        assert!(outcome.is_isolated());
    }

    #[test]
    fn offline_facts_tombstone_blocks_and_successor_isolates() {
        let revision = "b".repeat(64);
        let blocked = facts(
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[tombstone(2, 300)],
            300,
        );
        let revocation = blocked.revocation.as_ref().unwrap();
        assert_eq!(revocation.version, 2);
        assert_eq!(revocation.record_version, 2);
        assert!(revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&blocked),
            OfflineDisposition::IsolateConflict
        );
        let successor = "c".repeat(64);
        let isolated = facts(
            &[policy(400, 900, 3, &successor)],
            &[grant(&revision)],
            &[tombstone(2, 300)],
            500,
        );
        let revocation = isolated.revocation.as_ref().unwrap();
        assert_eq!(revocation.record_version, 3);
        assert_eq!(revocation.record_effective_at, 400);
        assert!(!revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&isolated),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_pair_tombstone_blocks_every_field() {
        let revision = "b".repeat(64);
        let mut pair_tombstone = tombstone(2, 300);
        pair_tombstone.scope = RevocationScope::Pair;
        pair_tombstone.field_version = None;
        let mapped = facts(
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[pair_tombstone],
            300,
        );
        let revocation = mapped.revocation.as_ref().unwrap();
        assert_eq!(revocation.version, 2);
        assert_eq!(revocation.known_version, 2);
        assert!(revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_reject_forged_or_invalid_persisted_rights() {
        let revision = "b".repeat(64);
        let mut foreign = policy(50, 500, 2, &revision);
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let error = offline_facts(
            &intent(),
            &pair(),
            &[foreign],
            &[grant(&revision)],
            &[],
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_FACTS_INVALID");
        let mut invalid = policy(50, 500, 2, &revision);
        invalid.effective_at = 0;
        let error = offline_facts(
            &intent(),
            &pair(),
            &[invalid],
            &[grant(&revision)],
            &[],
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_FACTS_INVALID");
        let duplicate = policy(50, 500, 2, &revision);
        let error = offline_facts(
            &intent(),
            &pair(),
            &[duplicate.clone(), duplicate],
            &[grant(&revision)],
            &[],
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_FACTS_INVALID");
        let mut foreign_tombstone = tombstone(2, 300);
        foreign_tombstone.pair_id = RecordId::new("pair-2").unwrap();
        let error = offline_facts(
            &intent(),
            &pair(),
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[foreign_tombstone],
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_FACTS_INVALID");
        let mut invalid_grant = grant(&revision);
        invalid_grant.version = 0;
        let error = offline_facts(
            &intent(),
            &pair(),
            &[policy(50, 500, 2, &revision)],
            &[invalid_grant],
            &[],
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_INBOX_FACTS_INVALID");
    }

    #[test]
    fn offline_facts_missing_grant_isolates_without_current_allowance() {
        let revision = "b".repeat(64);
        let mapped = facts(&[policy(50, 500, 2, &revision)], &[], &[], 300);
        assert!(!mapped.current_allows);
        assert_eq!(mapped.known_current_from, Some(100));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_revoked_grant_isolates_same_policy_record() {
        let revision = "b".repeat(64);
        let mut revoked = grant(&revision);
        revoked.state = PairAppGrantState::Revoked;
        let mapped = facts(&[policy(50, 500, 2, &revision)], &[revoked], &[], 300);
        assert!(!mapped.current_allows);
        assert_eq!(mapped.known_current_from, Some(100));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_pair_revision_and_company_mismatch_isolate() {
        let revision = "b".repeat(64);
        let mut mismatched_pair = pair();
        mismatched_pair.grant_revision = "c".repeat(64);
        let mapped = offline_facts(
            &intent(),
            &mismatched_pair,
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        )
        .unwrap();
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
        let mut mismatched_pair = pair();
        mismatched_pair.initiator_company_id = CompanyId::new("company-2").unwrap();
        let mapped = offline_facts(
            &intent(),
            &mismatched_pair,
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        )
        .unwrap();
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_revoked_before_creation_successor_isolates() {
        let successor = "c".repeat(64);
        let mapped = facts(
            &[policy(400, 900, 3, &successor)],
            &[grant(&successor)],
            &[tombstone(2, 80)],
            500,
        );
        let revocation = mapped.revocation.as_ref().unwrap();
        assert!(!revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_app_tombstone_blocks_masked_field() {
        let revision = "b".repeat(64);
        let mut wide = intent();
        wide.fields.push(ProjectedField {
            key: FieldSharingKey {
                app_id: "pos".to_owned(),
                module_id: "hotel".to_owned(),
                record_type: "room_charge".to_owned(),
                field_id: "room_charge.service".to_owned(),
            },
            value: 50,
            masked: true,
        });
        let mut service = policy(50, 500, 2, &revision);
        service.field_id = "room_charge.service".to_owned();
        let mut app_tombstone = tombstone(2, 300);
        app_tombstone.scope = RevocationScope::App {
            app_id: "pos".to_owned(),
        };
        let successor = "c".repeat(64);
        let mapped = offline_facts(
            &wide,
            &pair(),
            &[policy(400, 900, 3, &successor), service],
            &[grant(&revision)],
            &[app_tombstone],
            300,
        )
        .unwrap();
        let revocation = mapped.revocation.as_ref().unwrap();
        assert_eq!(revocation.version, 2);
        assert_eq!(revocation.record_version, 2);
        assert_eq!(revocation.record_effective_at, 50);
        assert!(revocation_blocks(revocation));
        assert_eq!(
            offline_disposition(&mapped),
            OfflineDisposition::IsolateConflict
        );
    }

    #[test]
    fn offline_facts_isolate_one_record_without_touching_healthy_sibling() {
        let revision = "b".repeat(64);
        let mut wide = intent();
        wide.fields.push(ProjectedField {
            key: FieldSharingKey {
                app_id: "pos".to_owned(),
                module_id: "hotel".to_owned(),
                record_type: "room_charge".to_owned(),
                field_id: "room_charge.service".to_owned(),
            },
            value: 50,
            masked: true,
        });
        let policies = [policy(50, 500, 2, &revision)];
        let grants = [grant(&revision)];
        let isolated = offline_facts(&wide, &pair(), &policies, &grants, &[], 300).unwrap();
        assert_eq!(isolated.authorized_until, None);
        assert_eq!(
            offline_disposition(&isolated),
            OfflineDisposition::IsolateInvalid
        );
        let healthy = facts(&policies, &grants, &[], 300);
        assert_eq!(offline_disposition(&healthy), OfflineDisposition::Preserve);
        let outcome =
            classify_offline_inbox_sync("cmd-healthy", &healthy, true, true, None, None, true);
        assert_eq!(outcome, InboxSyncOutcome::synced("cmd-healthy", true));
    }

    fn stored_case() -> Case {
        Case {
            command_id: "cmd-1".to_owned(),
            company_id: "company-1".to_owned(),
            pair_id: "pair-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload: "{}".to_owned(),
            sent_at: 120,
            latest_query_at: 200,
            assignee: "user-actor".to_owned(),
            status: "open".to_owned(),
            receipt_outcome: Some("confirmed".to_owned()),
            receipt_reason: Some("peer_receipt".to_owned()),
            receipt_at: Some(200),
        }
    }

    #[test]
    fn receipt_match_requires_outcome_reason_and_stamp() {
        let record = RecordPlan {
            outcome: "confirmed",
            reason: Some("peer_receipt".to_owned()),
            at: 200,
        };
        assert!(receipt_matches(&stored_case(), &record));
        let mut restamped = stored_case();
        restamped.receipt_at = Some(201);
        assert!(!receipt_matches(&restamped, &record));
        let mut other_reason = stored_case();
        other_reason.receipt_reason = Some("other".to_owned());
        assert!(!receipt_matches(&other_reason, &record));
        let mut other_outcome = stored_case();
        other_outcome.receipt_outcome = Some("denied".to_owned());
        assert!(!receipt_matches(&other_outcome, &record));
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(!receipt_matches(&pending, &record));
    }

    #[test]
    fn repeated_unknown_outcome_deduplicates_by_owner_and_command_only() {
        let owner = intent();
        let text = payload(&owner).unwrap();
        let mut case = stored_case();
        case.payload = text.clone();
        case.receipt_outcome = None;
        case.receipt_reason = None;
        case.receipt_at = None;
        for status in [CommandStatus::AwaitingOutcome, CommandStatus::Conflicted] {
            let repeated = plan(&owner, status, None, None).unwrap();
            assert!(repeated.open);
            assert!(repeated.record.is_none());
            assert!(same_case(&case, &owner, &text));
        }
        let mut foreign = intent();
        foreign.company_id = CompanyId::new("company-2").unwrap();
        assert!(!same_case(&case, &foreign, &text));
        assert!(check_company(&actor("company-2"), &owner).is_err());
        let mut other_command = intent();
        other_command.command_id = "cmd-2".to_owned();
        assert!(!same_case(&case, &other_command, &text));
        let mut drifted = intent();
        drifted.fields[0].value = 1400;
        let drifted_text = payload(&drifted).unwrap();
        assert!(!same_case(&case, &drifted, &drifted_text));
    }

    #[test]
    fn already_recorded_terminal_retry_is_not_actionable_and_never_touches() {
        let owner = intent();
        let planned = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            None,
        )
        .unwrap();
        assert!(!planned.open);
        let case = stored_case();
        assert!(case.receipt_outcome.is_some());
        assert!(retry_case(&planned, &case, &actor("company-1"), &owner).is_none());
        assert!(!may_touch(&planned, &case, &actor("company-1"), &owner));
        let conflicted = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Denied)),
            None,
        )
        .unwrap();
        assert!(conflicted.open);
        let mut conflicted_case = stored_case();
        conflicted_case.receipt_outcome = Some("conflicted".to_owned());
        assert!(retry_case(&conflicted, &conflicted_case, &actor("company-1"), &owner).is_some());
        assert!(retry_case(&conflicted, &conflicted_case, &actor("company-2"), &owner).is_none());
        assert!(!may_touch(
            &conflicted,
            &conflicted_case,
            &actor("company-1"),
            &owner
        ));
    }

    #[test]
    fn unknown_retry_after_resolution_never_touches_or_returns() {
        let owner = intent();
        let unknown = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        assert!(unknown.open);
        assert!(unknown.record.is_none());
        let resolved = stored_case();
        assert!(!may_touch(&unknown, &resolved, &actor("company-1"), &owner));
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(may_touch(&unknown, &pending, &actor("company-1"), &owner));
        assert!(!may_touch(&unknown, &pending, &actor("company-2"), &owner));
        let unsent = plan(&owner, CommandStatus::NotYetSent, None, None).unwrap();
        assert!(!may_touch(&unsent, &pending, &actor("company-1"), &owner));
        assert!(retry_case(&unsent, &pending, &actor("company-1"), &owner).is_none());
    }

    #[test]
    fn scope_change_cannot_touch_or_resolve_other_owner_case() {
        let case = stored_case();
        let owner_scope = CaseScope {
            branch_id: Some("branch-1".to_owned()),
            assignee: UserId::new("user-actor").unwrap(),
        };
        assert!(scope_matches(&owner_scope, &case));
        let mut changed_branch = owner_scope.clone();
        changed_branch.branch_id = Some("branch-2".to_owned());
        assert!(!scope_matches(&changed_branch, &case));
        let mut changed_assignee = owner_scope.clone();
        changed_assignee.assignee = UserId::new("user-other").unwrap();
        assert!(!scope_matches(&changed_assignee, &case));
        let mut no_branch = owner_scope;
        no_branch.branch_id = None;
        assert!(!scope_matches(&no_branch, &case));
        let mut pending = case.clone();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(!scope_matches(&changed_branch, &pending));
        assert!(!scope_matches(&changed_assignee, &pending));
    }

    #[test]
    fn repeated_unknown_outcome_escalates_only_on_first_open() {
        let owner = intent();
        let unknown = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(may_touch(&unknown, &pending, &actor("company-1"), &owner));
        let first = opened_case(true, Some(pending.clone())).unwrap();
        assert_eq!(first.command_id, "cmd-1");
        assert!(opened_case(false, Some(pending)).is_none());
        assert!(opened_case(false, Some(stored_case())).is_none());
        assert!(opened_case(true, None).is_none());
        assert!(opened_case(false, None).is_none());
    }

    #[test]
    fn repeated_unresolved_delivery_dedupes_but_first_receipt_escalates() {
        let owner = intent();
        let text = payload(&owner).unwrap();
        let mut pending = stored_case();
        pending.payload = text.clone();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        let unknown = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        assert!(same_case(&pending, &owner, &text));
        assert!(may_touch(&unknown, &pending, &actor("company-1"), &owner));
        assert!(opened_case(false, Some(pending.clone())).is_none());
        assert!(!may_touch(&unknown, &pending, &actor("company-2"), &owner));
        assert!(check_company(&actor("company-2"), &owner).is_err());
        let planned = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            None,
        )
        .unwrap();
        assert!(recorded_first(&planned, &pending));
        assert!(!recorded_first(&unknown, &pending));
        let mut resolved = pending.clone();
        resolved.receipt_outcome = Some("confirmed".to_owned());
        resolved.receipt_reason = Some("peer_receipt".to_owned());
        resolved.receipt_at = Some(200);
        assert!(!recorded_first(&planned, &resolved));
        assert!(opened_case(recorded_first(&planned, &pending), Some(resolved.clone())).is_some());
        assert!(opened_case(recorded_first(&planned, &resolved), Some(resolved.clone())).is_none());
        assert!(retry_case(&planned, &resolved, &actor("company-1"), &owner).is_none());
        assert!(retry_case(&planned, &resolved, &actor("company-2"), &owner).is_none());
    }

    #[test]
    fn conflicted_receipt_on_pending_case_surfaces_on_first_open() {
        let owner = intent();
        let text = payload(&owner).unwrap();
        let mut pending = stored_case();
        pending.payload = text.clone();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        let conflicted = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Denied)),
            None,
        )
        .unwrap();
        assert!(conflicted.open);
        assert_eq!(conflicted.record.as_ref().unwrap().outcome, "conflicted");
        assert!(same_case(&pending, &owner, &text));
        assert!(recorded_first(&conflicted, &pending));
        assert!(opened_case(recorded_first(&conflicted, &pending), Some(pending.clone())).is_some());
        let mut settled = pending.clone();
        settled.receipt_outcome = Some("conflicted".to_owned());
        assert!(!recorded_first(&conflicted, &settled));
        assert!(opened_case(recorded_first(&conflicted, &settled), Some(settled)).is_none());
        let resolved = plan(
            &owner,
            CommandStatus::Denied,
            Some(&receipt(ReceiptOutcome::Denied)),
            None,
        )
        .unwrap();
        assert_eq!(resolved.record.as_ref().unwrap().outcome, "denied");
        assert!(recorded_first(&resolved, &pending));
        assert!(opened_case(recorded_first(&resolved, &pending), Some(pending)).is_some());
    }

    #[test]
    fn settled_case_dedupes_repeated_and_stale_receipts() {
        let owner = intent();
        let case = stored_case();
        assert_eq!(case.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(case.receipt_at, Some(200));
        let mut refreshed = receipt(ReceiptOutcome::Confirmed);
        refreshed.checked_at = 250;
        let planned = plan(&owner, CommandStatus::Confirmed, Some(&refreshed), None).unwrap();
        let record = planned.record.as_ref().unwrap();
        assert_eq!(record.at, 250);
        assert!(!receipt_matches(&case, record));
        assert!(settled_repeat(&case, record));
        assert!(!recorded_first(&planned, &case));
        assert!(retry_case(&planned, &case, &actor("company-1"), &owner).is_none());
        let stale = RecordPlan {
            outcome: "confirmed",
            reason: Some("peer_receipt".to_owned()),
            at: 150,
        };
        assert!(settled_repeat(&case, &stale));
        let stale_denied = RecordPlan {
            outcome: "denied",
            reason: Some("peer_receipt".to_owned()),
            at: 150,
        };
        assert!(settled_repeat(&case, &stale_denied));
        for settled in ["denied", "partial", "conflicted"] {
            let mut non_confirmed = stored_case();
            non_confirmed.receipt_outcome = Some(settled.to_owned());
            assert!(!settled_repeat(&non_confirmed, &stale));
            let stale_same = RecordPlan {
                outcome: settled,
                reason: Some("peer_receipt".to_owned()),
                at: 150,
            };
            assert!(settled_repeat(&non_confirmed, &stale_same));
        }
        let newer_denied = RecordPlan {
            outcome: "denied",
            reason: Some("peer_receipt".to_owned()),
            at: 250,
        };
        assert!(!settled_repeat(&case, &newer_denied));
        let mut same_instant_denied = newer_denied;
        same_instant_denied.at = 200;
        assert!(!settled_repeat(&case, &same_instant_denied));
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(!settled_repeat(&pending, record));
        assert!(!settled_repeat(&pending, &stale));
    }

    #[test]
    fn late_confirmed_against_conflicted_case_conflicts_instead_of_dropping() {
        let owner = intent();
        let mismatched = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Denied)),
            None,
        )
        .unwrap();
        assert_eq!(mismatched.record.as_ref().unwrap().outcome, "conflicted");
        let mut conflicted = stored_case();
        conflicted.receipt_outcome = Some("conflicted".to_owned());
        conflicted.receipt_at = Some(200);
        let mut late = receipt(ReceiptOutcome::Confirmed);
        late.recorded_at = 250;
        late.checked_at = 250;
        let planned = plan(&owner, CommandStatus::Confirmed, Some(&late), None).unwrap();
        assert!(!planned.open);
        let record = planned.record.as_ref().unwrap();
        assert_eq!(record.outcome, "confirmed");
        assert_eq!(record.at, 250);
        assert!(!receipt_matches(&conflicted, record));
        assert!(!settled_repeat(&conflicted, record));
        assert!(closes_conflicted(&conflicted, record));
        assert!(settled_conflict(&conflicted, record));
        assert!(!settled_conflict(&stored_case(), record));
        assert_eq!(receipt_conflict().code, "PAIR_OUTCOME_RECEIPT_CONFLICT");
        assert!(!recorded_first(&planned, &conflicted));
        assert!(retry_case(&planned, &conflicted, &actor("company-1"), &owner).is_none());
        assert!(
            opened_case(
                recorded_first(&planned, &conflicted),
                Some(conflicted.clone())
            )
            .is_none()
        );
        let mut same_instant = receipt(ReceiptOutcome::Confirmed);
        let planned_same = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&same_instant),
            None,
        )
        .unwrap();
        assert!(closes_conflicted(
            &conflicted,
            planned_same.record.as_ref().unwrap()
        ));
        same_instant.recorded_at = 150;
        same_instant.checked_at = 150;
        let planned_stale = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&same_instant),
            None,
        )
        .unwrap();
        assert!(!closes_conflicted(
            &conflicted,
            planned_stale.record.as_ref().unwrap()
        ));
        assert!(settled_conflict(
            &conflicted,
            planned_stale.record.as_ref().unwrap()
        ));
        for outcome in [ReceiptOutcome::Denied, ReceiptOutcome::Partial] {
            let mut newer = receipt(outcome);
            newer.recorded_at = 250;
            newer.checked_at = 250;
            let planned_newer = plan(
                &owner,
                outcome.status(),
                Some(&newer),
                None,
            )
            .unwrap();
            assert!(!closes_conflicted(
                &conflicted,
                planned_newer.record.as_ref().unwrap()
            ));
            assert!(settled_conflict(
                &conflicted,
                planned_newer.record.as_ref().unwrap()
            ));
        }
        assert!(!closes_conflicted(&stored_case(), record));
        let mut pending = conflicted.clone();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(!closes_conflicted(&pending, record));
        assert!(!settled_conflict(&pending, record));
    }

    #[test]
    fn disposition_error_names_isolated_facts_and_passes_preserved() {
        let revision = "b".repeat(64);
        let preserved = facts(
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        );
        assert!(disposition_error(&preserved).is_none());
        let early = facts(
            &[policy(150, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            300,
        );
        let error = disposition_error(&early).unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_INBOX_SYNC_SKIPPED_INVALID_AT_CREATION");
        let successor = "c".repeat(64);
        let superseded = facts(
            &[policy(80, 900, 3, &successor)],
            &[grant(&successor)],
            &[],
            300,
        );
        let error = disposition_error(&superseded).unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PAIR_INBOX_SYNC_SKIPPED_POLICY_CONFLICT");
    }

    #[test]
    fn held_confirmed_touches_only_matching_confirmed_case() {
        let owner = intent();
        let held = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(held.open);
        assert!(held.record.is_none());
        assert!(held.held_confirmed);
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(may_touch(&held, &pending, &actor("company-1"), &owner));
        let resolved = stored_case();
        assert_eq!(resolved.receipt_outcome.as_deref(), Some("confirmed"));
        assert!(may_touch(&held, &resolved, &actor("company-1"), &owner));
        assert!(!may_touch(&held, &resolved, &actor("company-2"), &owner));
        let mut denied = stored_case();
        denied.receipt_outcome = Some("denied".to_owned());
        assert!(!may_touch(&held, &denied, &actor("company-1"), &owner));
        let unknown = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        assert!(!unknown.held_confirmed);
        assert!(!may_touch(&unknown, &resolved, &actor("company-1"), &owner));
        let unheld = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            None,
        )
        .unwrap();
        assert!(!unheld.held_confirmed);
        assert!(!may_touch(&unheld, &resolved, &actor("company-1"), &owner));
    }

    #[test]
    fn held_confirmed_touch_on_existing_case_escalates_without_recording() {
        let owner = intent();
        let held = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(held.held_confirmed);
        assert!(held.record.is_none());
        let mut pending = stored_case();
        pending.receipt_outcome = None;
        pending.receipt_reason = None;
        pending.receipt_at = None;
        assert!(held_escalates(&held, &pending));
        assert!(opened_case(held_escalates(&held, &pending), Some(pending.clone())).is_some());
        let resolved = stored_case();
        assert_eq!(resolved.receipt_outcome.as_deref(), Some("confirmed"));
        assert!(held_escalates(&held, &resolved));
        assert!(opened_case(held_escalates(&held, &resolved), Some(resolved.clone())).is_some());
        for outcome in ["denied", "partial", "conflicted"] {
            let mut settled = stored_case();
            settled.receipt_outcome = Some(outcome.to_owned());
            assert!(!held_escalates(&held, &settled));
            assert!(opened_case(held_escalates(&held, &settled), Some(settled)).is_none());
        }
        let unknown = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        assert!(!unknown.held_confirmed);
        assert!(!held_escalates(&unknown, &pending));
        assert!(opened_case(held_escalates(&unknown, &pending), Some(pending)).is_none());
        let unheld = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            None,
        )
        .unwrap();
        assert!(!held_escalates(&unheld, &resolved));
    }

    #[test]
    fn held_unknown_outcome_requires_inbox_sync() {
        let mut outcome = QueuedReplayOutcome {
            command_id: "cmd-1".to_owned(),
            status: CommandStatus::AwaitingOutcome,
            payload_hash: "a".repeat(64),
            receipt: None,
            held: Some("PAIR_TRANSPORT_UNAVAILABLE".to_owned()),
            resent: false,
        };
        assert!(held_unknown(&outcome));
        outcome.status = CommandStatus::Conflicted;
        assert!(held_unknown(&outcome));
        outcome.held = None;
        assert!(!held_unknown(&outcome));
        outcome.held = Some("PAIR_TRANSPORT_UNAVAILABLE".to_owned());
        outcome.status = CommandStatus::NotYetSent;
        assert!(!held_unknown(&outcome));
        outcome.status = CommandStatus::AwaitingOutcome;
        outcome.receipt = Some(receipt(ReceiptOutcome::Confirmed));
        assert!(!held_unknown(&outcome));
    }

    #[test]
    fn pending_unknown_outcomes_open_case_even_when_current_rights_deny() {
        let revision = "b".repeat(64);
        let owner = intent();
        let pending = plan(&owner, CommandStatus::AwaitingOutcome, None, None).unwrap();
        let conflicted_pending = plan(&owner, CommandStatus::Conflicted, None, None).unwrap();
        for pending in [&pending, &conflicted_pending] {
            assert!(pending.open);
            assert!(pending.record.is_none());
            assert!(!pending.held_confirmed);
        }
        let expired = facts(&[policy(50, 500, 2, &revision)], &[grant(&revision)], &[], 600);
        assert!(!expired.current_allows);
        assert_eq!(offline_disposition(&expired), OfflineDisposition::Preserve);
        let current = facts(&[policy(50, 500, 2, &revision)], &[grant(&revision)], &[], 300);
        assert!(current.current_allows);
        assert_eq!(offline_disposition(&current), OfflineDisposition::Preserve);
        let mut revoked_pair = pair();
        revoked_pair.state = PairState::Revoked;
        revoked_pair.terminal_at = Some(300);
        let revoked = offline_facts(
            &intent(),
            &revoked_pair,
            &[policy(50, 500, 2, &revision)],
            &[grant(&revision)],
            &[],
            400,
        )
        .unwrap();
        assert!(!revoked.current_allows);
        assert_eq!(offline_disposition(&revoked), OfflineDisposition::Preserve);
        let historical = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            None,
        )
        .unwrap();
        assert!(!historical.open);
        assert!(historical.record.is_some());
        let held = plan(
            &owner,
            CommandStatus::Confirmed,
            Some(&receipt(ReceiptOutcome::Confirmed)),
            Some("FIELD_SHARING_REVOKED"),
        )
        .unwrap();
        assert!(held.open);
        assert!(held.record.is_none());
        assert!(held.held_confirmed);
    }
}
