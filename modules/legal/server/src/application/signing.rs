//! Native Legal signing commands.
//!
//! Faithful port of the retained application
//! (`modules/legal/server/src/application/signing.ts`). This release accepts
//! externally signed originals under independent review, so `signing.send`
//! refuses with the retained `LEGAL_SIGNING_DISABLED` conflict after its
//! retained access checks; `signing.view` (recording that the assigned
//! signer viewed the envelope), `signing.sign` (recording the assigned
//! signer's signature) and `signing.decline` (recording the assigned
//! signer's rejection reason) write, through the same serializable
//! receipt/audit/outbox unit as the other Legal command families.
use crate::domain::auxiliary::{LegalAuxiliaryActor, validate_reason};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type SigningError = PgTransactionError<BusinessError>;
pub type SigningFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, SigningError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SigningKind {
    Send,
    View,
    Sign,
    Decline,
}

#[derive(Clone, Debug)]
pub struct SigningCommand {
    pub kind: SigningKind,
    pub id: String,
    pub expected_version: i64,
    pub envelope_id: Option<String>,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SigningItemRow {
    pub kind: String,
    pub state: String,
    pub version: i64,
}

/// Retained `legal_rd_signing_envelope` projection fields the view rules read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SigningEnvelopeRow {
    pub id: String,
    pub state: String,
    pub signer_state: String,
    pub document_hash: String,
    pub expires_at: i64,
}

/// One serializable Legal signing unit. Every method borrows the caller's
/// connection; none opens an independent transaction.
#[allow(clippy::too_many_arguments)]
pub trait LegalSigningPorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> SigningFuture<'a, Option<Value>>;
    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> SigningFuture<'a, Option<SigningItemRow>>;
    fn require_purchased_read<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: &'a str,
    ) -> SigningFuture<'a, ()>;
    /// `legal_rd_settings_enabled` fact for the retained `legal.sign`
    /// access check on the send path.
    fn company_enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor)
    -> SigningFuture<'a, bool>;
    fn envelope<'a>(
        &'a mut self,
        envelope_id: &'a str,
        item_id: &'a str,
        user_id: &'a str,
    ) -> SigningFuture<'a, Option<SigningEnvelopeRow>>;
    /// Retained item guards for the view commit: advisory locks, no
    /// executing/completed destruction, settings enabled, visible item
    /// still at the expected version.
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
    ) -> SigningFuture<'a, ()>;
    /// Retained `legal_guard_signing_envelope`: the envelope is still sent
    /// and unexpired at `now`.
    fn envelope_guard<'a>(&'a mut self, envelope_id: &'a str, now: i64) -> SigningFuture<'a, ()>;
    fn signer_view<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        viewed_at: i64,
    ) -> SigningFuture<'a, ()>;
    fn signer_decline<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        declined_at: i64,
    ) -> SigningFuture<'a, ()>;
    fn signer_sign<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        signed_at: i64,
    ) -> SigningFuture<'a, ()>;
    /// Writes receipt, audit, outbox, the item version advance
    /// (compare-and-swap on the expected version) and the
    /// signing event (view/sign: document hash; decline: rejection reason) in the
    /// caller's transaction.
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> SigningFuture<'a, Value>;
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_REQUEST_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn refused() -> BusinessError {
    conflict(
        "LEGAL_SIGNING_DISABLED",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SigningWire {
    action: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    expected_version: Option<i64>,
    #[serde(default)]
    expires_at: Option<i64>,
    #[serde(default)]
    consent: Option<String>,
    #[serde(default)]
    envelope_id: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

/// Parse one signing command body against the retained zod schemas
/// (`legalEnvelopeInput` for send, `legalSigningActionInput` otherwise).
pub fn parse_signing_command(raw: &Value) -> Result<SigningCommand, BusinessError> {
    let wire: SigningWire = serde_json::from_value(raw.clone())
        .map_err(|_| invalid("Use a current Legal signing action."))?;
    let kind = match wire.action.as_str() {
        "signing.send" => SigningKind::Send,
        "signing.view" => SigningKind::View,
        "signing.sign" => SigningKind::Sign,
        "signing.decline" => SigningKind::Decline,
        _ => return Err(invalid("Use a current Legal signing action.")),
    };
    let id = wire
        .id
        .clone()
        .ok_or_else(|| invalid("Supply every required Legal signing field."))?;
    let expected_version = wire
        .expected_version
        .filter(|v| *v > 0)
        .ok_or_else(|| invalid("Use a current Legal record version."))?;
    if kind == SigningKind::Send {
        if wire.expires_at.is_none() {
            return Err(invalid("Supply every required Legal signing field."));
        }
        let consent = wire.consent.as_deref().unwrap_or_default().trim();
        if !(20..=10000).contains(&consent.encode_utf16().count()) {
            return Err(invalid("Record signer consent in 20 to 10,000 characters."));
        }
        return Ok(SigningCommand {
            kind,
            id,
            expected_version,
            envelope_id: None,
            reason: None,
        });
    }
    let envelope_id = wire
        .envelope_id
        .clone()
        .ok_or_else(|| invalid("Supply every required Legal signing field."))?;
    let reason = if kind == SigningKind::Decline {
        Some(validate_reason(wire.reason.as_deref().unwrap_or_default())?)
    } else {
        None
    };
    Ok(SigningCommand {
        kind,
        id,
        expected_version,
        envelope_id: Some(envelope_id),
        reason,
    })
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Legal record is unavailable in your current scope.",
    )
}

fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", message)
}

/// Execute one signing command. `request_hash` is the exact body hash used
/// by the retained receipt, so a lost view response replays the result.
#[allow(clippy::too_many_arguments)]
pub async fn execute_signing_command<P: LegalSigningPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    identifiers: &mut impl IdentifierSource,
    now: i64,
) -> Result<Value, SigningError> {
    let command = parse_signing_command(raw)?;
    match command.kind {
        SigningKind::Send => {
            // Retained order: `legal.sign` access (visible + enabled) runs
            // before the release refusal; no receipt is ever written.
            if !actor.can("legal.sign") {
                return Err(forbidden("Your selected role cannot sign Legal records.").into());
            }
            let Some(item) = ports.item(actor, &command.id).await? else {
                return Err(not_found().into());
            };
            if !ports.company_enabled(actor).await? {
                return Err(conflict(
                    "LEGAL_DISABLED",
                    "Legal is read-only until enabled for this Company.",
                )
                .into());
            }
            ports.require_purchased_read(actor, &item.kind).await?;
            Err(refused().into())
        }
        SigningKind::View | SigningKind::Sign | SigningKind::Decline => {
            let operation = match command.kind {
                SigningKind::Decline => "legal.signing.decline",
                SigningKind::Sign => "legal.signing.sign",
                _ => "legal.signing.view",
            };
            if !actor.can("legal.read") {
                return Err(forbidden("Your selected role cannot read Legal records.").into());
            }
            let item_id = command.id.clone();
            let Some(item) = ports.item(actor, &item_id).await? else {
                return Err(not_found().into());
            };
            ports.require_purchased_read(actor, &item.kind).await?;
            let envelope_id = command.envelope_id.as_deref().unwrap_or_default();
            let Some(envelope) = ports
                .envelope(envelope_id, &item_id, actor.user_id.as_str())
                .await?
            else {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "LEGAL_SIGNER",
                    "This envelope is not assigned to you.",
                )
                .into());
            };
            if let Some(prior) = ports
                .replay(actor, key, request_hash, operation, &item_id, raw)
                .await?
            {
                return Ok(prior);
            }
            if item.version != command.expected_version
                || envelope.state != "sent"
                || envelope.expires_at <= now
                || envelope.signer_state != "pending"
            {
                return Err(conflict(
                    "LEGAL_ENVELOPE_STATE",
                    "This envelope is no longer actionable.",
                )
                .into());
            }
            ports
                .guard_changes(actor, &item_id, command.expected_version)
                .await?;
            ports.envelope_guard(&envelope.id, now).await?;
            if command.kind == SigningKind::Decline {
                ports
                    .signer_decline(&envelope.id, actor.user_id.as_str(), now)
                    .await?;
            } else if command.kind == SigningKind::Sign {
                ports
                    .signer_sign(&envelope.id, actor.user_id.as_str(), now)
                    .await?;
            } else {
                ports
                    .signer_view(&envelope.id, actor.user_id.as_str(), now)
                    .await?;
            }
            let version = item.version + 1;
            let result = json!({"id": item_id, "version": version, "state": item.state});
            let event_id = identifiers.next().as_str().to_owned();
            let note = if command.kind == SigningKind::Decline {
                command.reason.as_deref().unwrap_or_default()
            } else {
                envelope.document_hash.as_str()
            };
            ports
                .commit(
                    actor,
                    key,
                    request_hash,
                    operation,
                    &item_id,
                    version,
                    command.expected_version,
                    &event_id,
                    note,
                    result,
                    now,
                )
                .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use std::collections::VecDeque;

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    struct Ids(VecDeque<&'static str>);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(self.0.pop_front().unwrap_or("event-fallback")).unwrap()
        }
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    #[derive(Default)]
    struct Fake {
        replay: Option<Value>,
        replay_owner: Option<(String, String, String)>,
        seen_replay: Option<(String, String, String, String, String)>,
        committed_op: Option<(String, String)>,
        item: Option<SigningItemRow>,
        purchase_denied: bool,
        enabled: bool,
        envelope: Option<SigningEnvelopeRow>,
        viewed: bool,
        declined: bool,
        signed: bool,
        committed: Option<Value>,
    }

    #[allow(clippy::too_many_arguments)]
    impl LegalSigningPorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _r: &'a Value,
        ) -> SigningFuture<'a, Option<Value>> {
            let scope = (
                actor.company_id.as_str().to_owned(),
                actor.user_id.as_str().to_owned(),
                actor.assignment_id.as_str().to_owned(),
            );
            self.seen_replay = Some((
                scope.0.clone(),
                scope.1.clone(),
                scope.2.clone(),
                operation.to_owned(),
                aggregate.to_owned(),
            ));
            if self.replay_owner.as_ref() == Some(&scope) {
                ok!(self.replay.clone())
            } else if self.replay_owner.is_some() {
                Box::pin(async move {
                    Err(conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "This command key belongs to a different request.",
                    )
                    .into())
                })
            } else {
                ok!(self.replay.clone())
            }
        }
        fn item<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
        ) -> SigningFuture<'a, Option<SigningItemRow>> {
            ok!(self.item.clone())
        }
        fn require_purchased_read<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a str,
        ) -> SigningFuture<'a, ()> {
            if self.purchase_denied {
                Box::pin(async move {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED",
                        "This Legal source requires its purchased capability or retained history.",
                    )
                    .into())
                })
            } else {
                ok!(())
            }
        }
        fn company_enabled<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
        ) -> SigningFuture<'a, bool> {
            ok!(self.enabled)
        }
        fn envelope<'a>(
            &'a mut self,
            _e: &'a str,
            _i: &'a str,
            _u: &'a str,
        ) -> SigningFuture<'a, Option<SigningEnvelopeRow>> {
            ok!(self.envelope.clone())
        }
        fn guard_changes<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _i: &'a str,
            _v: i64,
        ) -> SigningFuture<'a, ()> {
            ok!(())
        }
        fn envelope_guard<'a>(&'a mut self, _e: &'a str, _n: i64) -> SigningFuture<'a, ()> {
            ok!(())
        }
        fn signer_view<'a>(
            &'a mut self,
            _e: &'a str,
            _u: &'a str,
            _v: i64,
        ) -> SigningFuture<'a, ()> {
            self.viewed = true;
            ok!(())
        }
        fn signer_decline<'a>(
            &'a mut self,
            _e: &'a str,
            _u: &'a str,
            _d: i64,
        ) -> SigningFuture<'a, ()> {
            self.declined = true;
            ok!(())
        }
        fn signer_sign<'a>(
            &'a mut self,
            _e: &'a str,
            _u: &'a str,
            _s: i64,
        ) -> SigningFuture<'a, ()> {
            self.signed = true;
            ok!(())
        }
        #[allow(clippy::too_many_arguments)]
        fn commit<'a>(
            &'a mut self,
            _a: &'a LegalAuxiliaryActor,
            _k: &'a CommandKey,
            _h: &'a str,
            o: &'a str,
            ag: &'a str,
            _v: i64,
            _e: i64,
            _ev: &'a str,
            _n: &'a str,
            result: Value,
            _now: i64,
        ) -> SigningFuture<'a, Value> {
            self.committed_op = Some((o.to_owned(), ag.to_owned()));
            self.committed = Some(result.clone());
            ok!(result)
        }
    }

    fn run(
        fake: &mut Fake,
        actor: &LegalAuxiliaryActor,
        raw: Value,
    ) -> Result<Value, BusinessError> {
        let key = CommandKey::new("command-key-one").unwrap();
        let mut ids = Ids(VecDeque::from(["event-one"]));
        let result = futures_block_on(execute_signing_command(
            fake,
            actor,
            &key,
            "hash",
            &raw,
            &mut ids,
            1_767_225_600_000,
        ));
        match result {
            Ok(value) => Ok(value),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(error)) => {
                panic!("unexpected persistence error: {error:?}")
            }
        }
    }

    fn futures_block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::sync::Arc;
        use std::task::{Context, Poll, Wake};
        struct Nop;
        impl Wake for Nop {
            fn wake(self: Arc<Self>) {}
        }
        let waker = Arc::new(Nop).into();
        let mut cx = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn sent_item() -> SigningItemRow {
        SigningItemRow {
            kind: "contract".into(),
            state: "pending_signature".into(),
            version: 2,
        }
    }

    fn sent_envelope() -> SigningEnvelopeRow {
        SigningEnvelopeRow {
            id: "envelope-one".into(),
            state: "sent".into(),
            signer_state: "pending".into(),
            document_hash: "doc-hash".into(),
            expires_at: 1_767_225_600_000 + 86_400_000,
        }
    }

    #[test]
    fn view_records_and_commits() {
        let mut fake = Fake {
            item: Some(sent_item()),
            envelope: Some(sent_envelope()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"signing.view","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one"
        });
        let out = run(&mut fake, &actor(&["legal.read"]), raw).unwrap();
        assert!(fake.viewed);
        assert_eq!(out["version"], 3);
        assert_eq!(out["state"], "pending_signature");
    }

    #[test]
    fn sign_records_and_decline_records_reason() {
        let mut fake = Fake {
            item: Some(sent_item()),
            envelope: Some(sent_envelope()),
            ..Fake::default()
        };
        let sign = json!({
            "action":"signing.sign","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one"
        });
        let error = run(&mut fake, &actor(&[]), sign.clone()).unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert!(!fake.signed);
        let out = run(&mut fake, &actor(&["legal.read"]), sign).unwrap();
        assert!(fake.signed);
        assert!(!fake.declined);
        assert!(!fake.viewed);
        assert_eq!(out["version"], 3);
        assert_eq!(out["state"], "pending_signature");
        assert_eq!(
            fake.committed_op,
            Some(("legal.signing.sign".to_owned(), "item-one".to_owned()))
        );
        let decline = json!({
            "action":"signing.decline","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one","reason":"Terms not agreed"
        });
        let error = run(&mut fake, &actor(&[]), decline.clone()).unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let out = run(&mut fake, &actor(&["legal.read"]), decline).unwrap();
        assert!(fake.declined);
        assert_eq!(out["version"], 3);
        assert_eq!(
            fake.committed_op,
            Some(("legal.signing.decline".to_owned(), "item-one".to_owned()))
        );
        let short = json!({
            "action":"signing.decline","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one","reason":"no"
        });
        let error = run(&mut fake, &actor(&["legal.read"]), short).unwrap_err();
        assert_eq!(error.code, "LEGAL_REASON_REQUIRED");
    }

    #[test]
    fn send_checks_sign_access_then_refuses() {
        let mut fake = Fake {
            item: Some(sent_item()),
            enabled: true,
            ..Fake::default()
        };
        let raw = json!({
            "action":"signing.send","id":"item-one","expectedVersion":2,
            "expiresAt":1768000000000_i64,"consent":"I agree to sign this Legal document."
        });
        let error = run(&mut fake, &actor(&["legal.sign"]), raw.clone()).unwrap_err();
        assert_eq!(error.code, "LEGAL_SIGNING_DISABLED");
        let error = run(&mut fake, &actor(&["legal.read"]), raw).unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn send_consent_length_counts_utf16_units() {
        let send = |consent: String| {
            json!({
                "action":"signing.send","id":"item-one","expectedVersion":2,
                "expiresAt":1768000000000_i64,"consent":consent
            })
        };
        let astral = "\u{1F600}";
        assert!(parse_signing_command(&send(astral.repeat(10))).is_ok());
        assert_eq!(
            parse_signing_command(&send(astral.repeat(9))).unwrap_err().code,
            "LEGAL_REQUEST_INVALID"
        );
        assert!(parse_signing_command(&send(astral.repeat(5000))).is_ok());
        assert_eq!(
            parse_signing_command(&send(astral.repeat(5001))).unwrap_err().code,
            "LEGAL_REQUEST_INVALID"
        );
        let over = format!("{}{}", "a".repeat(9999), astral);
        assert_eq!(
            parse_signing_command(&send(over)).unwrap_err().code,
            "LEGAL_REQUEST_INVALID"
        );
        let mut fake = Fake {
            item: Some(sent_item()),
            enabled: true,
            purchase_denied: true,
            ..Fake::default()
        };
        let error = run(
            &mut fake,
            &actor(&["legal.sign"]),
            send(astral.repeat(10)),
        )
        .unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }

    #[test]
    fn view_rejects_unassigned_and_expired_envelopes() {
        let mut fake = Fake {
            item: Some(sent_item()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"signing.view","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one"
        });
        let error = run(&mut fake, &actor(&["legal.read"]), raw.clone()).unwrap_err();
        assert_eq!(error.code, "LEGAL_SIGNER");
        fake.envelope = Some(SigningEnvelopeRow {
            expires_at: 1_767_225_600_000,
            ..sent_envelope()
        });
        let error = run(&mut fake, &actor(&["legal.read"]), raw).unwrap_err();
        assert_eq!(error.code, "LEGAL_ENVELOPE_STATE");
    }

    #[test]
    fn view_replay_is_actor_scoped_and_retry_preserved() {
        let owner = actor(&["legal.read"]);
        let prior = json!({"id":"item-one","version":7,"state":"pending_signature"});
        let mut fake = Fake {
            replay: Some(prior.clone()),
            replay_owner: Some((
                owner.company_id.as_str().to_owned(),
                owner.user_id.as_str().to_owned(),
                owner.assignment_id.as_str().to_owned(),
            )),
            item: Some(sent_item()),
            envelope: Some(sent_envelope()),
            ..Fake::default()
        };
        let raw = json!({
            "action":"signing.view","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one"
        });
        let out = run(&mut fake, &owner, raw.clone()).unwrap();
        assert_eq!(out, prior);
        assert!(!fake.viewed);
        assert!(fake.committed.is_none());
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.0, "company-one");
        assert_eq!(seen.1, "user-one");
        assert_eq!(seen.3, "legal.signing.view");
        assert_eq!(seen.4, "item-one");
        let mut foreign = actor(&["legal.read"]);
        foreign.company_id = CompanyId::new("company-two").unwrap();
        let error = run(&mut fake, &foreign, raw).unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert!(!fake.viewed);
        assert!(fake.committed.is_none());
        let seen = fake.seen_replay.clone().unwrap();
        assert_eq!(seen.0, "company-two");
        assert_eq!(seen.3, "legal.signing.view");
        assert_eq!(seen.4, "item-one");
    }

    #[test]
    fn unpurchased_item_denies_view_and_send_before_writes() {
        let mut fake = Fake {
            item: Some(sent_item()),
            envelope: Some(sent_envelope()),
            purchase_denied: true,
            enabled: true,
            ..Fake::default()
        };
        let view = json!({
            "action":"signing.view","id":"item-one","expectedVersion":2,
            "envelopeId":"envelope-one"
        });
        let error = run(&mut fake, &actor(&["legal.read"]), view).unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        assert!(!fake.viewed);
        assert!(fake.committed.is_none());
        let send = json!({
            "action":"signing.send","id":"item-one","expectedVersion":2,
            "expiresAt":1768000000000_i64,"consent":"I agree to sign this Legal document."
        });
        let error = run(&mut fake, &actor(&["legal.sign"]), send).unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
    }
}
