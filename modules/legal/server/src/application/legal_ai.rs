//! Native Legal AI commands for the retained catch-all POST slice:
//! `ai.generate` (queue a proposal; generation stays with the wave-3 drain
//! worker) and `ai.apply` (accept a reviewed proposal as a new document
//! version). TS sources: `application/jobs.ts` `queueLegalAi` and
//! `application/operations.ts` `applyAiDraft`.
//!
//! Permission, input bounds and conflict gates run here before any port
//! call. Persistence, guards, replay, receipt, audit and outbox stay in
//! the PostgreSQL adapter's one transaction.
use crate::{
    application::operations::{OperationsError, OperationsFuture},
    domain::{
        auxiliary::LegalAuxiliaryActor,
        legal_records::{LegalRecord, sha256_hex},
    },
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};

pub const AI_APPLY_OPERATION: &str = "legal.ai.apply";
pub const AI_QUEUE_OPERATION: &str = "legal.ai.queue";
const AI_PERMISSION: &str = "legal.ai";
const EDIT_PERMISSION: &str = "legal.edit";

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

/// One queued/reviewed proposal row as the apply gate reads it.
#[derive(Clone, Debug)]
pub struct ProposedAi {
    pub source_version: i64,
    pub source_hash: String,
}

/// The two retained AI commands.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegalAiCommand {
    Queue {
        id: String,
        expected_version: i64,
        question: String,
    },
    Apply {
        id: String,
        expected_version: i64,
        proposal_id: String,
        name: String,
        body: String,
    },
}

impl LegalAiCommand {
    pub fn operation(&self) -> &'static str {
        match self {
            Self::Queue { .. } => AI_QUEUE_OPERATION,
            Self::Apply { .. } => AI_APPLY_OPERATION,
        }
    }
}

fn text(raw: &Value, field: &str, message: &'static str) -> Result<String, BusinessError> {
    raw.get(field)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid(message))
}

fn trimmed(
    raw: &Value,
    field: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let value = text(raw, field, message)?.trim().to_owned();
    let length = units(&value);
    if length < min || length > max {
        return Err(invalid(message));
    }
    Ok(value)
}

fn integer(
    raw: &Value,
    field: &str,
    message: &'static str,
) -> Result<i64, BusinessError> {
    raw.get(field)
        .and_then(Value::as_i64)
        .filter(|value| {
            raw.get(field)
                .and_then(Value::as_f64)
                .is_some_and(|number| number.fract() == 0.0 && number == *value as f64)
        })
        .ok_or_else(|| invalid(message))
}

/// Parse the retained AI wire (`legal.ai.queue` / `legal.ai.apply` inputs),
/// with the retained trim and UTF-16 length bounds.
pub fn parse_ai_command(raw: &Value) -> Result<LegalAiCommand, BusinessError> {
    match raw.get("action").and_then(Value::as_str) {
        Some("ai.generate") => Ok(LegalAiCommand::Queue {
            id: text(raw, "id", "Use a valid Legal AI queue request.")?,
            expected_version: integer(raw, "expectedVersion", "Use a valid Legal AI queue request.")?,
            question: trimmed(raw, "question", 3, 2000, "Use a valid Legal AI queue request.")?,
        }),
        Some("ai.apply") => {
            let expected_version =
                integer(raw, "expectedVersion", "Use a valid Legal AI apply request.")?;
            if expected_version <= 0 {
                return Err(invalid("Use a valid Legal AI apply request."));
            }
            Ok(LegalAiCommand::Apply {
                id: text(raw, "id", "Use a valid Legal AI apply request.")?,
                expected_version,
                proposal_id: text(raw, "proposalId", "Use a valid Legal AI apply request.")?,
                name: trimmed(raw, "name", 1, 200, "Use a valid Legal AI apply request.")?,
                body: trimmed(raw, "body", 1, 200_000, "Use a valid Legal AI apply request.")?,
            })
        }
        _ => Err(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "Unknown Legal action.",
        )),
    }
}

/// One serializable Legal AI unit. Every method borrows the caller's
/// connection; none opens an independent transaction.
pub trait LegalAiPorts {
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord>;
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>>;
    fn ai_enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, bool>;
    fn proposed_ai<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        proposal_id: &'a str,
        item_id: &'a str,
    ) -> OperationsFuture<'a, Option<ProposedAi>>;
    fn next_document_version<'a>(
        &'a mut self,
        item_id: &'a str,
    ) -> OperationsFuture<'a, i64>;
    /// The retained guard set at the item's current version: files/company
    /// locks, enabled settings, no active destruction, visible-current.
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        version: i64,
        key: &'a CommandKey,
    ) -> OperationsFuture<'a, ()>;
    fn require_ai_limit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        since: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn queue_proposal<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        item_id: &'a str,
        version: i64,
        source_hash: &'a str,
        question: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn reviewed_document<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        document_id: &'a str,
        item_id: &'a str,
        next: i64,
        name: &'a str,
        checksum: &'a str,
        bytes: i64,
        body: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    fn accept_proposal<'a>(
        &'a mut self,
        proposal_json: &'a str,
        proposal_id: &'a str,
    ) -> OperationsFuture<'a, ()>;
    fn advance_item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn event<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        event_id: &'a str,
        item_id: &'a str,
        action: &'a str,
        note: &'a str,
        version: i64,
        now: i64,
    ) -> OperationsFuture<'a, ()>;
    #[allow(clippy::too_many_arguments)]
    fn commit_receipt<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        result: Value,
        now: i64,
    ) -> OperationsFuture<'a, Value>;
}

fn require_ai(actor: &LegalAuxiliaryActor) -> Result<(), BusinessError> {
    if actor.can(AI_PERMISSION) {
        Ok(())
    } else {
        Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ))
    }
}

fn item_hash(item: &LegalRecord) -> Result<String, BusinessError> {
    let text = serde_json::to_string(item).map_err(|_| {
        conflict(
            "LEGAL_AI_CONFLICT",
            "The proposal or source changed. Request a fresh proposal.",
        )
    })?;
    Ok(sha256_hex(text.as_bytes()))
}

/// Execute `ai.generate`: `legal.ai` access, the Company AI-enabled gate,
/// then guards + rate limit + the queued proposal under the
/// `legal.ai.queue` receipt. The result is the retained `{id, version}` of
/// the accessed record; generation itself stays with the drain worker.
pub async fn execute_ai_queue_command<P: LegalAiPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    command: &LegalAiCommand,
    now: i64,
) -> Result<Value, OperationsError> {
    let LegalAiCommand::Queue {
        id,
        expected_version,
        question,
    } = command
    else {
        return Err(invalid("Use a valid Legal AI queue request.").into());
    };
    require_ai(actor).map_err(OperationsError::from)?;
    let item = ports.access(actor, id, AI_PERMISSION).await?;
    if !ports.ai_enabled(actor).await? {
        return Err(conflict(
            "LEGAL_AI_DISABLED",
            "The Company must enable Legal AI before documents can be sent to its configured provider.",
        )
        .into());
    }
    ports
        .guard_changes(actor, &item.id, *expected_version, key)
        .await?;
    ports.require_ai_limit(actor, key, now - 60_000).await?;
    let source_hash = item_hash(&item).map_err(OperationsError::from)?;
    ports
        .queue_proposal(
            actor,
            key,
            &item.id,
            item.version,
            &source_hash,
            question,
            now,
        )
        .await?;
    ports
        .commit_receipt(
            actor,
            key,
            request_hash,
            AI_QUEUE_OPERATION,
            &item.id,
            item.version,
            json!({"id": item.id, "version": item.version}),
            now,
        )
        .await
}

/// Execute `ai.apply`: `legal.ai` permission, replay, then the proposal
/// and source must still match the accessed draft at the expected
/// version. The reviewed document insert, proposal acceptance, item
/// advance and `ai.accepted` event commit under `legal.ai.apply`.
pub async fn execute_ai_apply_command<P: LegalAiPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    command: &LegalAiCommand,
    now: i64,
) -> Result<Value, OperationsError> {
    let LegalAiCommand::Apply {
        id,
        expected_version,
        proposal_id,
        name,
        body,
    } = command
    else {
        return Err(invalid("Use a valid Legal AI apply request.").into());
    };
    require_ai(actor).map_err(OperationsError::from)?;
    let item = ports.access(actor, id, EDIT_PERMISSION).await?;
    if let Some(prior) = ports
        .replay(actor, key, request_hash, AI_APPLY_OPERATION, &item.id, raw)
        .await?
    {
        return Ok(prior);
    }
    let conflict = || {
        OperationsError::from(conflict(
            "LEGAL_AI_CONFLICT",
            "The proposal or source changed. Request a fresh proposal.",
        ))
    };
    let proposal = ports
        .proposed_ai(actor, proposal_id, &item.id)
        .await?
        .ok_or_else(conflict)?;
    if proposal.source_version != item.version
        || proposal.source_hash != item_hash(&item).map_err(OperationsError::from)?
        || *expected_version != item.version
    {
        return Err(conflict());
    }
    if item.state != "draft" {
        return Err(invalid("Return this record to draft before accepting a proposal.").into());
    }
    let next = ports.next_document_version(&item.id).await?;
    let document_id = format!("legal-ai-document-{}", short_hash(key.as_str()));
    let checksum = sha256_hex(body.as_bytes());
    ports
        .guard_changes(actor, &item.id, item.version, key)
        .await?;
    ports
        .reviewed_document(
            actor,
            &document_id,
            &item.id,
            next,
            name,
            &checksum,
            body.len() as i64,
            body,
            now,
        )
        .await?;
    let acceptance = json!({
        "acceptance": {
            "documentId": document_id,
            "checksum": checksum,
            "reviewedBy": actor.user_id.as_str(),
            "reviewedAt": now,
        }
    })
    .to_string();
    ports.accept_proposal(&acceptance, proposal_id).await?;
    ports.advance_item(actor, &item.id, now).await?;
    let event_id = format!("legal-event-{}", short_hash(key.as_str()));
    ports
        .event(
            actor,
            &event_id,
            &item.id,
            "ai.accepted",
            &format!("Reviewed proposal {proposal_id}; document {document_id}"),
            item.version + 1,
            now,
        )
        .await?;
    ports
        .commit_receipt(
            actor,
            key,
            request_hash,
            AI_APPLY_OPERATION,
            &item.id,
            item.version + 1,
            json!({"id": item.id, "version": item.version + 1}),
            now,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None::<RecordId>,
            department_id: None::<RecordId>,
            role: "legal_manager".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
        }
    }

    fn code(error: OperationsError) -> &'static str {
        match error {
            OperationsError::Business(error) => error.code,
            OperationsError::Persistence(_) => "persistence",
        }
    }

    fn item(state: &str) -> LegalRecord {
        LegalRecord {
            id: "item-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            kind: "contract".into(),
            title: "Contract".into(),
            description: String::new(),
            classification: "internal".into(),
            country: "TH".into(),
            jurisdiction: String::new(),
            language: "th".into(),
            currency: "THB".into(),
            timezone: "Asia/Bangkok".into(),
            priority: "normal".into(),
            due_date: None,
            owner_id: "user-1".into(),
            created_by: "user-1".into(),
            state: state.into(),
            version: 3,
            created_at: 1,
            updated_at: 1,
            data: json!({}),
        }
    }

    #[derive(Default)]
    struct Fake {
        item: Option<LegalRecord>,
        replay: Option<Value>,
        replay_actor: Option<String>,
        enabled: bool,
        proposal: Option<ProposedAi>,
        calls: Vec<&'static str>,
    }

    impl LegalAiPorts for Fake {
        fn access<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, LegalRecord> {
            self.calls.push("access");
            let item = self.item.clone().unwrap();
            Box::pin(async move { Ok(item) })
        }
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
        ) -> OperationsFuture<'a, Option<Value>> {
            self.calls.push("replay");
            self.replay_actor = Some(actor.company_id.as_str().to_owned());
            let replay = self.replay.clone();
            Box::pin(async move { Ok(replay) })
        }
        fn ai_enabled<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
        ) -> OperationsFuture<'a, bool> {
            self.calls.push("ai_enabled");
            let enabled = self.enabled;
            Box::pin(async move { Ok(enabled) })
        }
        fn proposed_ai<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, Option<ProposedAi>> {
            self.calls.push("proposed_ai");
            let proposal = self.proposal.clone();
            Box::pin(async move { Ok(proposal) })
        }
        fn next_document_version<'a>(
            &'a mut self,
            _: &'a str,
        ) -> OperationsFuture<'a, i64> {
            self.calls.push("next_document_version");
            Box::pin(async move { Ok(2) })
        }
        fn guard_changes<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: i64,
            _: &'a CommandKey,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("guard_changes");
            Box::pin(async move { Ok(()) })
        }
        fn require_ai_limit<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("require_ai_limit");
            Box::pin(async move { Ok(()) })
        }
        #[allow(clippy::too_many_arguments)]
        fn queue_proposal<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: i64,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("queue_proposal");
            Box::pin(async move { Ok(()) })
        }
        #[allow(clippy::too_many_arguments)]
        fn reviewed_document<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: i64,
            _: &'a str,
            _: &'a str,
            _: i64,
            _: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("reviewed_document");
            Box::pin(async move { Ok(()) })
        }
        fn accept_proposal<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("accept_proposal");
            Box::pin(async move { Ok(()) })
        }
        fn advance_item<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("advance_item");
            Box::pin(async move { Ok(()) })
        }
        #[allow(clippy::too_many_arguments)]
        fn event<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> OperationsFuture<'a, ()> {
            self.calls.push("event");
            Box::pin(async move { Ok(()) })
        }
        #[allow(clippy::too_many_arguments)]
        fn commit_receipt<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            _: &'a CommandKey,
            _: &'a str,
            _: &'a str,
            _: &'a str,
            _: i64,
            result: Value,
            _: i64,
        ) -> OperationsFuture<'a, Value> {
            self.calls.push("commit_receipt");
            Box::pin(async move { Ok(result) })
        }
    }

    #[test]
    fn parse_enforces_bounds_and_actions() {
        let queue = parse_ai_command(&json!({
            "action": "ai.generate", "id": "item-1", "expectedVersion": 3,
            "question": "  Summarize this contract?  ",
        }))
        .unwrap();
        assert_eq!(
            queue,
            LegalAiCommand::Queue {
                id: "item-1".into(),
                expected_version: 3,
                question: "Summarize this contract?".into(),
            }
        );
        assert!(parse_ai_command(&json!({
            "action": "ai.generate", "id": "item-1", "expectedVersion": 3, "question": "no",
        }))
        .is_err());
        assert!(parse_ai_command(&json!({
            "action": "ai.apply", "id": "item-1", "expectedVersion": 0,
            "proposalId": "p-1", "name": "Doc", "body": "Text",
        }))
        .is_err());
        assert_eq!(
            parse_ai_command(&json!({"action": "ai.other"})).unwrap_err().code,
            "NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn queue_requires_permission_and_ai_enabled() {
        let key = CommandKey::new("command-key-one").unwrap();
        let command = parse_ai_command(&json!({
            "action": "ai.generate", "id": "item-1", "expectedVersion": 3,
            "question": "Summarize this contract?",
        }))
        .unwrap();
        let mut denied = Fake {
            item: Some(item("draft")),
            replay_actor: None,
            enabled: true,
            ..Fake::default()
        };
        let error = execute_ai_queue_command(
            &mut denied,
            &actor(&["legal.read"]),
            &key,
            "hash",
            &command,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "PERMISSION_REQUIRED");
        assert!(denied.calls.is_empty());

        let mut disabled = Fake {
            item: Some(item("draft")),
            replay_actor: None,
            enabled: false,
            ..Fake::default()
        };
        let error = execute_ai_queue_command(
            &mut disabled,
            &actor(&["legal.ai"]),
            &key,
            "hash",
            &command,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_AI_DISABLED");
        assert_eq!(disabled.calls, ["access", "ai_enabled"]);
    }

    #[tokio::test]
    async fn apply_replays_then_conflicts_on_stale_source() {
        let key = CommandKey::new("command-key-one").unwrap();
        let raw = json!({
            "action": "ai.apply", "id": "item-1", "expectedVersion": 3,
            "proposalId": "p-1", "name": "Doc", "body": "Reviewed text",
        });
        let command = parse_ai_command(&raw).unwrap();
        let mut replayed = Fake {
            item: Some(item("draft")),
            replay: Some(json!({"id": "item-1", "version": 4})),
            replay_actor: None,
            ..Fake::default()
        };
        let prior = execute_ai_apply_command(
            &mut replayed,
            &actor(&["legal.ai"]),
            &key,
            "hash",
            &raw,
            &command,
            100,
        )
        .await
        .unwrap();
        assert_eq!(prior, json!({"id": "item-1", "version": 4}));
        assert_eq!(replayed.calls, ["access", "replay"]);
        assert_eq!(replayed.replay_actor.as_deref(), Some("company-1"));

        let mut stale = Fake {
            item: Some(item("draft")),
            replay_actor: None,
            proposal: Some(ProposedAi {
                source_version: 2,
                source_hash: "other".into(),
            }),
            ..Fake::default()
        };
        let error = execute_ai_apply_command(
            &mut stale,
            &actor(&["legal.ai"]),
            &key,
            "hash",
            &raw,
            &command,
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_AI_CONFLICT");
    }

    #[tokio::test]
    async fn apply_writes_document_accepts_and_advances_in_order() {
        let key = CommandKey::new("command-key-one").unwrap();
        let raw = json!({
            "action": "ai.apply", "id": "item-1", "expectedVersion": 3,
            "proposalId": "p-1", "name": "Doc", "body": "Reviewed text",
        });
        let command = parse_ai_command(&raw).unwrap();
        let current = item("draft");
        let mut fake = Fake {
            item: Some(current.clone()),
            replay_actor: None,
            proposal: Some(ProposedAi {
                source_version: 3,
                source_hash: item_hash(&current).unwrap(),
            }),
            ..Fake::default()
        };
        let result = execute_ai_apply_command(
            &mut fake,
            &actor(&["legal.ai"]),
            &key,
            "hash",
            &raw,
            &command,
            100,
        )
        .await
        .unwrap();
        assert_eq!(result, json!({"id": "item-1", "version": 4}));
        assert_eq!(fake.replay_actor.as_deref(), Some("company-1"));
        assert_eq!(
            fake.calls,
            [
                "access",
                "replay",
                "proposed_ai",
                "next_document_version",
                "guard_changes",
                "reviewed_document",
                "accept_proposal",
                "advance_item",
                "event",
                "commit_receipt",
            ]
        );
    }
}
