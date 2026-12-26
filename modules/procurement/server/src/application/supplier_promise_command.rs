//! Native Procurement supplier promise record use case.
//!
//! Repository SQL stays on the caller's retained SERIALIZABLE Holding
//! transaction. The application checks the current Account/IAM policy before
//! any source read, resolves an exact idempotency receipt before a fresh write,
//! reads the current Commerce purchase source through the owner port, validates
//! the complete promise plan, records the immutable promise, advances the
//! Commerce order version with CAS, and writes the command receipt/audit/outbox
//! evidence in the same unit before validating persisted readback.
use crate::domain::supplier_promise_command::{
    PromiseSource, RecordSupplierPromiseCommand, SupplierPromiseAuthority,
    SupplierPromiseCommandActor, SupplierPromiseReadback, SupplierPromiseRecordReceipt,
    OPERATION, fingerprint, idempotency_conflict, incomplete_receipt, invalid_receipt, line_id,
    not_found, prepare_supplier_promise, promise_id, source_changed, validate_readback,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, TimestampMillis};
use std::future::Future;

pub type SupplierPromiseCommandFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct StoredSupplierPromiseReceipt {
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
    pub request_fingerprint: String,
    pub authority_json: Option<String>,
    pub result_json: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SupplierPromiseCommitPlan {
    pub key: CommandKey,
    pub operation: String,
    pub company_id: CompanyId,
    pub order_id: String,
    pub actor_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub promise_id: String,
    pub order_version: i64,
    pub kind: String,
    pub supplier_id: String,
    pub currency: String,
    pub required_date: String,
    pub confirmation_date: String,
    pub supplier_reference: String,
    pub evidence: String,
    pub lines: Vec<crate::domain::supplier_promise_command::PreparedPromiseLine>,
    pub now: TimestampMillis,
}

pub struct SupplierPromiseInsertReceipt<'a> {
    pub key: &'a str,
    pub operation: &'a str,
    pub actor: &'a SupplierPromiseCommandActor,
    pub request_fingerprint: &'a str,
    pub record_id: &'a str,
    pub result_json: &'a str,
    pub authority_json: &'a str,
    pub now: TimestampMillis,
}

/// Owner persistence and the single retained Commerce order-version effect.
///
/// `advance_order_version` is the same CAS statement the Commerce public
/// supplier-promise version port exports to the retained command. Composition
/// may replace that method with a Commerce-owned port, but it must remain inside
/// this caller-owned transaction and must return `true` only when exactly the
/// current order version advanced.
pub trait SupplierPromiseCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> SupplierPromiseCommandFuture<'a, Option<StoredSupplierPromiseReceipt>, Self::Error>;

    fn source<'a>(
        &'a mut self,
        actor: &'a SupplierPromiseCommandActor,
        order_id: &'a str,
    ) -> SupplierPromiseCommandFuture<'a, Option<PromiseSource>, Self::Error>;

    fn insert_promise<'a>(
        &'a mut self,
        plan: &'a SupplierPromiseCommitPlan,
    ) -> SupplierPromiseCommandFuture<'a, (), Self::Error>;

    fn advance_order_version<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
        expected_version: i64,
        now: TimestampMillis,
    ) -> SupplierPromiseCommandFuture<'a, bool, Self::Error>;

    fn insert_receipt<'a>(
        &'a mut self,
        receipt: &'a SupplierPromiseInsertReceipt<'a>,
    ) -> SupplierPromiseCommandFuture<'a, bool, Self::Error>;

    fn audit<'a>(
        &'a mut self,
        plan: &'a SupplierPromiseCommitPlan,
        receipt: &'a SupplierPromiseRecordReceipt,
        authority_json: &'a str,
    ) -> SupplierPromiseCommandFuture<'a, (), Self::Error>;

    fn outbox<'a>(
        &'a mut self,
        plan: &'a SupplierPromiseCommitPlan,
        receipt: &'a SupplierPromiseRecordReceipt,
        authority_json: &'a str,
    ) -> SupplierPromiseCommandFuture<'a, (), Self::Error>;

    fn readback<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
        promise_id: &'a str,
    ) -> SupplierPromiseCommandFuture<'a, Option<SupplierPromiseReadback>, Self::Error>;
}

fn authority_matches(saved: &str, current: &SupplierPromiseAuthority) -> bool {
    serde_json::from_str::<SupplierPromiseAuthority>(saved)
        .is_ok_and(|saved| {
            saved.user_id == current.user_id
                && saved.assignment_id == current.assignment_id
                && saved.company_id == current.company_id
                && saved.branch_id == current.branch_id
                && saved.department_id == current.department_id
                && saved.revision == current.revision
                && saved.assignment_version == current.assignment_version
        })
}

pub(crate) fn replay(
    stored: Option<StoredSupplierPromiseReceipt>,
    actor: &SupplierPromiseCommandActor,
    record_id: &str,
    request_fingerprint: &str,
) -> Result<Option<SupplierPromiseRecordReceipt>, BusinessError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    if stored.operation != OPERATION
        || stored.actor_id != actor.user_id
        || stored.record_id != record_id
        || stored.request_fingerprint != request_fingerprint
    {
        return Err(idempotency_conflict());
    }
    let Some(authority) = stored.authority_json else {
        return Err(invalid_receipt());
    };
    if !authority_matches(&authority, &SupplierPromiseAuthority::from_actor(actor)) {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        ));
    }
    let Some(result) = stored.result_json else {
        return Err(incomplete_receipt());
    };
    let receipt: SupplierPromiseRecordReceipt =
        serde_json::from_str(&result).map_err(|_| invalid_receipt())?;
    if receipt.id != record_id || receipt.promise_id.is_empty() || receipt.version < 1 {
        return Err(invalid_receipt());
    }
    Ok(Some(receipt))
}

/// Replay a Workflow-compatible receipt or the earlier native receipt, never
/// accepting an unrecognized fingerprint. The caller supplies a current actor
/// from its protected transaction and has already checked its authority.
#[cfg(test)]
pub(crate) fn replay_staged(
    stored: Option<StoredSupplierPromiseReceipt>,
    actor: &SupplierPromiseCommandActor,
    record_id: &str,
    key: &CommandKey,
    expected_version: i64,
    canonical: &str,
    native: &str,
) -> Result<Option<SupplierPromiseRecordReceipt>, BusinessError> {
    let Some(stored) = stored else { return Ok(None) };
    if stored.request_fingerprint == native {
        let receipt = replay(Some(stored), actor, record_id, native)?;
        return require_replay_result(receipt, key, expected_version);
    }
    if stored.operation != OPERATION || stored.actor_id != actor.user_id
        || stored.record_id != record_id || stored.request_fingerprint != canonical {
        return Err(idempotency_conflict());
    }
    let result = stored.result_json.ok_or_else(incomplete_receipt)?;
    let receipt: SupplierPromiseRecordReceipt = serde_json::from_str(&result).map_err(|_| invalid_receipt())?;
    if receipt.id != record_id { return Err(invalid_receipt()); }
    require_replay_result(Some(receipt), key, expected_version)
}

#[cfg(test)]
fn require_replay_result(
    receipt: Option<SupplierPromiseRecordReceipt>, key: &CommandKey, expected_version: i64,
) -> Result<Option<SupplierPromiseRecordReceipt>, BusinessError> {
    let Some(receipt) = receipt else { return Ok(None) };
    if receipt.promise_id != promise_id(key) || expected_version.checked_add(1) != Some(receipt.version) {
        return Err(invalid_receipt());
    }
    Ok(Some(receipt))
}

pub async fn record_supplier_promise<R: SupplierPromiseCommandRepository>(
    actor: &SupplierPromiseCommandActor,
    repository: &mut R,
    order_id: &str,
    input: &RecordSupplierPromiseCommand,
    key: &str,
    now: TimestampMillis,
) -> Result<SupplierPromiseRecordReceipt, R::Error> {
    actor.require_record(now)?;
    let validated = input.validate()?;
    let key = CommandKey::new(key)?;
    let order_id = erpx_platform_shared_server::public::RecordId::new(order_id)
        .map_err(|_| not_found())?
        .as_str()
        .to_owned();
    let request_fingerprint = fingerprint(actor, &order_id, input)?;
    if let Some(receipt) = replay(
        repository.receipt(key.as_str()).await?,
        actor,
        &order_id,
        &request_fingerprint,
    )? {
        return Ok(receipt);
    }
    let source = repository
        .source(actor, &order_id)
        .await?
        .ok_or_else(not_found)?;
    let prepared = prepare_supplier_promise(actor, &validated, source)?;
    if prepared.order.version != input.expected_version {
        return Err(source_changed().into());
    }
    let promise = promise_id(&key);
    let plan = SupplierPromiseCommitPlan {
        key: key.clone(),
        operation: OPERATION.to_owned(),
        company_id: actor.company_id.clone(),
        order_id: order_id.clone(),
        actor_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        branch_id: actor
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: actor
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        promise_id: promise.clone(),
        order_version: input.expected_version,
        kind: validated.kind.clone(),
        supplier_id: prepared.order.supplier_id.clone(),
        currency: prepared.order.currency.clone(),
        required_date: prepared.order.due_date.clone(),
        confirmation_date: validated.confirmation_date.clone(),
        supplier_reference: validated.supplier_reference.clone(),
        evidence: validated.evidence.clone(),
        lines: prepared.lines.clone(),
        now,
    };
    repository.insert_promise(&plan).await?;
    if !repository
        .advance_order_version(
            &actor.company_id,
            &order_id,
            input.expected_version,
            now,
        )
        .await?
    {
        return Err(source_changed().into());
    }
    let receipt = SupplierPromiseRecordReceipt {
        id: order_id.clone(),
        promise_id: promise.clone(),
        version: input.expected_version + 1,
    };
    let result_json = serde_json::to_string(&receipt).map_err(|_| invalid_receipt())?;
    let authority_json = serde_json::to_string(&SupplierPromiseAuthority::from_actor(actor))
        .map_err(|_| invalid_receipt())?;
    if !repository
        .insert_receipt(&SupplierPromiseInsertReceipt {
            key: key.as_str(),
            operation: OPERATION,
            actor,
            request_fingerprint: &request_fingerprint,
            record_id: &order_id,
            result_json: &result_json,
            authority_json: &authority_json,
            now,
        })
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    repository.audit(&plan, &receipt, &authority_json).await?;
    repository.outbox(&plan, &receipt, &authority_json).await?;
    let readback = repository
        .readback(&actor.company_id, &order_id, &promise)
        .await?
        .ok_or_else(invalid_receipt)?;
    validate_readback(&readback, &prepared, &promise, actor, now)?;
    Ok(receipt)
}

/// Public helper for owner HTTP adapters that only need an exact line identity.
pub fn promise_line_id(promise_id: &str, ordinal: i64) -> String {
    line_id(promise_id, ordinal)
}

#[cfg(test)]
mod staged_receipt_tests {
    use super::*;
    use erpx_platform_shared_server::public::RecordId;

    fn actor() -> SupplierPromiseCommandActor {
        SupplierPromiseCommandActor {
            user_id: "owner".into(), assignment_id: "assignment".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()), department_id: None,
            revision: 1, assignment_version: 1, permissions: vec![], modules: vec![], expires_at: 10,
        }
    }
    fn receipt(hash: &str, result: &str, authority: Option<String>) -> StoredSupplierPromiseReceipt {
        StoredSupplierPromiseReceipt {
            operation: OPERATION.into(), actor_id: "owner".into(), record_id: "order-1".into(),
            request_fingerprint: hash.into(), authority_json: authority, result_json: Some(result.into()),
        }
    }
    #[test]
    fn historical_schema_accepts_evidence_duplicates_before_fresh_policy() {
        let input = RecordSupplierPromiseCommand {
            expected_version: 1, kind: "confirmed".into(), confirmation_date: "2026-10-25".into(),
            supplier_reference: "REF-1".into(), evidence: "proof text".into(),
            attachment_set_ids: vec!["set-1".into(), "set-1".into()],
            lines: vec![crate::domain::supplier_promise_command::SupplierPromiseLineCommand {
                order_line_id: "line".into(), quantity: "0".into(), promised_date: "2026-10-26".into(),
            }],
        };
        assert!(input.validate_schema().is_ok());
        assert!(input.validate_for_stage(true).is_err());
        assert!(input.validate_for_stage(false).is_err());
    }
    #[test]
    fn staged_replay_accepts_known_hashes_only_and_validates_receipt_identity() {
        let actor = actor();
        let key = CommandKey::new("command-key-1").unwrap();
        let result = r#"{"id":"order-1","promiseId":"supplier-promise-command-key-1","version":2}"#;
        let authority = serde_json::to_string(&SupplierPromiseAuthority::from_actor(&actor)).unwrap();
        for saved in [receipt("canonical", result, None), receipt("native", result, Some(authority.clone()))] {
            assert!(replay_staged(Some(saved), &actor, "order-1", &key, 1, "canonical", "native").unwrap().is_some());
        }
        for saved in [receipt("other", result, None), receipt("canonical", r#"{"id":"other","promiseId":"supplier-promise-command-key-1","version":2}"#, None), receipt("canonical", r#"{"id":"order-1","promiseId":"supplier-promise-other","version":2}"#, None), receipt("canonical", r#"{"id":"order-1","promiseId":"supplier-promise-command-key-1","version":3}"#, None), receipt("native", result, None)] {
            assert!(replay_staged(Some(saved), &actor, "order-1", &key, 1, "canonical", "native").is_err());
        }
        let mut foreign = receipt("canonical", result, None);
        foreign.actor_id = "another-user".into();
        assert!(replay_staged(Some(foreign), &actor, "order-1", &key, 1, "canonical", "native").is_err());
        let mut wrong_operation = receipt("canonical", result, None);
        wrong_operation.operation = "other.command".into();
        assert!(replay_staged(Some(wrong_operation), &actor, "order-1", &key, 1, "canonical", "native").is_err());
    }
}
