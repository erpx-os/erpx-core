//! Talent candidate and privacy use cases.
//!
//! Ports supply current IAM authority, the owning serializable transaction,
//! replay and the committed readback. This layer never opens a transaction or
//! reads HTTP.
use crate::talent_purchase::application_talent_purchase::{
    TalentPurchaseFuture, TalentPurchaseRead, require_talent_history,
};
use crate::candidate::domain_candidate::{
    CREATE_OPERATION, CandidateReceipt, CandidateRequest, CandidateRow, CreatePlan,
    MAX_PRIVACY_EVENTS, PrivacyEventRow, PrivacyPlan, PrivacyRequest, access_changed,
    candidate_not_found, create_identity, create_plan, idempotency_conflict,
    legacy_privacy_authority_matches, legacy_privacy_identity, privacy_identity, privacy_plan,
    privacy_view_with_purchase, readback_invalid, require_privacy_permission,
    require_privacy_scope, require_privacy_view, source_invalid,
};
use crate::requisition::domain_receipt::ReceiptSnapshot;
use crate::requisition::domain_requisition::TalentActor;
use crate::talent_purchase::domain_talent_purchase::{
    TalentCapability, TalentEnforcementMode, TalentPurchaseControl,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, RecordId};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type CandidateFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

fn receipt_value(
    actor: &TalentActor,
    id: &str,
    operation: &str,
    request_hash: &str,
    receipt: Option<ReceiptSnapshot>,
) -> Result<Option<Value>, BusinessError> {
    let Some(receipt) = receipt else {
        return Ok(None);
    };
    if receipt.request_hash != request_hash
        || receipt.operation != operation
        || receipt.actor_id != actor.user_id.as_str()
        || receipt.record_id != id
    {
        return Err(idempotency_conflict());
    }
    let Some(authority_json) = receipt.authority_json.as_deref() else {
        return Ok(None);
    };
    let authority: Value = serde_json::from_str(authority_json).map_err(|_| readback_invalid())?;
    if authority["companyId"].as_str() != Some(actor.company_id.as_str())
        || authority["assignmentId"].as_str() != Some(actor.assignment_id.as_str())
    {
        return Err(idempotency_conflict());
    }
    let Some(result_json) = receipt.result_json.as_deref() else {
        return Ok(None);
    };
    let parsed: CandidateReceipt =
        serde_json::from_str(result_json).map_err(|_| readback_invalid())?;
    if parsed.id != id
        || parsed.version < 1
        || !matches!(parsed.status.as_str(), "active" | "withdrawn" | "erased")
        || parsed.privacy_hold.is_some() != operation.starts_with("talent.privacy.")
    {
        return Err(readback_invalid());
    }
    Ok(Some(parsed.to_wire()))
}

pub trait TalentCandidateCommandRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        write: bool,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error>;
    fn current_privacy_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        permission: &'a str,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error>;
    fn digest<'a>(&'a mut self, value: &'a str) -> CandidateFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> CandidateFuture<'a, Option<ReceiptSnapshot>, Self::Error>;
    fn candidate_for_update<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        id: &'a str,
    ) -> CandidateFuture<'a, Option<CandidateRow>, Self::Error>;
    fn commit_create<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        key: &'a str,
        plan: &'a CreatePlan,
        request_hash: &'a str,
    ) -> CandidateFuture<'a, Value, Self::Error>;
    fn commit_privacy<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        key: &'a str,
        plan: &'a PrivacyPlan,
        request_hash: &'a str,
    ) -> CandidateFuture<'a, Value, Self::Error>;
}

pub trait TalentCandidateReadRepository {
    type Error: From<BusinessError>;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        write: bool,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error>;
    fn current_privacy_authority<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        now: i64,
    ) -> CandidateFuture<'a, bool, Self::Error>;
    fn candidate<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        id: &'a str,
    ) -> CandidateFuture<'a, Option<CandidateRow>, Self::Error>;
    fn privacy_events<'a>(
        &'a mut self,
        actor: &'a TalentActor,
        id: &'a str,
    ) -> CandidateFuture<'a, Vec<PrivacyEventRow>, Self::Error>;
    /// The assignment's current version, bound by the strict-product
    /// source entry witness (the retained presentation captured the
    /// selected assignment version; a stale or missing version admits
    /// no purchased source).
    fn assignment_version<'a>(
        &'a mut self,
        actor: &'a TalentActor,
    ) -> CandidateFuture<'a, Option<i64>, Self::Error>;
}

async fn require_current<R: TalentCandidateCommandRepository>(
    repository: &mut R,
    actor: &TalentActor,
    write: bool,
    now: i64,
) -> Result<(), R::Error> {
    if !repository.current_authority(actor, write, now).await? {
        return Err(access_changed().into());
    }
    Ok(())
}

pub async fn create_candidate<R: TalentCandidateCommandRepository>(
    repository: &mut R,
    actor: &TalentActor,
    key: &CommandKey,
    input: &CandidateRequest,
    today: &str,
    now: i64,
) -> Result<Value, R::Error> {
    actor.require_write(now)?;
    let input = input.validate(today)?;
    require_current(repository, actor, true, now).await?;
    let id = crate::candidate::domain_candidate::candidate_id(key.as_str());
    let identity = create_identity(actor, key.as_str(), &id, &input);
    let hash = repository.digest(&identity).await?;
    if hash.chars().count() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(readback_invalid().into());
    }
    if let Some(prior) = receipt_value(
        actor,
        &id,
        CREATE_OPERATION,
        &hash,
        repository.receipt(key.as_str()).await?,
    )? {
        return Ok(prior);
    }
    let plan = create_plan(actor, key.as_str(), &input, now);
    repository
        .commit_create(actor, key.as_str(), &plan, &hash)
        .await
}

pub async fn change_candidate_privacy<R: TalentCandidateCommandRepository>(
    repository: &mut R,
    actor: &TalentActor,
    key: &CommandKey,
    id: &str,
    input: &PrivacyRequest,
    now: i64,
) -> Result<Value, R::Error> {
    change_candidate_privacy_with_receipt(repository, actor, key, id, input, now, None).await
}

/// Signed browser ingress supplies the same selected session as the retired
/// Workflow writer. Historical receipts are reusable only for that authority.
pub async fn change_candidate_privacy_with_legacy_session<R: TalentCandidateCommandRepository>(
    repository: &mut R,
    actor: &TalentActor,
    key: &CommandKey,
    id: &str,
    input: &PrivacyRequest,
    now: i64,
    session: &RecordId,
) -> Result<Value, R::Error> {
    change_candidate_privacy_with_receipt(repository, actor, key, id, input, now, Some(session))
        .await
}

async fn change_candidate_privacy_with_receipt<R: TalentCandidateCommandRepository>(
    repository: &mut R,
    actor: &TalentActor,
    key: &CommandKey,
    id: &str,
    input: &PrivacyRequest,
    now: i64,
    session: Option<&RecordId>,
) -> Result<Value, R::Error> {
    require_privacy_scope(actor, now)?;
    require_privacy_permission(actor, input.action)?;
    let input = input.validate()?;
    if erpx_platform_shared_server::public::RecordId::new(id.to_owned()).is_err() {
        return Err(candidate_not_found().into());
    }
    if !repository
        .current_privacy_authority(actor, input.action.permission(), now)
        .await?
    {
        return Err(access_changed().into());
    }
    let operation = input.action.operation();
    let identity = privacy_identity(actor, key.as_str(), id, &input);
    let hash = repository.digest(&identity).await?;
    if hash.chars().count() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(readback_invalid().into());
    }
    let receipt = repository.receipt(key.as_str()).await?;
    let mut legacy_hash = None;
    if let (Some(receipt), Some(session)) = (receipt.as_ref(), session)
        && receipt.request_hash != hash
        && receipt.operation == operation
        && receipt.actor_id == actor.user_id.as_str()
        && receipt.record_id == id
        && let Some(identity) = legacy_privacy_identity(actor, session, id, &input)?
    {
        let expected = repository.digest(&identity).await?;
        if expected == receipt.request_hash
            && let Some(authority_json) = receipt.authority_json.as_deref()
        {
            let authority = serde_json::from_str(authority_json).map_err(|_| readback_invalid())?;
            if legacy_privacy_authority_matches(actor, session, &authority) {
                legacy_hash = Some(expected);
            }
        }
    }
    if let Some(prior) = receipt_value(
        actor,
        id,
        &operation,
        legacy_hash.as_deref().unwrap_or(&hash),
        receipt,
    )? {
        return Ok(prior);
    }
    let row = repository
        .candidate_for_update(actor, id)
        .await?
        .ok_or_else(candidate_not_found)?;
    row.validate_source()?;
    if row.company_id != actor.company_id.as_str() {
        return Err(candidate_not_found().into());
    }
    let plan = privacy_plan(actor, &row, &input, key.as_str(), now)?;
    repository
        .commit_privacy(actor, key.as_str(), &plan, &hash)
        .await
}

/// Unreachable purchase port for the disabled-mode workspace read:
/// `require_talent_history` returns before touching the port in
/// disabled mode and the control snapshot is skipped, exactly as the
/// retained TypeScript gate short-circuited both.
struct DisabledPurchaseRead;

impl TalentPurchaseRead for DisabledPurchaseRead {
    fn check_history<'a>(
        &'a mut self,
        _company_id: &'a str,
        _capability: TalentCapability,
        _mode: TalentEnforcementMode,
        _now_ms: i64,
    ) -> TalentPurchaseFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }

    fn accesses<'a>(
        &'a mut self,
        _company_id: &'a str,
        _capabilities: &'a [TalentCapability],
        _mode: TalentEnforcementMode,
        _now_ms: i64,
    ) -> TalentPurchaseFuture<'a, Vec<TalentPurchaseControl>> {
        Box::pin(async move { Ok(Vec::new()) })
    }
}

async fn candidate_privacy_workspace_inner<
    R: TalentCandidateReadRepository,
    P: TalentPurchaseRead,
>(
    repository: &mut R,
    purchases: &mut P,
    actor: &TalentActor,
    id: &str,
    mode: TalentEnforcementMode,
    strict_product: bool,
    now: i64,
) -> Result<Value, R::Error> {
    require_privacy_view(actor, now)?;
    if erpx_platform_shared_server::public::RecordId::new(id.to_owned()).is_err() {
        return Err(candidate_not_found().into());
    }
    if !repository.current_privacy_authority(actor, now).await? {
        return Err(access_changed().into());
    }
    // Retained gate order: current authority above, then the purchased
    // history check, then (strict only) the purchased source entry.
    // Strict product presentation always resolves enforced, in every
    // configured mode; disabled non-strict carries no purchase at all.
    let effective_mode = if strict_product {
        TalentEnforcementMode::Enforced
    } else {
        mode
    };
    let purchase = if effective_mode == TalentEnforcementMode::Disabled {
        None
    } else {
        require_talent_history(
            purchases,
            actor.company_id.as_str(),
            &[TalentCapability::Candidates],
            effective_mode,
            now,
        )
        .await?;
        Some(
            purchases
                .accesses(
                    actor.company_id.as_str(),
                    &[TalentCapability::Candidates],
                    effective_mode,
                    now,
                )
                .await?
                .into_iter()
                .next()
                .ok_or_else(source_invalid)?,
        )
    };
    if strict_product {
        let version = actor.assignment_version;
        if !matches!(version, Some(value) if value >= 1)
            || repository.assignment_version(actor).await? != version
        {
            return Err(candidate_not_found().into());
        }
    }
    let row = repository
        .candidate(actor, id)
        .await?
        .ok_or_else(candidate_not_found)?;
    if row.company_id != actor.company_id.as_str() {
        return Err(candidate_not_found().into());
    }
    let events = repository.privacy_events(actor, id).await?;
    if events.len() > MAX_PRIVACY_EVENTS {
        return Err(source_invalid().into());
    }
    privacy_view_with_purchase(actor, &row, events, purchase.as_ref()).map_err(Into::into)
}

pub async fn candidate_privacy_workspace<R: TalentCandidateReadRepository>(
    repository: &mut R,
    actor: &TalentActor,
    id: &str,
    now: i64,
) -> Result<Value, R::Error> {
    candidate_privacy_workspace_inner(
        repository,
        &mut DisabledPurchaseRead,
        actor,
        id,
        TalentEnforcementMode::Disabled,
        false,
        now,
    )
    .await
}

/// Privacy workspace read with the retained purchase gate and
/// strict-product source entry: composition binds the Commercial
/// purchase port, the configured enforcement mode and the
/// presentation's strict-product flag. Enforced denial surfaces the
/// package error before any candidate row is read; shadow admits
/// every purpose; disabled non-strict carries no `purchase`.
pub async fn candidate_privacy_workspace_with_purchase<
    R: TalentCandidateReadRepository,
    P: TalentPurchaseRead,
>(
    repository: &mut R,
    purchases: &mut P,
    actor: &TalentActor,
    id: &str,
    mode: TalentEnforcementMode,
    strict_product: bool,
    now: i64,
) -> Result<Value, R::Error> {
    candidate_privacy_workspace_inner(repository, purchases, actor, id, mode, strict_product, now)
        .await
}
