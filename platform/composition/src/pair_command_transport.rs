use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, CommandIntent, CommandReceipt, CommandStatus, CommandTarget,
    CommandTransportOutcome, DecidePair, DetachApproval, DetachSuccessorProof,
    DetachWithClearanceOutcome, DetachWorkDisposition, DetachWorkItem, DetachWorkKind,
    FieldAccessGrant, FieldClass,
    FieldPublication, FieldRevocationTombstone, FieldSharingError, FieldSharingKey,
    FieldSharingPolicy, InstallationId, InstallationPair,
    InstallationPairRepository, PairCommandRepository, PairCommandTransport, PairDirection,
    PairFuture, PairReplayAfterLookup, PairReplayPrepare, PairState, PairVerifyPrepare,
    PgFieldSharing, ProjectedField, ProposePair, PublicationRegistry, ReceiptOutcome,
    TransportReply, admit_field_write, admits, command_payload_hash_targeted,
    cross_company_forbidden, decide_field_sharing, decide_installation_pair,
    detach_installation_pair_with_clearance, field_not_registered,
    field_publication_invalid, field_write_denied,
    finalize_replay_lookup, finalize_replay_send, finalize_verify_pair_command,
    field_revoked, fingerprint_mismatch, lookup_prepared_pair_verify, lookup_prepared_replay,
    pair_state_invalid, prepare_replay_lookup, prepare_verify_pair_command, project_publication,
    propose_installation_pair, propose_pair, send_prepared_replay, transport_command_not_found,
    transport_invalid, validate_revocation_tombstones,
};
use erpx_identity_access_server::public::field_sharing_replay::{
    QueuedReplayOutcome, QueuedReplayReport, QueuedReplayTrigger, reconcile_queued_pair_commands,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_catalog::{SealKey, VerifyingKey};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use rustls::client::danger::ServerCertVerifier;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub mod detach_auth;
pub mod handshake_auth;

pub const INSTALLATION_ID_HEADER: &str = "x-erpx-installation-id";
pub const INSTALLATION_FINGERPRINT_HEADER: &str = "x-erpx-installation-fingerprint";
pub const INSTALLATION_PUBLIC_KEY_HEADER: &str = "x-erpx-installation-public-key";
const BODY_LIMIT: usize = 128_000;
pub const DETACH_PROOF_MAX_AGE_MS: i64 = 86_400_000;

fn proof_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

fn poll_command_now(seeded_now: i64, started: Instant) -> i64 {
    seeded_now.saturating_add(started.elapsed().as_millis() as i64)
}

fn verify_finalize_now(seeded_now: i64, started: Instant) -> i64 {
    poll_command_now(seeded_now, started)
}

fn replay_lookup_finalize_now(seeded_now: i64, started: Instant) -> i64 {
    poll_command_now(seeded_now, started)
}

fn replay_send_finalize_now(seeded_now: i64, started: Instant) -> i64 {
    poll_command_now(seeded_now, started)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_TRANSPORT_UNAVAILABLE",
        "The peer installation did not answer.",
    )
}

fn destination_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_DESTINATION_UNAVAILABLE",
        "The destination installation is unavailable.",
    )
}

fn poll_config_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PAIR_REPLAY_POLL_CONFIG_INVALID",
        "The pair replay poll bounds are invalid.",
    )
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

pub(crate) fn sender_unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_SENDER_UNAUTHENTICATED",
        "The sending installation is not authenticated for this pair.",
    )
}

fn peer_not_configured() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_PEER_NOT_CONFIGURED",
        "No peer endpoint is configured for this pair.",
    )
}

fn peer_config_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PAIR_PEER_CONFIG_INVALID",
        "The configured peer endpoint or trust pin is invalid.",
    )
}

pub(crate) fn hex64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn unhex(value: &str) -> Option<Vec<u8>> {
    if !hex64(value) {
        return None;
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut index = 0;
    while index < bytes.len() {
        let high = (bytes[index] as char).to_digit(16)?;
        let low = (bytes[index + 1] as char).to_digit(16)?;
        out.push(((high << 4) | low) as u8);
        index += 2;
    }
    Some(out)
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn pin_matches(pinned: &str, der: &[u8]) -> bool {
    if !hex64(pinned) {
        return false;
    }
    let presented = sha256_hex(der);
    presented
        .bytes()
        .zip(pinned.bytes())
        .fold(0u8, |diff, (left, right)| diff | (left ^ right))
        == 0
}

fn business(error: FieldSharingError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => destination_unavailable(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairInstallationIdentity {
    pub installation_id: String,
    pub fingerprint: String,
    pub public_key: String,
}

#[cfg(feature = "private-field-api")]
impl PairInstallationIdentity {
    pub fn from_local(
        identity: &crate::private_development_api::LocalInstallationIdentity,
    ) -> Self {
        Self {
            installation_id: identity.installation_id().to_owned(),
            fingerprint: identity.fingerprint().to_owned(),
            public_key: identity.public_key().to_owned(),
        }
    }
}

impl PairInstallationIdentity {
    fn headers(&self) -> Vec<(String, String)> {
        vec![
            (
                INSTALLATION_ID_HEADER.to_owned(),
                self.installation_id.clone(),
            ),
            (
                INSTALLATION_FINGERPRINT_HEADER.to_owned(),
                self.fingerprint.clone(),
            ),
            (
                INSTALLATION_PUBLIC_KEY_HEADER.to_owned(),
                self.public_key.clone(),
            ),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairPeerDestination {
    pub base_url: String,
    pub tls_fingerprint: Option<String>,
}

impl PairPeerDestination {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            tls_fingerprint: None,
        }
    }

    pub fn pinned(base_url: impl Into<String>, tls_fingerprint: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            tls_fingerprint: Some(tls_fingerprint.into()),
        }
    }

    pub fn try_new(
        base_url: impl Into<String>,
        tls_fingerprint: Option<String>,
    ) -> Result<Self, BusinessError> {
        let destination = Self {
            base_url: base_url.into(),
            tls_fingerprint,
        };
        destination.validate()?;
        let parsed = peer_base(&destination.base_url).map_err(|_| peer_config_invalid())?;
        Ok(Self {
            base_url: parsed.to_string(),
            tls_fingerprint: destination.tls_fingerprint,
        })
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let parsed = peer_base(&self.base_url).map_err(|_| peer_config_invalid())?;
        match parsed.scheme() {
            "https" => match &self.tls_fingerprint {
                Some(pin) if hex64(pin) => Ok(()),
                _ => Err(peer_config_invalid()),
            },
            "http" => match &self.tls_fingerprint {
                None => Ok(()),
                Some(_) => Err(peer_config_invalid()),
            },
            _ => Err(peer_config_invalid()),
        }
    }
}

pub const PAIR_PEER_CONFIG_ENV: &str = "ERPX_PAIR_PEER_CONFIG";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairPeerDestinationInput {
    pub pair_id: String,
    pub base_url: String,
    #[serde(default)]
    pub tls_fingerprint: Option<String>,
}

pub fn pair_peer_destinations(
    inputs: Vec<PairPeerDestinationInput>,
) -> Result<BTreeMap<String, PairPeerDestination>, BusinessError> {
    if inputs.len() > REPLAY_POLL_MAX_PAIRS {
        return Err(peer_config_invalid());
    }
    let mut peers = BTreeMap::new();
    for input in inputs {
        RecordId::new(&input.pair_id).map_err(|_| peer_config_invalid())?;
        let destination = PairPeerDestination::try_new(input.base_url, input.tls_fingerprint)?;
        if peers.insert(input.pair_id, destination).is_some() {
            return Err(peer_config_invalid());
        }
    }
    validate_peer_map(&peers)?;
    Ok(peers)
}

pub fn pair_peer_destinations_from_json(
    raw: &str,
) -> Result<BTreeMap<String, PairPeerDestination>, BusinessError> {
    if raw.trim().is_empty() {
        return Err(peer_config_invalid());
    }
    let inputs: Vec<PairPeerDestinationInput> =
        serde_json::from_str(raw).map_err(|_| peer_config_invalid())?;
    pair_peer_destinations(inputs)
}

pub fn pair_peer_destinations_from_env()
-> Result<BTreeMap<String, PairPeerDestination>, BusinessError> {
    match std::env::var(PAIR_PEER_CONFIG_ENV) {
        Ok(raw) => pair_peer_destinations_from_json(&raw),
        Err(std::env::VarError::NotPresent) => Ok(BTreeMap::new()),
        Err(_) => Err(peer_config_invalid()),
    }
}

fn validate_peer_map(peers: &BTreeMap<String, PairPeerDestination>) -> Result<(), BusinessError> {
    if peers.len() > REPLAY_POLL_MAX_PAIRS {
        return Err(peer_config_invalid());
    }
    let mut bindings = BTreeSet::new();
    for (pair_id, destination) in peers {
        RecordId::new(pair_id).map_err(|_| peer_config_invalid())?;
        destination.validate()?;
        let parsed = peer_base(&destination.base_url).map_err(|_| peer_config_invalid())?;
        let binding = (
            parsed.scheme().to_owned(),
            parsed.host_str().unwrap_or_default().to_owned(),
            parsed.port_or_known_default(),
            parsed.path().trim_end_matches('/').to_owned(),
            destination.tls_fingerprint.clone(),
        );
        if !bindings.insert(binding) {
            return Err(peer_config_invalid());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairSenderIdentity {
    pub installation_id: String,
    pub fingerprint: String,
    pub public_key: Option<String>,
}

pub(crate) fn single_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok().map(ToOwned::to_owned)
}

impl PairSenderIdentity {
    pub fn from_headers(headers: &HeaderMap) -> Result<Self, BusinessError> {
        Ok(Self {
            installation_id: single_header(headers, INSTALLATION_ID_HEADER)
                .filter(|value| !value.is_empty())
                .ok_or_else(sender_unauthenticated)?,
            fingerprint: single_header(headers, INSTALLATION_FINGERPRINT_HEADER)
                .filter(|value| !value.is_empty())
                .ok_or_else(sender_unauthenticated)?,
            public_key: single_header(headers, INSTALLATION_PUBLIC_KEY_HEADER),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandFieldWire {
    pub app_id: String,
    pub module_id: String,
    pub record_type: String,
    pub field_id: String,
    pub value: i64,
    pub masked: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairChargeTargetWire {
    pub property_id: String,
    pub account_id: String,
    pub stay_id: String,
}

impl PairChargeTargetWire {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if proof_text(&self.property_id)
            && proof_text(&self.account_id)
            && proof_text(&self.stay_id)
        {
            Ok(())
        } else {
            Err(transport_invalid())
        }
    }
}

pub fn charge_target_domain(target: &PairChargeTargetWire) -> CommandTarget {
    CommandTarget {
        property_id: target.property_id.clone(),
        account_id: target.account_id.clone(),
        stay_id: target.stay_id.clone(),
    }
}

pub fn domain_target_wire(target: &CommandTarget) -> PairChargeTargetWire {
    PairChargeTargetWire {
        property_id: target.property_id.clone(),
        account_id: target.account_id.clone(),
        stay_id: target.stay_id.clone(),
    }
}

pub fn charge_payload_hash(
    pair_id: &RecordId,
    package_id: &str,
    kind: &str,
    purpose: &str,
    fields: &[ProjectedField<i64>],
    target: Option<&PairChargeTargetWire>,
) -> Result<String, BusinessError> {
    let domain_target = target.map(charge_target_domain);
    command_payload_hash_targeted(
        pair_id,
        package_id,
        kind,
        purpose,
        fields,
        domain_target.as_ref(),
    )
}

pub fn effective_charge_target(
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
) -> Option<PairChargeTargetWire> {
    target
        .cloned()
        .or_else(|| envelope.target.as_ref().map(domain_target_wire))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandEnvelopeWire {
    pub command_id: String,
    pub pair_id: String,
    pub company_id: String,
    pub package_id: String,
    pub kind: String,
    pub purpose: String,
    pub payload_hash: String,
    pub grant_revision: String,
    pub prepared_at: i64,
    pub fields: Vec<PairCommandFieldWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PairChargeTargetWire>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seal: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairCommandReceiptWire {
    pub command_id: String,
    pub pair_id: String,
    pub package_id: String,
    pub kind: String,
    pub payload_hash: String,
    pub outcome: String,
    pub reason: Option<String>,
    pub recorded_at: i64,
    pub checked_at: i64,
}

pub fn envelope_wire(envelope: &CommandEnvelope) -> PairCommandEnvelopeWire {
    envelope_wire_with_target(envelope, None)
}

pub fn envelope_wire_with_target(
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
) -> PairCommandEnvelopeWire {
    PairCommandEnvelopeWire {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.as_str().to_owned(),
        company_id: envelope.company_id.as_str().to_owned(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        purpose: envelope.purpose.clone(),
        payload_hash: envelope.payload_hash.clone(),
        grant_revision: envelope.grant_revision.clone(),
        prepared_at: envelope.prepared_at,
        fields: envelope
            .fields
            .iter()
            .map(|field| PairCommandFieldWire {
                app_id: field.key.app_id.clone(),
                module_id: field.key.module_id.clone(),
                record_type: field.key.record_type.clone(),
                field_id: field.key.field_id.clone(),
                value: field.value,
                masked: field.masked,
            })
            .collect(),
        target: target
            .cloned()
            .or_else(|| envelope.target.as_ref().map(domain_target_wire)),
        seal: None,
    }
}

pub fn validated_wire_target(
    wire: &PairCommandEnvelopeWire,
) -> Result<Option<PairChargeTargetWire>, BusinessError> {
    if let Some(target) = &wire.target {
        target.validate()?;
    }
    Ok(wire.target.clone())
}

pub fn envelope_from_wire(
    wire: &PairCommandEnvelopeWire,
) -> Result<CommandEnvelope, BusinessError> {
    Ok(CommandEnvelope {
        command_id: wire.command_id.clone(),
        pair_id: RecordId::new(wire.pair_id.clone()).map_err(|_| transport_invalid())?,
        company_id: CompanyId::new(wire.company_id.clone()).map_err(|_| transport_invalid())?,
        package_id: wire.package_id.clone(),
        kind: wire.kind.clone(),
        purpose: wire.purpose.clone(),
        payload_hash: wire.payload_hash.clone(),
        grant_revision: wire.grant_revision.clone(),
        prepared_at: wire.prepared_at,
        fields: wire
            .fields
            .iter()
            .map(|field| ProjectedField {
                key: FieldSharingKey {
                    app_id: field.app_id.clone(),
                    module_id: field.module_id.clone(),
                    record_type: field.record_type.clone(),
                    field_id: field.field_id.clone(),
                },
                value: field.value,
                masked: field.masked,
            })
            .collect(),
        target: wire.target.as_ref().map(charge_target_domain),
    })
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairHandshakeProposeWire {
    pub pair_id: String,
    pub initiator_installation_id: String,
    pub initiator_public_key: String,
    pub initiator_fingerprint: String,
    pub initiator_person_id: String,
    pub initiator_user_id: String,
    pub peer_installation_id: String,
    pub peer_fingerprint: String,
    pub holding_id: String,
    pub company_id: String,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub proposed_at: i64,
    pub expires_at: i64,
    pub signed_at_ms: i64,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairHandshakeConfirmWire {
    pub pair_id: String,
    pub approver_person_id: String,
    pub approver_user_id: String,
    pub peer_installation_id: String,
    pub peer_public_key: String,
    pub peer_fingerprint: String,
    pub holding_id: String,
    pub company_id: String,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub pair_version: i64,
    pub signed_at_ms: i64,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairHandshakeDenyWire {
    pub pair_id: String,
    pub reason_code: String,
    pub peer_installation_id: String,
    pub peer_public_key: String,
    pub peer_fingerprint: String,
    pub signed_at_ms: i64,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairHandshakeReceiptWire {
    pub pair_id: String,
    pub state: String,
    pub version: i64,
}

pub fn handshake_receipt_wire(pair: &InstallationPair) -> PairHandshakeReceiptWire {
    PairHandshakeReceiptWire {
        pair_id: pair.id.as_str().to_owned(),
        state: pair.state.as_str().to_owned(),
        version: pair.version,
    }
}

pub fn receipt_wire(receipt: &CommandReceipt) -> PairCommandReceiptWire {
    PairCommandReceiptWire {
        command_id: receipt.command_id.clone(),
        pair_id: receipt.pair_id.as_str().to_owned(),
        package_id: receipt.package_id.clone(),
        kind: receipt.kind.clone(),
        payload_hash: receipt.payload_hash.clone(),
        outcome: receipt.outcome.as_str().to_owned(),
        reason: receipt.reason.clone(),
        recorded_at: receipt.recorded_at,
        checked_at: receipt.checked_at,
    }
}

pub fn receipt_from_wire(wire: &PairCommandReceiptWire) -> Result<CommandReceipt, BusinessError> {
    Ok(CommandReceipt {
        command_id: wire.command_id.clone(),
        pair_id: RecordId::new(wire.pair_id.clone()).map_err(|_| transport_invalid())?,
        package_id: wire.package_id.clone(),
        kind: wire.kind.clone(),
        payload_hash: wire.payload_hash.clone(),
        outcome: ReceiptOutcome::parse(&wire.outcome).ok_or_else(transport_invalid)?,
        reason: wire.reason.clone(),
        recorded_at: wire.recorded_at,
        checked_at: wire.checked_at,
    })
}

pub type PairOwnerFuture<'a> =
    Pin<Box<dyn Future<Output = (ReceiptOutcome, Option<String>)> + Send + 'a>>;

pub type PairOwnerRecordedFuture<'a> =
    Pin<Box<dyn Future<Output = Option<(ReceiptOutcome, Option<String>)>> + Send + 'a>>;

pub const PAIR_CHARGE_TARGET_MISMATCH: &str = "PAIR_CHARGE_TARGET_MISMATCH";
pub const PAIR_CHARGE_TARGET_UNSUPPORTED: &str = "PAIR_CHARGE_TARGET_UNSUPPORTED";
pub const PAIR_CHARGE_TARGET_REQUIRED: &str = "PAIR_CHARGE_TARGET_REQUIRED";
pub const PAIR_CHARGE_TARGET_SEAL_REQUIRED: &str = "PAIR_CHARGE_TARGET_SEAL_REQUIRED";

fn charge_target_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PAIR_CHARGE_TARGET_REQUIRED,
        "A signed charge target is required.",
    )
}

fn charge_target_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        PAIR_CHARGE_TARGET_MISMATCH,
        "The charge target changed for this command.",
    )
}

fn charge_target_seal_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        PAIR_CHARGE_TARGET_SEAL_REQUIRED,
        "A sealed charge target is required.",
    )
}

pub trait PairCommandOwner: Send + Sync {
    fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a>;

    fn execute_addressed<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerFuture<'a> {
        match target {
            None => self.execute(envelope),
            Some(target) => {
                let code = if target.validate().is_err() {
                    transport_invalid().code.to_owned()
                } else {
                    PAIR_CHARGE_TARGET_UNSUPPORTED.to_owned()
                };
                Box::pin(async move { (ReceiptOutcome::Denied, Some(code)) })
            }
        }
    }

    fn recorded<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerRecordedFuture<'a> {
        let _ = (envelope, target);
        Box::pin(async move { None })
    }
}

pub struct DeniedPairCommandOwner;

impl PairCommandOwner for DeniedPairCommandOwner {
    fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        Box::pin(async {
            (
                ReceiptOutcome::Denied,
                Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED".to_owned()),
            )
        })
    }
}

pub const SCOPED_PAIR_COMMAND_SEEN_MAX: usize = 1024;

struct ScopedFlight {
    identity: String,
    waiters: Vec<Arc<tokio::sync::Notify>>,
    probe: bool,
}

struct ScopedSeen {
    completed: BTreeMap<String, (String, ReceiptOutcome, Option<String>)>,
    order: VecDeque<String>,
    in_flight: BTreeMap<String, ScopedFlight>,
}

fn seen_lock(seen: &Arc<std::sync::Mutex<ScopedSeen>>) -> std::sync::MutexGuard<'_, ScopedSeen> {
    seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct ScopedWaiter {
    seen: Arc<std::sync::Mutex<ScopedSeen>>,
    command_id: String,
    notify: Arc<tokio::sync::Notify>,
}

impl Drop for ScopedWaiter {
    fn drop(&mut self) {
        let mut seen = seen_lock(&self.seen);
        if let Some(flight) = seen.in_flight.get_mut(&self.command_id) {
            flight
                .waiters
                .retain(|waiter| !Arc::ptr_eq(waiter, &self.notify));
        }
    }
}

struct ScopedLeader {
    seen: Arc<std::sync::Mutex<ScopedSeen>>,
    command_id: String,
    identity: String,
    active: bool,
}

impl Drop for ScopedLeader {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let waiters = {
            let mut seen = seen_lock(&self.seen);
            match seen.in_flight.remove(&self.command_id) {
                Some(flight) if flight.identity == self.identity => flight.waiters,
                Some(flight) => {
                    seen.in_flight.insert(self.command_id.clone(), flight);
                    Vec::new()
                }
                None => Vec::new(),
            }
        };
        for waiter in &waiters {
            waiter.notify_one();
        }
    }
}

struct ScopedProbe {
    seen: Arc<std::sync::Mutex<ScopedSeen>>,
    command_id: String,
    identity: String,
    active: bool,
}

impl Drop for ScopedProbe {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let waiters = {
            let mut seen = seen_lock(&self.seen);
            match seen.in_flight.remove(&self.command_id) {
                Some(flight) if flight.probe && flight.identity == self.identity => {
                    flight.waiters
                }
                Some(flight) => {
                    seen.in_flight.insert(self.command_id.clone(), flight);
                    Vec::new()
                }
                None => Vec::new(),
            }
        };
        for waiter in &waiters {
            waiter.notify_one();
        }
    }
}

enum ScopedStep {
    Done((ReceiptOutcome, Option<String>)),
    Wait(ScopedWaiter, Pin<Box<tokio::sync::futures::OwnedNotified>>),
    Lead(ScopedLeader),
    Probe(ScopedProbe),
}

pub struct ScopedPairCommandOwner {
    owners: BTreeMap<String, Arc<dyn PairCommandOwner>>,
    seen: Arc<std::sync::Mutex<ScopedSeen>>,
}

impl ScopedPairCommandOwner {
    pub fn try_new(
        owners: BTreeMap<String, Arc<dyn PairCommandOwner>>,
    ) -> Result<Self, BusinessError> {
        for kind in owners.keys() {
            if !proof_text(kind) {
                return Err(transport_invalid());
            }
        }
        Ok(Self {
            owners,
            seen: Arc::new(std::sync::Mutex::new(ScopedSeen {
                completed: BTreeMap::new(),
                order: VecDeque::new(),
                in_flight: BTreeMap::new(),
            })),
        })
    }

    pub fn with_owner(
        mut self,
        kind: impl Into<String>,
        owner: Arc<dyn PairCommandOwner>,
    ) -> Result<Self, BusinessError> {
        let kind = kind.into();
        if !proof_text(&kind) {
            return Err(transport_invalid());
        }
        self.owners.insert(kind, owner);
        Ok(self)
    }
}

fn scoped_identity(envelope: &CommandEnvelope, target: Option<&PairChargeTargetWire>) -> String {
    match target {
        None => envelope.payload_hash.clone(),
        Some(target) => format!(
            "{}:{}",
            envelope.payload_hash,
            serde_json::to_string(target).unwrap_or_default()
        ),
    }
}

impl PairCommandOwner for ScopedPairCommandOwner {
    fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        self.execute_addressed(envelope, None)
    }

    fn execute_addressed<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerFuture<'a> {
        Box::pin(async move {
            if envelope.validate().is_err()
                || target.is_some_and(|target| target.validate().is_err())
            {
                return (
                    ReceiptOutcome::Denied,
                    Some(transport_invalid().code.to_owned()),
                );
            }
            let Some(owner) = self.owners.get(&envelope.kind) else {
                return (
                    ReceiptOutcome::Denied,
                    Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED".to_owned()),
                );
            };
            let owner = owner.clone();
            let identity = scoped_identity(envelope, target);
            let conflicted = || {
                (
                    ReceiptOutcome::Conflicted,
                    Some("PAIR_COMMAND_CONFLICTED".to_owned()),
                )
            };
            loop {
                let step = {
                    let mut seen = seen_lock(&self.seen);
                    if let Some((known, outcome, reason)) = seen.completed.get(&envelope.command_id)
                    {
                        ScopedStep::Done(if *known == identity {
                            (*outcome, reason.clone())
                        } else {
                            conflicted()
                        })
                    } else if let Some(flight) = seen.in_flight.get_mut(&envelope.command_id) {
                        if flight.identity != identity {
                            ScopedStep::Done(conflicted())
                        } else {
                            let notify = Arc::new(tokio::sync::Notify::new());
                            flight.waiters.push(notify.clone());
                            let mut notified = Box::pin(notify.clone().notified_owned());
                            notified.as_mut().enable();
                            ScopedStep::Wait(
                                ScopedWaiter {
                                    seen: self.seen.clone(),
                                    command_id: envelope.command_id.clone(),
                                    notify,
                                },
                                notified,
                            )
                        }
                    } else {
                        seen.in_flight.insert(
                            envelope.command_id.clone(),
                            ScopedFlight {
                                identity: identity.clone(),
                                waiters: Vec::new(),
                                probe: false,
                            },
                        );
                        ScopedStep::Lead(ScopedLeader {
                            seen: self.seen.clone(),
                            command_id: envelope.command_id.clone(),
                            identity: identity.clone(),
                            active: true,
                        })
                    }
                };
                match step {
                    ScopedStep::Done(outcome) => return outcome,
                    ScopedStep::Wait(waiter, notified) => {
                        notified.await;
                        drop(waiter);
                    }
                    ScopedStep::Lead(mut leader) => {
                        let outcome = owner.execute_addressed(envelope, target).await;
                        let waiters = {
                            let mut seen = seen_lock(&self.seen);
                            leader.active = false;
                            let flight = seen.in_flight.remove(&envelope.command_id);
                            if flight
                                .as_ref()
                                .is_some_and(|flight| flight.identity != identity)
                            {
                                seen.in_flight
                                    .insert(envelope.command_id.clone(), flight.unwrap());
                                Vec::new()
                            } else {
                                if matches!(
                                    outcome.0,
                                    ReceiptOutcome::Confirmed | ReceiptOutcome::Conflicted
                                ) && seen
                                    .completed
                                    .insert(
                                        envelope.command_id.clone(),
                                        (identity.clone(), outcome.0, outcome.1.clone()),
                                    )
                                    .is_none()
                                {
                                    seen.order.push_back(envelope.command_id.clone());
                                }
                                while seen.completed.len() > SCOPED_PAIR_COMMAND_SEEN_MAX {
                                    let Some(oldest) = seen.order.pop_front() else {
                                        break;
                                    };
                                    if oldest != envelope.command_id {
                                        seen.completed.remove(&oldest);
                                    }
                                }
                                flight.map(|flight| flight.waiters).unwrap_or_default()
                            }
                        };
                        for waiter in &waiters {
                            waiter.notify_one();
                        }
                        return outcome;
                    }
                    ScopedStep::Probe(_) => unreachable!(),
                }
            }
        })
    }

    fn recorded<'a>(
        &'a self,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
    ) -> PairOwnerRecordedFuture<'a> {
        Box::pin(async move {
            if envelope.validate().is_err()
                || target.is_some_and(|target| target.validate().is_err())
            {
                return Some((
                    ReceiptOutcome::Denied,
                    Some(transport_invalid().code.to_owned()),
                ));
            }
            let identity = scoped_identity(envelope, target);
            let Some(owner) = self.owners.get(&envelope.kind).cloned() else {
                return None;
            };
            let mut probed = false;
            loop {
                let step = {
                    let mut seen = seen_lock(&self.seen);
                    if let Some((known, outcome, reason)) =
                        seen.completed.get(&envelope.command_id)
                    {
                        Some(ScopedStep::Done(if *known == identity {
                            (*outcome, reason.clone())
                        } else {
                            (
                                ReceiptOutcome::Conflicted,
                                Some("PAIR_COMMAND_CONFLICTED".to_owned()),
                            )
                        }))
                    } else if let Some(flight) = seen.in_flight.get_mut(&envelope.command_id) {
                        if flight.identity != identity {
                            Some(ScopedStep::Done((
                                ReceiptOutcome::Conflicted,
                                Some("PAIR_COMMAND_CONFLICTED".to_owned()),
                            )))
                        } else {
                            let notify = Arc::new(tokio::sync::Notify::new());
                            flight.waiters.push(notify.clone());
                            let mut notified = Box::pin(notify.clone().notified_owned());
                            notified.as_mut().enable();
                            Some(ScopedStep::Wait(
                                ScopedWaiter {
                                    seen: self.seen.clone(),
                                    command_id: envelope.command_id.clone(),
                                    notify,
                                },
                                notified,
                            ))
                        }
                    } else if probed {
                        None
                    } else {
                        seen.in_flight.insert(
                            envelope.command_id.clone(),
                            ScopedFlight {
                                identity: identity.clone(),
                                waiters: Vec::new(),
                                probe: true,
                            },
                        );
                        Some(ScopedStep::Probe(ScopedProbe {
                            seen: self.seen.clone(),
                            command_id: envelope.command_id.clone(),
                            identity: identity.clone(),
                            active: true,
                        }))
                    }
                };
                match step {
                    Some(ScopedStep::Done(outcome)) => return Some(outcome),
                    Some(ScopedStep::Wait(waiter, notified)) => {
                        notified.await;
                        drop(waiter);
                    }
                    Some(ScopedStep::Probe(mut probe)) => {
                        probed = true;
                        let outcome = owner.recorded(envelope, target).await;
                        let (waiters, resolved) = {
                            let mut seen = seen_lock(&self.seen);
                            probe.active = false;
                            match seen.in_flight.remove(&envelope.command_id) {
                                Some(flight)
                                    if flight.probe && flight.identity == identity =>
                                {
                                    if let Some((outcome, reason)) = outcome {
                                        if matches!(
                                            outcome,
                                            ReceiptOutcome::Confirmed
                                                | ReceiptOutcome::Conflicted
                                        ) && seen
                                            .completed
                                            .insert(
                                                envelope.command_id.clone(),
                                                (identity.clone(), outcome, reason.clone()),
                                            )
                                            .is_none()
                                        {
                                            seen.order.push_back(envelope.command_id.clone());
                                        }
                                        while seen.completed.len()
                                            > SCOPED_PAIR_COMMAND_SEEN_MAX
                                        {
                                            let Some(oldest) = seen.order.pop_front() else {
                                                break;
                                            };
                                            if oldest != envelope.command_id {
                                                seen.completed.remove(&oldest);
                                            }
                                        }
                                        (flight.waiters, Some((outcome, reason)))
                                    } else {
                                        (flight.waiters, None)
                                    }
                                }
                                Some(flight) => {
                                    seen.in_flight
                                        .insert(envelope.command_id.clone(), flight);
                                    (Vec::new(), outcome)
                                }
                                None => (Vec::new(), outcome),
                            }
                        };
                        for waiter in &waiters {
                            waiter.notify_one();
                        }
                        if let Some(resolved) = resolved {
                            return Some(resolved);
                        }
                    }
                    Some(ScopedStep::Lead(_)) => unreachable!(),
                    None => return None,
                }
            }
        })
    }
}

pub const CHARGE_TO_ROOM_KIND: &str = "charge_to_room";
pub const CHARGE_TO_ROOM_PACKAGE: &str = "pos";

pub fn pair_command_kinds() -> [&'static str; 1] {
    [CHARGE_TO_ROOM_KIND]
}

pub fn charge_to_room_field_publications() -> Vec<FieldPublication> {
    vec![FieldPublication {
        key: FieldSharingKey {
            app_id: CHARGE_TO_ROOM_PACKAGE.to_owned(),
            module_id: CHARGE_TO_ROOM_PACKAGE.to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        },
        kind: FieldClass::Normal,
    }]
}

pub(crate) fn authenticate_sender(
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    kind: Option<&str>,
) -> Result<(), BusinessError> {
    let charge_exempt = kind == Some(CHARGE_TO_ROOM_KIND);
    if !hex64(&sender.fingerprint) {
        return Err(sender_unauthenticated());
    }
    if let Some(public_key) = &sender.public_key {
        let bound = unhex(public_key)
            .is_some_and(|bytes| sha256_hex(&bytes) == sender.fingerprint);
        if !bound {
            return Err(sender_unauthenticated());
        }
    }
    let is_initiator = sender.installation_id == pair.initiator_installation_id.as_str();
    let is_peer = sender.installation_id == pair.peer_installation_id.as_str();
    if !is_initiator && !is_peer {
        return Err(sender_unauthenticated());
    }
    if is_peer && sender.fingerprint != pair.peer_fingerprint {
        return Err(fingerprint_mismatch());
    }
    if is_initiator && !charge_exempt {
        let bound = sender.public_key.as_ref().is_some_and(|public_key| {
            unhex(public_key).is_some_and(|bytes| sha256_hex(&bytes) == sender.fingerprint)
        });
        if !bound {
            return Err(sender_unauthenticated());
        }
        if sender.fingerprint != pair.peer_fingerprint {
            return Err(fingerprint_mismatch());
        }
    }
    if let Some(local) = local {
        if sender.installation_id == local.installation_id {
            return Err(sender_unauthenticated());
        }
        let local_is_peer = local.installation_id == pair.peer_installation_id.as_str();
        let local_is_initiator = local.installation_id == pair.initiator_installation_id.as_str();
        let counterparty = (local_is_peer && is_initiator && !is_peer)
            || (local_is_initiator && is_peer && !is_initiator);
        if !counterparty {
            return Err(sender_unauthenticated());
        }
    }
    Ok(())
}

fn cross_company_pair(pair: &InstallationPair, company_id: &CompanyId) -> bool {
    company_id != &pair.company_id
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
}

enum Seg {
    N(String),
    I(Option<u64>),
}

fn segs(path: &str) -> Option<Vec<Seg>> {
    if path.is_empty()
        || path.chars().count() > 200
        || path.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let chars: Vec<char> = path.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && chars[i] != '.' && chars[i] != '[' && chars[i] != ']' {
            i += 1;
        }
        if i == start || (i < chars.len() && chars[i] == ']') {
            return None;
        }
        out.push(Seg::N(chars[start..i].iter().collect()));
        while i < chars.len() && chars[i] == '[' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != ']' {
                i += 1;
            }
            if i >= chars.len() {
                return None;
            }
            let text: String = chars[start..i].iter().collect();
            i += 1;
            if text.is_empty() {
                out.push(Seg::I(None));
            } else if text.bytes().all(|byte| byte.is_ascii_digit()) {
                out.push(Seg::I(Some(text.parse().ok()?)));
            } else {
                return None;
            }
        }
        if i >= chars.len() {
            break;
        }
        if chars[i] != '.' {
            return None;
        }
        i += 1;
        if i >= chars.len() {
            return None;
        }
    }
    Some(out)
}

fn key_matches(pattern: &FieldSharingKey, key: &FieldSharingKey) -> bool {
    if pattern.app_id != key.app_id
        || pattern.module_id != key.module_id
        || pattern.record_type != key.record_type
    {
        return false;
    }
    let (Some(pat), Some(val)) = (segs(&pattern.field_id), segs(&key.field_id)) else {
        return pattern.field_id == key.field_id;
    };
    pat.len() == val.len()
        && val.iter().all(|seg| !matches!(seg, Seg::I(None)))
        && pat.iter().zip(&val).all(|(left, right)| match (left, right) {
            (Seg::N(left), Seg::N(right)) => left == right,
            (Seg::I(None), Seg::I(Some(_))) => true,
            (Seg::I(left), Seg::I(right)) => left == right,
            _ => false,
        })
}

fn require_not_revoked(
    tombstones: &[FieldRevocationTombstone],
    policy: &FieldSharingPolicy,
    key: &FieldSharingKey,
) -> Result<(), BusinessError> {
    validate_revocation_tombstones(tombstones)?;
    policy.validate()?;
    if tombstones
        .iter()
        .any(|tombstone| tombstone.blocks_replay_for_key(policy, key))
    {
        return Err(field_revoked());
    }
    Ok(())
}

fn enforce_wildcard_ceiling(
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    wildcards: &[&FieldSharingPolicy],
    access_grants: &[FieldAccessGrant],
    tombstones: &[FieldRevocationTombstone],
    key: &FieldSharingKey,
    purpose: &str,
    value: i64,
    now: i64,
) -> Result<(), FieldSharingError> {
    if wildcards.len() != 1 {
        return Ok(());
    }
    let ceiling_policy = wildcards[0];
    if decide_field_sharing(
        pair,
        &[ceiling_policy.clone()],
        key,
        purpose,
        &pair.grant_revision,
        now,
    )
    .is_err()
    {
        return Ok(());
    }
    if tombstones
        .iter()
        .any(|tombstone| tombstone.blocks_replay_for_key(ceiling_policy, key))
    {
        return Ok(());
    }
    let mut matched: Vec<_> = access_grants
        .iter()
        .filter(|grant| {
            grant.key.field_id == "*"
                && grant.key.app_id == key.app_id
                && grant.key.module_id == key.module_id
                && grant.key.record_type == key.record_type
        })
        .collect();
    if matched.len() != 1 {
        return Ok(());
    }
    let ceiling_access = &matched.pop().unwrap().access;
    admit_field_write(
        pair,
        ceiling_policy,
        ceiling_access,
        value,
        &pair.grant_revision,
        now,
    )?;
    Ok(())
}

fn policy_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_STALE",
        "This field sharing policy is not at the current grant revision.",
    )
}

fn stale_denied(receipt: &CommandReceipt) -> bool {
    receipt.outcome == ReceiptOutcome::Denied
        && receipt.reason.as_deref() == Some("FIELD_SHARING_POLICY_STALE")
}

fn transient_denied(receipt: &CommandReceipt) -> bool {
    receipt.outcome == ReceiptOutcome::Denied
        && receipt.reason.as_deref() == Some("PAIR_DESTINATION_UNAVAILABLE")
}

async fn destination_gate<R>(
    repo: &mut R,
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
    now: i64,
) -> Result<(), FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    if cross_company_pair(pair, &envelope.company_id) {
        return Err(cross_company_forbidden().into());
    }
    if let Some(target) = target {
        target.validate()?;
        if envelope.kind != CHARGE_TO_ROOM_KIND {
            return Err(transport_invalid().into());
        }
    }
    if envelope.grant_revision != pair.grant_revision {
        return Err(policy_stale().into());
    }
    let grants = repo.load_app_grants(pair.id.as_str()).await?;
    admits(pair, &grants, &envelope.package_id, PairDirection::Transact, now)?;
    let registry = repo
        .load_publication_registry(pair.id.as_str())
        .await?
        .ok_or_else(field_not_registered)?;
    let input_fields: Vec<(FieldSharingKey, i64)> = envelope
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.value))
        .collect();
    let _projected =
        project_publication(pair, &registry, &envelope.purpose, now, &input_fields)?;
    let recomputed = charge_payload_hash(
        &pair.id,
        &envelope.package_id,
        &envelope.kind,
        &envelope.purpose,
        &envelope.fields,
        target,
    )?;
    if recomputed != envelope.payload_hash {
        return Err(transport_invalid().into());
    }
    if envelope
        .fields
        .iter()
        .any(|field| field.key.app_id != envelope.package_id)
    {
        return Err(field_publication_invalid().into());
    }
    let mut bound = envelope.clone();
    if bound.target.is_none() {
        bound.target = target.map(charge_target_domain);
    }
    crate::pair_field_masking::verify_masked_envelope(&registry, &bound, now)?;
    let policies = repo.load_policies(pair.id.as_str()).await?;
    let tombstones = repo.load_revocation_tombstones(pair.id.as_str()).await?;
    let access_grants = repo.load_field_access(pair.id.as_str()).await?;
    for field in &envelope.fields {
        let exact = policies
            .iter()
            .find(|row| row.pair_id == pair.id && row.key() == field.key);
        let mut defaulted: Vec<_> = policies
            .iter()
            .filter(|row| {
                row.pair_id == pair.id
                    && row.field_id == "*"
                    && row.app_id == field.key.app_id
                    && row.module_id == field.key.module_id
                    && row.record_type == field.key.record_type
            })
            .collect();
        let policy = match exact {
            Some(policy) => {
                decide_field_sharing(
                    pair,
                    &policies,
                    &field.key,
                    &envelope.purpose,
                    &pair.grant_revision,
                    now,
                )?;
                policy
            }
            None if defaulted.len() == 1 => {
                decide_field_sharing(
                    pair,
                    &policies,
                    &field.key,
                    &envelope.purpose,
                    &pair.grant_revision,
                    now,
                )?;
                defaulted.pop().unwrap()
            }
            None if defaulted.len() > 1 => {
                return Err(field_not_registered().into());
            }
            None => {
                let mut matched: Vec<_> = policies
                    .iter()
                    .filter(|row| row.pair_id == pair.id && key_matches(&row.key(), &field.key))
                    .collect();
                if matched.len() != 1 {
                    return Err(field_not_registered().into());
                }
                let policy = matched.pop().unwrap();
                let mut concrete = policy.clone();
                concrete.app_id = field.key.app_id.clone();
                concrete.module_id = field.key.module_id.clone();
                concrete.record_type = field.key.record_type.clone();
                concrete.field_id = field.key.field_id.clone();
                decide_field_sharing(
                    pair,
                    &[concrete],
                    &field.key,
                    &envelope.purpose,
                    &pair.grant_revision,
                    now,
                )?;
                policy
            }
        };
        require_not_revoked(&tombstones, policy, &field.key)?;
        let access = access_grants
            .iter()
            .find(|grant| grant.key == field.key)
            .or_else(|| {
                let mut matched: Vec<_> = access_grants
                    .iter()
                    .filter(|grant| {
                        grant.key.field_id == "*"
                            && grant.key.app_id == field.key.app_id
                            && grant.key.module_id == field.key.module_id
                            && grant.key.record_type == field.key.record_type
                    })
                    .collect();
                (matched.len() == 1).then(|| matched.pop().unwrap())
            })
            .or_else(|| {
                let mut matched: Vec<_> = access_grants
                    .iter()
                    .filter(|grant| key_matches(&grant.key, &field.key))
                    .collect();
                (matched.len() == 1).then(|| matched.pop().unwrap())
            })
            .map(|grant| &grant.access)
            .ok_or_else(field_write_denied)?;
        admit_field_write(pair, policy, access, field.value, &pair.grant_revision, now)?;
        if exact.is_some() {
            enforce_wildcard_ceiling(
                pair,
                &defaulted,
                &access_grants,
                &tombstones,
                &field.key,
                &envelope.purpose,
                field.value,
                now,
            )?;
        }
    }
    Ok(())
}

fn payload_hash_matches(
    pair_id: &RecordId,
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
) -> Result<bool, FieldSharingError> {
    Ok(charge_payload_hash(
        pair_id,
        &envelope.package_id,
        &envelope.kind,
        &envelope.purpose,
        &envelope.fields,
        target,
    )? == envelope.payload_hash)
}

pub async fn execute_pair_command_destination<R>(
    repo: &mut R,
    owner: &dyn PairCommandOwner,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    envelope: &CommandEnvelope,
    now: i64,
) -> Result<CommandReceipt, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    execute_pair_command_destination_addressed(
        repo, owner, sender, local, pair_id, envelope, None, now,
    )
    .await
}

pub async fn execute_pair_command_destination_addressed<R>(
    repo: &mut R,
    owner: &dyn PairCommandOwner,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
    now: i64,
) -> Result<CommandReceipt, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    envelope.validate()?;
    if envelope.pair_id.as_str() != pair_id {
        return Err(transport_invalid().into());
    }
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    authenticate_sender(&pair, sender, local, Some(envelope.kind.as_str()))?;
    if envelope.target.is_some()
        && target.is_some_and(|param| {
            envelope
                .target
                .as_ref()
                .is_some_and(|env_target| &domain_target_wire(env_target) != param)
        })
    {
        return Err(transport_invalid().into());
    }
    let effective_target = effective_charge_target(envelope, target);
    if let Some(existing) = repo.load_command_receipt(&envelope.command_id).await? {
        if existing.pair_id.as_str() != pair_id {
            return Err(transport_invalid().into());
        }
        if existing.payload_hash == envelope.payload_hash {
            if cross_company_pair(&pair, &envelope.company_id) {
                return Err(cross_company_forbidden().into());
            }
            if stale_denied(&existing) {
                if !payload_hash_matches(&pair.id, envelope, effective_target.as_ref())? {
                    return Err(transport_invalid().into());
                }
                let Some((outcome, reason)) =
                    owner.recorded(envelope, effective_target.as_ref()).await
                else {
                    return Err(policy_stale().into());
                };
                let mut reconciled = existing.clone();
                reconciled.outcome = outcome;
                reconciled.reason = reason;
                reconciled.checked_at = now;
                reconciled.validate()?;
                if let Err(error) = repo.save_command_receipt(&reconciled).await {
                    if let Some(stored) =
                        repo.load_command_receipt(&envelope.command_id).await?
                    {
                        if !stale_denied(&stored) {
                            return Ok(stored);
                        }
                        return Err(policy_stale().into());
                    }
                    return Err(error);
                }
                if let Some(stored) = repo.load_command_receipt(&envelope.command_id).await? {
                    if !stale_denied(&stored) {
                        return Ok(stored);
                    }
                }
                return Err(policy_stale().into());
            }
            if transient_denied(&existing) {
                if !payload_hash_matches(&pair.id, envelope, effective_target.as_ref())? {
                    return Err(transport_invalid().into());
                }
                let (outcome, reason) =
                    owner.execute_addressed(envelope, effective_target.as_ref()).await;
                let mut retried = existing.clone();
                retried.outcome = outcome;
                retried.reason = reason;
                retried.checked_at = now;
                if transient_denied(&retried) {
                    return Ok(retried);
                }
                retried.validate()?;
                if let Err(error) = repo.save_command_receipt(&retried).await {
                    if let Some(stored) =
                        repo.load_command_receipt(&envelope.command_id).await?
                    {
                        if !transient_denied(&stored) {
                            return Ok(stored);
                        }
                        return Ok(retried);
                    }
                    return Err(error);
                }
                if let Some(stored) = repo.load_command_receipt(&envelope.command_id).await? {
                    if !transient_denied(&stored) {
                        return Ok(stored);
                    }
                }
                return Ok(retried);
            }
            return Ok(existing);
        }
        let mut receipt = existing;
        receipt.outcome = ReceiptOutcome::Conflicted;
        receipt.reason = Some("PAIR_COMMAND_CONFLICTED".to_owned());
        receipt.recorded_at = now;
        receipt.checked_at = now;
        return Ok(receipt);
    }
    let existing_intent = repo.load_command_intent(&envelope.command_id).await?;
    if let Some(stored) = existing_intent.as_ref().filter(|intent| {
        intent.payload_hash != envelope.payload_hash || intent.pair_id != envelope.pair_id
    }) {
        let receipt = CommandReceipt {
            command_id: stored.command_id.clone(),
            pair_id: stored.pair_id.clone(),
            package_id: stored.package_id.clone(),
            kind: stored.kind.clone(),
            payload_hash: stored.payload_hash.clone(),
            outcome: ReceiptOutcome::Conflicted,
            reason: Some("PAIR_COMMAND_CONFLICTED".to_owned()),
            recorded_at: now,
            checked_at: now,
        };
        receipt.validate()?;
        repo.save_command_receipt(&receipt).await?;
        return Ok(repo
            .load_command_receipt(&envelope.command_id)
            .await?
            .unwrap_or(receipt));
    }
    let intent = CommandIntent {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.clone(),
        company_id: envelope.company_id.clone(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        purpose: envelope.purpose.clone(),
        payload_hash: envelope.payload_hash.clone(),
        grant_revision: envelope.grant_revision.clone(),
        prepared_at: envelope.prepared_at,
        sent_at: Some(now),
        fields: envelope.fields.clone(),
        target: effective_target.as_ref().map(charge_target_domain),
    };
    repo.save_command_intent(&intent).await?;
    let (outcome, reason) =
        match destination_gate(repo, &pair, envelope, effective_target.as_ref(), now).await {
            Ok(()) => {
                let executed = owner
                    .execute_addressed(envelope, effective_target.as_ref())
                    .await;
                (executed.0, executed.1)
            }
            Err(FieldSharingError::Business(error))
                if error.code == "FIELD_SHARING_POLICY_STALE" =>
            {
                if !payload_hash_matches(&pair.id, envelope, effective_target.as_ref())? {
                    return Err(transport_invalid().into());
                }
                match owner.recorded(envelope, effective_target.as_ref()).await {
                    Some(recorded) => (recorded.0, recorded.1),
                    None => return Err(policy_stale().into()),
                }
            }
            Err(FieldSharingError::Business(error)) => {
                (ReceiptOutcome::Denied, Some(error.code.to_owned()))
            }
            Err(error) => return Err(error),
        };
    let receipt = CommandReceipt {
        command_id: envelope.command_id.clone(),
        pair_id: envelope.pair_id.clone(),
        package_id: envelope.package_id.clone(),
        kind: envelope.kind.clone(),
        payload_hash: envelope.payload_hash.clone(),
        outcome,
        reason,
        recorded_at: now,
        checked_at: now,
    };
    receipt.validate()?;
    if stale_denied(&receipt) {
        return Err(policy_stale().into());
    }
    if transient_denied(&receipt) {
        return Ok(receipt);
    }
    repo.save_command_receipt(&receipt).await?;
    Ok(repo
        .load_command_receipt(&envelope.command_id)
        .await?
        .unwrap_or(receipt))
}

pub async fn lookup_pair_command_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    command_id: &str,
) -> Result<Option<CommandReceipt>, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    let receipt = repo.load_command_receipt(command_id).await?;
    let kind = receipt.as_ref().map(|row| row.kind.as_str());
    authenticate_sender(&pair, sender, local, kind)?;
    let receipt = receipt.filter(|row| row.pair_id.as_str() == pair_id);
    if receipt.as_ref().is_some_and(stale_denied) {
        return Err(policy_stale().into());
    }
    Ok(receipt)
}

pub async fn lookup_pair_command_destination_recorded<R>(
    repo: &mut R,
    owner: &dyn PairCommandOwner,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    command_id: &str,
    now: i64,
) -> Result<Option<CommandReceipt>, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    let receipt = repo.load_command_receipt(command_id).await?;
    let kind = receipt.as_ref().map(|row| row.kind.as_str());
    authenticate_sender(&pair, sender, local, kind)?;
    let Some(receipt) = receipt.filter(|row| row.pair_id.as_str() == pair_id) else {
        return Ok(None);
    };
    if !stale_denied(&receipt) {
        return Ok(Some(receipt));
    }
    let intent = repo.load_command_intent(command_id).await?;
    let Some(intent) = intent.filter(|intent| {
        intent.pair_id.as_str() == pair_id && intent.payload_hash == receipt.payload_hash
    }) else {
        return Err(policy_stale().into());
    };
    if cross_company_pair(&pair, &intent.company_id) {
        return Err(cross_company_forbidden().into());
    }
    let envelope = intent.envelope();
    let target = effective_charge_target(&envelope, None);
    if !payload_hash_matches(&pair.id, &envelope, target.as_ref())? {
        return Err(transport_invalid().into());
    }
    let Some((outcome, reason)) = owner.recorded(&envelope, target.as_ref()).await else {
        return Err(policy_stale().into());
    };
    let mut reconciled = receipt;
    reconciled.outcome = outcome;
    reconciled.reason = reason;
    reconciled.checked_at = now;
    reconciled.validate()?;
    if let Err(error) = repo.save_command_receipt(&reconciled).await {
        if let Some(stored) = repo.load_command_receipt(command_id).await? {
            if !stale_denied(&stored) && stored.pair_id.as_str() == pair_id {
                return Ok(Some(stored));
            }
            return Err(policy_stale().into());
        }
        return Err(error);
    }
    if let Some(stored) = repo.load_command_receipt(command_id).await? {
        if !stale_denied(&stored) && stored.pair_id.as_str() == pair_id {
            return Ok(Some(stored));
        }
    }
    Err(policy_stale().into())
}

fn detach_self_approval_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SELF_APPROVAL_FORBIDDEN",
        "Approvers from both sides, different from the proposer, must approve this detachment.",
    )
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairDetachApprovalWire {
    pub branch_approver_person_id: String,
    pub branch_approver_user_id: String,
    pub centre_approver_person_id: String,
    pub centre_approver_user_id: String,
    pub grant_revision: String,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub replacement_sign_in_approved: bool,
}

impl PairDetachApprovalWire {
    pub fn to_approval(&self) -> Result<DetachApproval, BusinessError> {
        Ok(DetachApproval {
            branch_approver_person_id: self.branch_approver_person_id.clone(),
            branch_approver_user_id: UserId::new(self.branch_approver_user_id.clone())
                .map_err(|_| transport_invalid())?,
            centre_approver_person_id: self.centre_approver_person_id.clone(),
            centre_approver_user_id: UserId::new(self.centre_approver_user_id.clone())
                .map_err(|_| transport_invalid())?,
            grant_revision: self.grant_revision.clone(),
            manifest_ref: self.manifest_ref.clone(),
            rollback_plan_ref: self.rollback_plan_ref.clone(),
            replacement_sign_in_approved: self.replacement_sign_in_approved,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PairDetachRequestWire {
    pub expected_version: i64,
    pub approval: PairDetachApprovalWire,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PairDetachWorkWire {
    pub item_id: String,
    pub kind: String,
    pub disposition: String,
    pub owner_person_id: String,
    pub carried_amount: Option<i64>,
    pub closure_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PairDetachProofWire {
    pub branch_approver_person_id: String,
    pub branch_approver_user_id: String,
    pub centre_approver_person_id: String,
    pub centre_approver_user_id: String,
    pub replacement_sign_in_approved: bool,
    pub verified_at: i64,
    pub grant_revision: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PairDetachPreflight {
    pub pair_id: String,
    pub state: String,
    pub version: i64,
    pub grant_revision: String,
    pub eligible: bool,
    pub reasons: Vec<String>,
    pub open_work: Option<Vec<PairDetachWorkWire>>,
    pub successor_proof: Option<PairDetachProofWire>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PairDetachClearanceWire {
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub closed_count: usize,
    pub reconciled_count: usize,
    pub carried_count: usize,
    pub decided_at: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct PairDetachOutcomeWire {
    pub pair_id: String,
    pub state: String,
    pub version: i64,
    pub terminal_at: Option<i64>,
    pub clearance: PairDetachClearanceWire,
}

fn push_reason(reasons: &mut Vec<String>, code: &str) {
    if !reasons.iter().any(|reason| reason == code) {
        reasons.push(code.to_owned());
    }
}

fn push_stored_proof_reasons(
    reasons: &mut Vec<String>,
    pair: &InstallationPair,
    proof: &DetachSuccessorProof,
    now: i64,
) {
    if proof.pair_id != pair.id
        || proof.branch_approver_person_id == proof.centre_approver_person_id
        || proof.branch_approver_user_id == proof.centre_approver_user_id
        || !proof.replacement_sign_in_approved
        || proof.verified_at <= 0
        || proof.verified_at > now
        || now.saturating_sub(proof.verified_at) > DETACH_PROOF_MAX_AGE_MS
    {
        push_reason(reasons, "DETACH_SUCCESSOR_PROOF_INVALID");
    }
    if proof.grant_revision != pair.grant_revision {
        push_reason(reasons, "DETACH_APPROVAL_STALE");
    }
    if proof.pair_version != pair.version {
        push_reason(reasons, "INSTALLATION_PAIR_REVISION_STALE");
    }
    if proof.agreement_ref != pair.agreement_ref
        || !proof_text(&proof.agreement_ref)
        || !proof_text(&pair.agreement_ref)
        || !proof_text(&proof.manifest_ref)
        || !proof_text(&proof.rollback_plan_ref)
        || proof.manifest_ref == proof.rollback_plan_ref
    {
        push_reason(reasons, "DETACH_SUCCESSOR_PROOF_INVALID");
    }
    if proof.branch_approver_person_id == pair.initiator_person_id
        || proof.centre_approver_person_id == pair.initiator_person_id
        || proof.branch_approver_user_id == pair.initiator_user_id
        || proof.centre_approver_user_id == pair.initiator_user_id
    {
        push_reason(reasons, "DETACH_SELF_APPROVAL_FORBIDDEN");
    }
}

fn verify_detach_crypto(
    pins: &detach_auth::DetachPins,
    pair: &erpx_identity_access_server::public::field_sharing::InstallationPair,
    local: Option<&PairInstallationIdentity>,
    sender: &PairSenderIdentity,
    proof: Option<&detach_auth::DetachProof>,
    now: i64,
    approval: Option<&DetachApproval>,
    expected_version: i64,
) -> bool {
    let (Some(local), Some(proof)) = (local, proof) else {
        return false;
    };
    let Ok(direction) =
        detach_auth::direction_for(pair, &local.installation_id, &sender.installation_id)
    else {
        return false;
    };
    let result = match approval {
        Some(approval) => detach_auth::verify_detach_write(
            pins,
            pair,
            &local.installation_id,
            &sender.installation_id,
            direction,
            approval,
            expected_version,
            proof,
            now,
        ),
        None => detach_auth::verify_detach_preflight(
            pins,
            pair,
            &local.installation_id,
            &sender.installation_id,
            direction,
            proof,
            now,
        ),
    };
    result.is_ok()
}

fn detach_work_blocker(item: &DetachWorkItem, now: i64) -> Option<&'static str> {
    if item.validate().is_err() {
        return Some("DETACH_WORK_INVALID");
    }
    if item.disposition == DetachWorkDisposition::CarriedOver
        && item.closure_at.is_some_and(|closure| closure <= now)
    {
        return Some("DETACH_WORK_INVALID");
    }
    match item.kind {
        DetachWorkKind::UnreconciledInventory => {
            if item.disposition != DetachWorkDisposition::Reconciled {
                return Some("DETACH_WORK_UNRESOLVED");
            }
        }
        DetachWorkKind::UnconfirmedTransaction => {
            if item.disposition == DetachWorkDisposition::CarriedOver {
                return Some("DETACH_WORK_UNRESOLVED");
            }
        }
        _ => {
            if item.disposition == DetachWorkDisposition::CarriedOver
                && !item.kind.allows_carry_over()
            {
                return Some("DETACH_WORK_UNRESOLVED");
            }
        }
    }
    None
}

pub async fn detach_pair_preflight_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    now: i64,
) -> Result<PairDetachPreflight, FieldSharingError>
where
    R: InstallationPairRepository<Error = FieldSharingError>,
{
    detach_pair_preflight_pinned_destination(
        repo,
        sender,
        local,
        pair_id,
        &detach_auth::DetachPins::empty(),
        None,
        now,
    )
    .await
}

pub async fn detach_pair_preflight_pinned_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    pins: &detach_auth::DetachPins,
    proof: Option<&detach_auth::DetachProof>,
    now: i64,
) -> Result<PairDetachPreflight, FieldSharingError>
where
    R: InstallationPairRepository<Error = FieldSharingError>,
{
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    authenticate_sender(&pair, sender, local, None)?;
    if !verify_detach_crypto(pins, &pair, local, sender, proof, now, None, 0) {
        let mut reasons = vec![sender_unauthenticated().code.to_owned()];
        if let Ok(stored) = repo.load_detach_successor_proof(pair.id.as_str()).await {
            push_stored_proof_reasons(&mut reasons, &pair, &stored, now);
        }
        return Ok(PairDetachPreflight {
            pair_id: pair.id.as_str().to_owned(),
            state: pair.state.as_str().to_owned(),
            version: pair.version,
            grant_revision: pair.grant_revision.clone(),
            eligible: false,
            reasons,
            open_work: None,
            successor_proof: None,
        });
    }
    let mut reasons: Vec<String> = Vec::new();
    if pair.state.is_terminal() {
        push_reason(&mut reasons, "PAIR_TERMINAL");
    } else if !matches!(pair.state, PairState::Active | PairState::Suspended) {
        push_reason(&mut reasons, "PAIR_STATE_INVALID");
    }
    if pair.initiator_company_id != pair.company_id || pair.peer_company_id != pair.company_id {
        push_reason(&mut reasons, cross_company_forbidden().code);
    }
    let open_work = match repo.load_detach_open_work(pair.id.as_str()).await {
        Ok(items) => {
            if items.len() > 500 {
                push_reason(&mut reasons, "DETACH_WORK_INVALID");
            }
            let mut seen = BTreeSet::new();
            for item in &items {
                if !seen.insert(item.item_id.as_str()) {
                    push_reason(&mut reasons, "DETACH_WORK_INVALID");
                }
                if let Some(code) = detach_work_blocker(item, now) {
                    push_reason(&mut reasons, code);
                }
            }
            Some(
                items
                    .iter()
                    .map(|item| PairDetachWorkWire {
                        item_id: item.item_id.clone(),
                        kind: item.kind.as_str().to_owned(),
                        disposition: item.disposition.as_str().to_owned(),
                        owner_person_id: item.owner_person_id.clone(),
                        carried_amount: item.carried_amount,
                        closure_at: item.closure_at,
                    })
                    .collect(),
            )
        }
        Err(error) => {
            push_reason(&mut reasons, business(error).code);
            None
        }
    };
    let proof_present = match repo.load_detach_successor_proof(pair.id.as_str()).await {
        Ok(proof) => {
            push_stored_proof_reasons(&mut reasons, &pair, &proof, now);
            true
        }
        Err(error) => {
            push_reason(&mut reasons, business(error).code);
            false
        }
    };
    let eligible = reasons.is_empty() && open_work.is_some() && proof_present;
    Ok(PairDetachPreflight {
        pair_id: pair.id.as_str().to_owned(),
        state: pair.state.as_str().to_owned(),
        version: pair.version,
        grant_revision: pair.grant_revision.clone(),
        eligible,
        reasons,
        open_work,
        successor_proof: None,
    })
}

pub async fn detach_pair_with_clearance_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    approval: &DetachApproval,
    expected_version: i64,
    now: i64,
) -> Result<DetachWithClearanceOutcome, FieldSharingError>
where
    R: InstallationPairRepository<Error = FieldSharingError>,
{
    detach_pair_with_clearance_pinned_destination(
        repo,
        sender,
        local,
        pair_id,
        approval,
        expected_version,
        &detach_auth::DetachPins::empty(),
        None,
        now,
    )
    .await
}

pub async fn detach_pair_with_clearance_pinned_destination<R>(
    repo: &mut R,
    sender: &PairSenderIdentity,
    local: Option<&PairInstallationIdentity>,
    pair_id: &str,
    approval: &DetachApproval,
    expected_version: i64,
    pins: &detach_auth::DetachPins,
    proof: Option<&detach_auth::DetachProof>,
    now: i64,
) -> Result<DetachWithClearanceOutcome, FieldSharingError>
where
    R: InstallationPairRepository<Error = FieldSharingError>,
{
    approval.validate()?;
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    authenticate_sender(&pair, sender, local, None)?;
    if !verify_detach_crypto(
        pins,
        &pair,
        local,
        sender,
        proof,
        now,
        Some(approval),
        expected_version,
    ) {
        return Err(sender_unauthenticated().into());
    }
    if approval.branch_approver_person_id == pair.initiator_person_id
        || approval.centre_approver_person_id == pair.initiator_person_id
        || approval.branch_approver_user_id == pair.initiator_user_id
        || approval.centre_approver_user_id == pair.initiator_user_id
    {
        return Err(detach_self_approval_forbidden().into());
    }
    detach_installation_pair_with_clearance(repo, pair_id, expected_version, approval, now).await
}

fn replay_held_outcome(intent: &CommandIntent, code: &str) -> QueuedReplayOutcome {
    QueuedReplayOutcome {
        command_id: intent.command_id.clone(),
        status: intent.status_without_receipt(),
        payload_hash: intent.payload_hash.clone(),
        receipt: None,
        held: Some(code.to_owned()),
        resent: false,
    }
}

fn replay_error_code(error: &FieldSharingError) -> String {
    match error {
        FieldSharingError::Business(business) => business.code.to_owned(),
        FieldSharingError::Persistence(_) => "PAIR_TRANSPORT_UNAVAILABLE".to_owned(),
    }
}

fn replay_receipt_matches(intent: &CommandIntent, receipt: &CommandReceipt) -> bool {
    receipt.command_id == intent.command_id
        && receipt.pair_id == intent.pair_id
        && receipt.package_id == intent.package_id
        && receipt.kind == intent.kind
        && receipt.payload_hash == intent.payload_hash
}

async fn persist_durable_replay_receipt<R>(
    repository: &mut R,
    intent: &CommandIntent,
    outcome: &mut QueuedReplayOutcome,
    now: i64,
) -> Result<(), FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    if outcome.command_id != intent.command_id {
        return Ok(());
    }
    let conflicted = outcome.status == CommandStatus::Conflicted
        && match outcome.receipt.as_ref() {
            Some(peer_receipt) => !replay_receipt_matches(intent, peer_receipt),
            None => outcome.held.is_some() && outcome.payload_hash == intent.payload_hash,
        };
    if !conflicted {
        if outcome.receipt.is_none() && outcome.resent && outcome.held.is_none() {
            outcome.held = Some("PAIR_TRANSPORT_UNAVAILABLE".to_owned());
        }
        return Ok(());
    }
    if let Some(existing) = repository.load_command_receipt(&intent.command_id).await? {
        outcome.receipt = Some(existing);
        return Ok(());
    }
    let receipt = CommandReceipt {
        command_id: intent.command_id.clone(),
        pair_id: intent.pair_id.clone(),
        package_id: intent.package_id.clone(),
        kind: intent.kind.clone(),
        payload_hash: intent.payload_hash.clone(),
        outcome: ReceiptOutcome::Conflicted,
        reason: Some("PAIR_COMMAND_CONFLICTED".to_owned()),
        recorded_at: now,
        checked_at: now,
    };
    receipt.validate()?;
    repository.save_command_receipt(&receipt).await?;
    if let Some(stored) = repository.load_command_receipt(&intent.command_id).await? {
        outcome.receipt = Some(stored);
    }
    Ok(())
}

async fn replay_one(
    pool: DatabasePool,
    pair_id: &str,
    intent: &CommandIntent,
    intent_now: i64,
    mut transport: HttpPairCommandTransport,
) -> QueuedReplayOutcome {
    let pair_owned = pair_id.to_owned();
    let command_owned = intent.command_id.clone();
    let intent_owned = intent.clone();
    let prepared = PgUnitOfWork::new(pool.clone())
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let pair_owned = pair_owned.clone();
            let command_owned = command_owned.clone();
            let intent_owned = intent_owned.clone();
            Box::pin(async move {
                let mut repo = PgFieldSharing::new(&mut *connection);
                match prepare_replay_lookup(&mut repo, &pair_owned, &command_owned, intent_now)
                    .await?
                {
                    PairReplayPrepare::Done(mut outcome) => {
                        persist_durable_replay_receipt(
                            &mut repo,
                            &intent_owned,
                            &mut outcome,
                            intent_now,
                        )
                        .await?;
                        Ok(PairReplayPrepare::Done(outcome))
                    }
                    lookup => Ok(lookup),
                }
            })
        })
        .await;
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return replay_held_outcome(intent, &replay_error_code(&error)),
    };
    let mut final_now = intent_now;
    let mut outcome = match prepared {
        PairReplayPrepare::Done(outcome) => outcome,
        PairReplayPrepare::Lookup(prepared) => {
            if let Err(error) =
                transport.remember_verified_intent_record(&prepared.intent, intent_now)
            {
                return replay_held_outcome(intent, error.code);
            }
            let lookup_started = Instant::now();
            let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
            let lookup_now = replay_lookup_finalize_now(intent_now, lookup_started);
            final_now = lookup_now;
            let lookup_now_tx = lookup_now;
            let intent_owned = intent.clone();
            let after = PgUnitOfWork::new(pool.clone())
                .run_once::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let intent_owned = intent_owned.clone();
                        Box::pin(async move {
                            let mut repo = PgFieldSharing::new(&mut *connection);
                            match finalize_replay_lookup(
                                &mut repo,
                                prepared,
                                lookup,
                                lookup_now_tx,
                            )
                            .await?
                            {
                                PairReplayAfterLookup::Done(mut outcome) => {
                                    persist_durable_replay_receipt(
                                        &mut repo,
                                        &intent_owned,
                                        &mut outcome,
                                        lookup_now_tx,
                                    )
                                    .await?;
                                    Ok(PairReplayAfterLookup::Done(outcome))
                                }
                                send => Ok(send),
                            }
                        })
                    },
                )
                .await;
            match after {
                Err(error) => return replay_held_outcome(intent, &replay_error_code(&error)),
                Ok(PairReplayAfterLookup::Done(outcome)) => outcome,
                Ok(PairReplayAfterLookup::Send(prepared_send)) => {
                    transport =
                        transport.with_source_registry(prepared_send.registry.clone());
                    let send_started = Instant::now();
                    let reply = send_prepared_replay(&mut transport, &prepared_send).await;
                    let send_now = replay_send_finalize_now(lookup_now, send_started);
                    final_now = send_now;
                    let send_now_tx = send_now;
                    let intent_owned = intent.clone();
                    let sent = PgUnitOfWork::new(pool.clone())
                        .run_once::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |connection| {
                                let intent_owned = intent_owned.clone();
                                Box::pin(async move {
                                    let mut repo = PgFieldSharing::new(&mut *connection);
                                    let mut outcome = finalize_replay_send(
                                        &mut repo,
                                        prepared_send,
                                        reply,
                                    )
                                    .await?;
                                    persist_durable_replay_receipt(
                                        &mut repo,
                                        &intent_owned,
                                        &mut outcome,
                                        send_now_tx,
                                    )
                                    .await?;
                                    Ok(outcome)
                                })
                            },
                        )
                        .await;
                    match sent {
                        Ok(outcome) => outcome,
                        Err(error) => {
                            return replay_held_outcome(intent, &replay_error_code(&error));
                        }
                    }
                }
            }
        }
    };
    let inbox =
        crate::pair_pos_inbox::sync_drain_outcome(pool, &outcome, final_now).await;
    if !inbox.is_synced()
        && matches!(
            outcome.status,
            CommandStatus::AwaitingOutcome | CommandStatus::Conflicted
        )
    {
        let code = inbox.code();
        outcome.held = Some(match outcome.held.take() {
            Some(previous) => format!("{previous};{code}"),
            None => code,
        });
    }
    outcome
}

pub async fn drain_pair_command_queue_per_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_id: &str,
    trigger: QueuedReplayTrigger,
    now: i64,
) -> Result<QueuedReplayReport, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
    T: PairCommandTransport<Error = FieldSharingError>,
{
    let mut queued = repository.load_queued_command_intents(pair_id).await?;
    queued.retain(|intent| intent.pair_id.as_str() == pair_id);
    queued.sort_by(|left, right| {
        left.prepared_at
            .cmp(&right.prepared_at)
            .then_with(|| left.command_id.cmp(&right.command_id))
    });
    let mut seen_ids = BTreeSet::new();
    queued.retain(|intent| seen_ids.insert(intent.command_id.clone()));
    queued.truncate(REPLAY_POLL_MAX_COMMANDS);
    let mut outcomes = Vec::with_capacity(queued.len());
    for intent in &queued {
        let command_ids = [intent.command_id.clone()];
        match reconcile_queued_pair_commands(
            repository,
            transport,
            pair_id,
            &command_ids,
            trigger,
            now,
        )
        .await
        {
            Ok(mut report) => {
                for outcome in &mut report.outcomes {
                    persist_durable_replay_receipt(repository, intent, outcome, now).await?;
                }
                outcomes.extend(report.outcomes);
            }
            Err(error) => {
                outcomes.push(replay_held_outcome(intent, &replay_error_code(&error)));
            }
        }
    }
    Ok(QueuedReplayReport { trigger, outcomes })
}

pub const REPLAY_POLL_MAX_COMMANDS: usize = 64;
pub const REPLAY_POLL_MAX_POLLS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairReplayPollConfig {
    pub max_commands_per_poll: usize,
    pub max_polls: usize,
    pub interval: Duration,
}

impl Default for PairReplayPollConfig {
    fn default() -> Self {
        Self {
            max_commands_per_poll: 16,
            max_polls: 4,
            interval: Duration::from_secs(30),
        }
    }
}

impl PairReplayPollConfig {
    pub fn new(
        max_commands_per_poll: usize,
        max_polls: usize,
        interval: Duration,
    ) -> Result<Self, BusinessError> {
        let config = Self {
            max_commands_per_poll,
            max_polls,
            interval,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let millis = self.interval.as_millis();
        if self.max_commands_per_poll == 0
            || self.max_commands_per_poll > REPLAY_POLL_MAX_COMMANDS
            || self.max_polls == 0
            || self.max_polls > REPLAY_POLL_MAX_POLLS
            || millis == 0
            || millis > 3_600_000
        {
            return Err(poll_config_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairReplayPollReport {
    pub trigger: QueuedReplayTrigger,
    pub outcomes: Vec<QueuedReplayOutcome>,
    pub polls: usize,
    pub remaining_queued: usize,
    pub budget_exhausted: bool,
}

pub const REPLAY_POLL_MAX_PAIRS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairReplayPollAllReport {
    pub trigger: QueuedReplayTrigger,
    pub reports: BTreeMap<String, PairReplayPollReport>,
    pub remaining_queued: usize,
    pub budget_exhausted: bool,
}

impl PairReplayPollAllReport {
    fn absorb(&mut self, pair_id: String, report: PairReplayPollReport) {
        self.remaining_queued += report.remaining_queued;
        self.budget_exhausted |= report.budget_exhausted;
        self.reports.insert(pair_id, report);
    }
}

pub async fn poll_pair_queues_on_recovery<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_ids: &[String],
    config: &PairReplayPollConfig,
    now: i64,
) -> Result<PairReplayPollAllReport, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
    T: PairCommandTransport<Error = FieldSharingError>,
{
    let (report, errors) =
        poll_pair_queues_on_recovery_isolated(repository, transport, pair_ids, config, now)
            .await?;
    match errors.into_values().next() {
        Some(error) => Err(error),
        None => Ok(report),
    }
}

pub async fn poll_pair_queues_on_recovery_isolated<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_ids: &[String],
    config: &PairReplayPollConfig,
    now: i64,
) -> Result<(PairReplayPollAllReport, BTreeMap<String, FieldSharingError>), FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
    T: PairCommandTransport<Error = FieldSharingError>,
{
    config.validate().map_err(FieldSharingError::from)?;
    if pair_ids.len() > REPLAY_POLL_MAX_PAIRS {
        return Err(poll_config_invalid().into());
    }
    let mut configured = BTreeSet::new();
    for pair_id in pair_ids {
        RecordId::new(pair_id).map_err(|_| FieldSharingError::from(poll_config_invalid()))?;
        if !configured.insert(pair_id.clone()) {
            return Err(poll_config_invalid().into());
        }
    }
    let started = Instant::now();
    let mut all = PairReplayPollAllReport {
        trigger: QueuedReplayTrigger::NetworkRecovered,
        reports: BTreeMap::new(),
        remaining_queued: 0,
        budget_exhausted: false,
    };
    let mut errors = BTreeMap::new();
    for pair_id in configured {
        let pair_now = poll_command_now(now, started);
        match poll_pair_command_queue_on_recovery(
            repository,
            transport,
            &pair_id,
            config,
            pair_now,
        )
        .await
        {
            Ok(report) => all.absorb(pair_id, report),
            Err(error) => {
                errors.insert(pair_id, error);
            }
        }
    }
    Ok((all, errors))
}

fn poll_made_progress(outcomes: &[QueuedReplayOutcome]) -> bool {
    outcomes.iter().any(|outcome| outcome.receipt.is_some())
}

fn outcome_unresolved(outcome: &QueuedReplayOutcome) -> bool {
    outcome.receipt.is_none()
}

pub async fn poll_pair_command_queue_on_recovery<R, T>(
    repository: &mut R,
    transport: &mut T,
    pair_id: &str,
    config: &PairReplayPollConfig,
    now: i64,
) -> Result<PairReplayPollReport, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
    T: PairCommandTransport<Error = FieldSharingError>,
{
    config.validate().map_err(FieldSharingError::from)?;
    let started = Instant::now();
    let trigger = QueuedReplayTrigger::NetworkRecovered;
    let mut outcomes = Vec::new();
    let mut polls = 0usize;
    let mut budget_exhausted = false;
    let mut unresolved: BTreeSet<String> = BTreeSet::new();
    for _ in 0..config.max_polls {
        let mut queued = repository.load_queued_command_intents(pair_id).await?;
        queued.retain(|intent| intent.pair_id.as_str() == pair_id);
        queued.retain(|intent| !unresolved.contains(&intent.command_id));
        queued.sort_by(|left, right| {
            left.prepared_at
                .cmp(&right.prepared_at)
                .then_with(|| left.command_id.cmp(&right.command_id))
        });
        let mut seen_ids = BTreeSet::new();
        queued.retain(|intent| seen_ids.insert(intent.command_id.clone()));
        if queued.is_empty() {
            break;
        }
        polls += 1;
        let capped = queued.len() > config.max_commands_per_poll;
        let batch: Vec<CommandIntent> = queued
            .into_iter()
            .take(config.max_commands_per_poll)
            .collect();
        let mut poll_outcomes = Vec::with_capacity(batch.len());
        for intent in &batch {
            let command_now = poll_command_now(now, started);
            let command_ids = [intent.command_id.clone()];
            match reconcile_queued_pair_commands(
                repository,
                transport,
                pair_id,
                &command_ids,
                trigger,
                command_now,
            )
            .await
            {
                Ok(mut report) => {
                    let mut failed: Option<String> = None;
                    for outcome in &mut report.outcomes {
                        if let Err(error) = persist_durable_replay_receipt(
                            repository,
                            intent,
                            outcome,
                            command_now,
                        )
                        .await
                        {
                            failed = Some(replay_error_code(&error));
                            break;
                        }
                    }
                    match failed {
                        Some(code) => {
                            poll_outcomes.push(replay_held_outcome(intent, &code));
                        }
                        None => poll_outcomes.extend(report.outcomes),
                    }
                }
                Err(error) => {
                    poll_outcomes.push(replay_held_outcome(intent, &replay_error_code(&error)));
                }
            }
        }
        for outcome in &poll_outcomes {
            if outcome_unresolved(outcome) {
                unresolved.insert(outcome.command_id.clone());
            }
        }
        let progress = poll_made_progress(&poll_outcomes);
        outcomes.extend(poll_outcomes);
        if !progress || !capped {
            break;
        }
        if polls >= config.max_polls {
            budget_exhausted = true;
            break;
        }
        tokio::time::sleep(config.interval).await;
    }
    let mut remaining = repository.load_queued_command_intents(pair_id).await?;
    remaining.retain(|intent| intent.pair_id.as_str() == pair_id);
    Ok(PairReplayPollReport {
        trigger,
        outcomes,
        polls,
        remaining_queued: remaining.len(),
        budget_exhausted,
    })
}

pub type PairDestinationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait PairCommandDestination: Send + Sync {
    fn execute<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt>;

    fn execute_addressed<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt> {
        match target {
            None => self.execute(pair_id, sender, envelope, now),
            Some(target) => {
                let code = if target.validate().is_err() {
                    transport_invalid().code.to_owned()
                } else {
                    PAIR_CHARGE_TARGET_UNSUPPORTED.to_owned()
                };
                let receipt = CommandReceipt {
                    command_id: envelope.command_id.clone(),
                    pair_id: envelope.pair_id.clone(),
                    package_id: envelope.package_id.clone(),
                    kind: envelope.kind.clone(),
                    payload_hash: envelope.payload_hash.clone(),
                    outcome: ReceiptOutcome::Denied,
                    reason: Some(code),
                    recorded_at: now,
                    checked_at: now,
                };
                Box::pin(async move { Ok(receipt) })
            }
        }
    }

    fn lookup<'a>(
        &'a self,
        pair_id: &'a str,
        command_id: &'a str,
        sender: &'a PairSenderIdentity,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<CommandReceipt>>;

    fn charge_verifier(&self) -> Option<VerifyingKey> {
        None
    }

    fn charge_registry<'a>(
        &'a self,
        pair_id: &'a str,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<PublicationRegistry>> {
        let _ = (pair_id, now);
        Box::pin(async move { Ok(None) })
    }
}

#[cfg(test)]
async fn seed_lookup<R>(
    repo: &mut R,
    transport: &mut HttpPairCommandTransport,
    pair_id: &str,
    command_id: &str,
) -> Result<Option<CommandIntent>, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let Some(intent) = repo.load_command_intent(command_id).await? else {
        return Ok(None);
    };
    if intent.pair_id.as_str() != pair_id {
        return Err(pair_not_found().into());
    }
    if let Some(receipt) = repo.load_command_receipt(command_id).await? {
        if receipt.pair_id.as_str() != pair_id {
            return Err(pair_not_found().into());
        }
    }
    transport
        .remember_verified_intent_record(&intent, intent.prepared_at)
        .map_err(FieldSharingError::from)?;
    Ok(Some(intent))
}

async fn prepare_verify_scoped<R>(
    repo: &mut R,
    pair_id: &str,
    command_id: &str,
    now: i64,
) -> Result<PairVerifyPrepare, FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let prepared = prepare_verify_pair_command(repo, command_id, now).await?;
    let scoped = match &prepared {
        PairVerifyPrepare::Done(outcome) => !outcome
            .receipt
            .as_ref()
            .is_some_and(|receipt| receipt.pair_id.as_str() != pair_id),
        PairVerifyPrepare::Ready(ready) => ready.intent.pair_id.as_str() == pair_id,
    };
    if scoped {
        Ok(prepared)
    } else {
        Err(pair_not_found().into())
    }
}

pub(crate) async fn load_pair_source_registry<R>(
    repo: &mut R,
    pair_id: &str,
) -> Result<(InstallationPair, Option<PublicationRegistry>), FieldSharingError>
where
    R: PairCommandRepository<Error = FieldSharingError>,
{
    let pair = repo
        .load_pair(pair_id)
        .await?
        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
    let registry = repo.load_publication_registry(pair.id.as_str()).await?;
    Ok((pair, registry))
}

pub struct PairCommandBackend {
    holdings: BTreeMap<String, DatabasePool>,
    owner: Arc<dyn PairCommandOwner>,
    local: Option<PairInstallationIdentity>,
    peers: BTreeMap<String, PairPeerDestination>,
    detach_pins: detach_auth::DetachPins,
    sealant: Option<PairEnvelopeSealant>,
    charge_verifier: Option<VerifyingKey>,
    source_registry: Option<PublicationRegistry>,
    handshake_signer: Option<handshake_auth::HandshakeSigner>,
}

impl PairCommandBackend {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        owner: Arc<dyn PairCommandOwner>,
        local: Option<PairInstallationIdentity>,
        peers: BTreeMap<String, PairPeerDestination>,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            owner,
            local,
            peers,
            detach_pins: detach_auth::DetachPins::empty(),
            sealant: None,
            charge_verifier: None,
            source_registry: None,
            handshake_signer: None,
        }
    }

    pub fn with_detach_pins(mut self, pins: detach_auth::DetachPins) -> Self {
        self.detach_pins = pins;
        self
    }

    pub fn with_handshake_signer(mut self, signer: handshake_auth::HandshakeSigner) -> Self {
        self.handshake_signer = Some(signer);
        self
    }

    pub fn handshake_signer(&self) -> Option<&handshake_auth::HandshakeSigner> {
        self.handshake_signer.as_ref()
    }

    pub fn with_charge_sealant(mut self, sealant: PairEnvelopeSealant) -> Self {
        self.sealant = Some(sealant);
        self
    }

    pub fn with_charge_verifier(mut self, verifier: VerifyingKey) -> Self {
        self.charge_verifier = Some(verifier);
        self
    }

    pub fn with_source_registry(mut self, registry: PublicationRegistry) -> Self {
        self.source_registry = Some(registry);
        self
    }

    pub fn detach_pins(&self) -> &detach_auth::DetachPins {
        &self.detach_pins
    }

    pub fn try_new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        owner: Arc<dyn PairCommandOwner>,
        local: Option<PairInstallationIdentity>,
        peers: BTreeMap<String, PairPeerDestination>,
    ) -> Result<Self, BusinessError> {
        validate_peer_map(&peers)?;
        Ok(Self::new(holdings, owner, local, peers))
    }

    pub fn transport(&self) -> HttpPairCommandTransport {
        let mut transport =
            HttpPairCommandTransport::new_pinned(self.peers.clone(), self.local.clone());
        if let Some(sealant) = &self.sealant {
            transport = transport.with_seal(sealant.clone());
        }
        if let Some(registry) = &self.source_registry {
            transport = transport.with_source_registry(registry.clone());
        }
        transport
    }

    pub fn transport_with_charge_target(
        &self,
        target: PairChargeTargetWire,
    ) -> HttpPairCommandTransport {
        self.transport().with_charge_target(target)
    }

    pub async fn detach_preflight(
        &self,
        pair_id: &str,
        sender: &PairSenderIdentity,
        now: i64,
    ) -> Result<PairDetachPreflight, BusinessError> {
        let pool = self.pool_for_pair(pair_id).await?;
        let local = self.local.clone();
        let sender = sender.clone();
        let pair_id = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let local = local.clone();
                let sender = sender.clone();
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    detach_pair_preflight_destination(
                        &mut repo,
                        &sender,
                        local.as_ref(),
                        &pair_id,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn detach_pair_with_clearance(
        &self,
        pair_id: &str,
        sender: &PairSenderIdentity,
        approval: &DetachApproval,
        expected_version: i64,
        now: i64,
    ) -> Result<DetachWithClearanceOutcome, BusinessError> {
        let pool = self.pool_for_pair(pair_id).await?;
        let local = self.local.clone();
        let sender = sender.clone();
        let approval = approval.clone();
        let pair_id = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let local = local.clone();
                let sender = sender.clone();
                let approval = approval.clone();
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    detach_pair_with_clearance_destination(
                        &mut repo,
                        &sender,
                        local.as_ref(),
                        &pair_id,
                        &approval,
                        expected_version,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn detach_preflight_pinned(
        &self,
        pair_id: &str,
        sender: &PairSenderIdentity,
        proof: &detach_auth::DetachProof,
        now: i64,
    ) -> Result<PairDetachPreflight, BusinessError> {
        let pool = self.pool_for_pair(pair_id).await?;
        let local = self.local.clone();
        let sender = sender.clone();
        let pins = self.detach_pins.clone();
        let proof = proof.clone();
        let pair_id = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let local = local.clone();
                let sender = sender.clone();
                let pins = pins.clone();
                let proof = proof.clone();
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    detach_pair_preflight_pinned_destination(
                        &mut repo,
                        &sender,
                        local.as_ref(),
                        &pair_id,
                        &pins,
                        Some(&proof),
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
    }

    fn bootstrap_pool(&self) -> Result<DatabasePool, BusinessError> {
        if self.holdings.len() != 1 {
            return Err(destination_unavailable());
        }
        Ok(self.holdings.values().next().unwrap().clone())
    }

    pub async fn propose_pair_pinned(
        &self,
        sender: &PairSenderIdentity,
        wire: &PairHandshakeProposeWire,
        now: i64,
    ) -> Result<InstallationPair, BusinessError> {
        let signer = self.handshake_signer.as_ref().ok_or_else(sender_unauthenticated)?;
        if let Some(local) = &self.local {
            if signer.installation_id() != local.installation_id
                || signer.fingerprint() != local.fingerprint
            {
                return Err(sender_unauthenticated());
            }
        }
        let pool = self.bootstrap_pool()?;
        let signer = signer.clone();
        let sender = sender.clone();
        let wire = wire.clone();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let signer = signer.clone();
                let sender = sender.clone();
                let wire = wire.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    propose_pair_handshake_destination(&mut repo, &signer, &sender, &wire, now)
                        .await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn confirm_pair_activation(
        &self,
        wire: &PairHandshakeConfirmWire,
        now: i64,
    ) -> Result<InstallationPair, BusinessError> {
        let pool = self.pool_for_pair(&wire.pair_id).await?;
        let wire = wire.clone();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let wire = wire.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    confirm_pair_handshake_destination(&mut repo, &wire, now).await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn detach_pair_with_clearance_pinned(
        &self,
        pair_id: &str,
        sender: &PairSenderIdentity,
        approval: &DetachApproval,
        expected_version: i64,
        proof: &detach_auth::DetachProof,
        now: i64,
    ) -> Result<DetachWithClearanceOutcome, BusinessError> {
        let pool = self.pool_for_pair(pair_id).await?;
        let local = self.local.clone();
        let sender = sender.clone();
        let approval = approval.clone();
        let pins = self.detach_pins.clone();
        let proof = proof.clone();
        let pair_id = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let local = local.clone();
                let sender = sender.clone();
                let approval = approval.clone();
                let pins = pins.clone();
                let proof = proof.clone();
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    detach_pair_with_clearance_pinned_destination(
                        &mut repo,
                        &sender,
                        local.as_ref(),
                        &pair_id,
                        &approval,
                        expected_version,
                        &pins,
                        Some(&proof),
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn replay_pair_commands(
        &self,
        pair_id: &str,
        trigger: QueuedReplayTrigger,
        now: i64,
    ) -> Result<QueuedReplayReport, BusinessError> {
        let (report, _) = self
            .replay_batch(
                pair_id,
                trigger,
                now,
                REPLAY_POLL_MAX_COMMANDS,
                &BTreeSet::new(),
            )
            .await?;
        Ok(report)
    }

    pub async fn verify_pair_command(
        &self,
        pair_id: &str,
        command_id: &str,
        now: i64,
    ) -> Result<CommandTransportOutcome, BusinessError> {
        validate_peer_map(&self.peers)?;
        let destination = self.peers.get(pair_id).ok_or_else(peer_not_configured)?;
        destination.validate()?;
        let pool = self.pool_for_pair(pair_id).await?;
        let pair_owned = pair_id.to_owned();
        let command_owned = command_id.to_owned();
        let prepared = PgUnitOfWork::new(pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let pair_owned = pair_owned.clone();
                let command_owned = command_owned.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    prepare_verify_scoped(&mut repo, &pair_owned, &command_owned, now).await
                })
            })
            .await
            .map_err(business)?;
        let prepared = match prepared {
            PairVerifyPrepare::Done(outcome) => return Ok(outcome),
            PairVerifyPrepare::Ready(prepared) => prepared,
        };
        let mut transport = self.transport();
        transport.remember_verified_intent_record(&prepared.intent, now)?;
        let lookup_started = Instant::now();
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        let finalize_now = verify_finalize_now(now, lookup_started);
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    finalize_verify_pair_command(&mut repo, prepared, lookup, finalize_now).await
                })
            })
            .await
            .map_err(business)
    }

    async fn replay_batch(
        &self,
        pair_id: &str,
        trigger: QueuedReplayTrigger,
        now: i64,
        max_commands: usize,
        skip: &BTreeSet<String>,
    ) -> Result<(QueuedReplayReport, usize), BusinessError> {
        validate_peer_map(&self.peers)?;
        let destination = self.peers.get(pair_id).ok_or_else(peer_not_configured)?;
        destination.validate()?;
        let pool = self.pool_for_pair(pair_id).await?;
        let pair_owned = pair_id.to_owned();
        let skip_ids: Vec<String> = skip.iter().cloned().collect();
        let (queued, eligible_total) = PgUnitOfWork::new(pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let pair_owned = pair_owned.clone();
                let skip_ids = skip_ids.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    repo.load_queued_command_intents_page(
                        &pair_owned,
                        max_commands as i64,
                        &skip_ids,
                    )
                    .await
                })
            })
            .await
            .map_err(business)?;
        let total = eligible_total.max(0) as usize;
        let started = Instant::now();
        let mut outcomes = Vec::with_capacity(queued.len());
        for intent in &queued {
            if intent.pair_id.as_str() != pair_id {
                outcomes.push(replay_held_outcome(intent, pair_not_found().code));
                continue;
            }
            let mut transport =
                match HttpPairCommandTransport::validated(self.peers.clone(), self.local.clone()) {
                    Ok(transport) => transport,
                    Err(error) => {
                        outcomes.push(replay_held_outcome(intent, error.code));
                        continue;
                    }
                };
            if let Some(sealant) = &self.sealant {
                transport = transport.with_seal(sealant.clone());
            }
            let intent_now = poll_command_now(now, started);
            let outcome =
                replay_one(pool.clone(), pair_id, intent, intent_now, transport).await;
            outcomes.push(outcome);
        }
        Ok((QueuedReplayReport { trigger, outcomes }, total))
    }

    pub async fn poll_pair_commands_on_recovery(
        &self,
        pair_id: &str,
        config: &PairReplayPollConfig,
        now: i64,
    ) -> Result<PairReplayPollReport, BusinessError> {
        validate_peer_map(&self.peers)?;
        let destination = self.peers.get(pair_id).ok_or_else(peer_not_configured)?;
        destination.validate()?;
        config.validate()?;
        let started = Instant::now();
        let trigger = QueuedReplayTrigger::NetworkRecovered;
        let mut outcomes = Vec::new();
        let mut polls = 0usize;
        let mut budget_exhausted = false;
        let mut unresolved: BTreeSet<String> = BTreeSet::new();
        for _ in 0..config.max_polls {
            let poll_now = poll_command_now(now, started);
            let (report, total) = self
                .replay_batch(
                    pair_id,
                    trigger,
                    poll_now,
                    config.max_commands_per_poll,
                    &unresolved,
                )
                .await?;
            if total == 0 {
                break;
            }
            polls += 1;
            for outcome in &report.outcomes {
                if outcome_unresolved(outcome) {
                    unresolved.insert(outcome.command_id.clone());
                }
            }
            let progress = poll_made_progress(&report.outcomes);
            outcomes.extend(report.outcomes);
            if !progress || total <= config.max_commands_per_poll {
                break;
            }
            if polls >= config.max_polls {
                budget_exhausted = true;
                break;
            }
            tokio::time::sleep(config.interval).await;
        }
        Ok(PairReplayPollReport {
            trigger,
            outcomes,
            polls,
            remaining_queued: self.remaining_queued(pair_id).await?,
            budget_exhausted,
        })
    }

    pub async fn poll_configured_pair_queues_on_recovery(
        &self,
        config: &PairReplayPollConfig,
        now: i64,
    ) -> Result<PairReplayPollAllReport, BusinessError> {
        let (report, errors) =
            self.poll_configured_pair_queues_on_recovery_isolated(config, now)
                .await?;
        match errors.into_values().next() {
            Some(error) => Err(error),
            None => Ok(report),
        }
    }

    pub async fn poll_configured_pair_queues_on_recovery_isolated(
        &self,
        config: &PairReplayPollConfig,
        now: i64,
    ) -> Result<(PairReplayPollAllReport, BTreeMap<String, BusinessError>), BusinessError> {
        validate_peer_map(&self.peers)?;
        if self.peers.len() > REPLAY_POLL_MAX_PAIRS {
            return Err(poll_config_invalid());
        }
        config.validate()?;
        let started = Instant::now();
        let mut all = PairReplayPollAllReport {
            trigger: QueuedReplayTrigger::NetworkRecovered,
            reports: BTreeMap::new(),
            remaining_queued: 0,
            budget_exhausted: false,
        };
        let mut errors = BTreeMap::new();
        let pair_ids: Vec<String> = self.peers.keys().cloned().collect();
        for pair_id in pair_ids {
            let pair_now = poll_command_now(now, started);
            match self
                .poll_pair_commands_on_recovery(&pair_id, config, pair_now)
                .await
            {
                Ok(report) => all.absorb(pair_id, report),
                Err(error) => {
                    errors.insert(pair_id, error);
                }
            }
        }
        Ok((all, errors))
    }

    async fn remaining_queued(&self, pair_id: &str) -> Result<usize, BusinessError> {
        let pool = self.pool_for_pair(pair_id).await?;
        let pair_owned = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let pair_owned = pair_owned.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    let (_, eligible_total) = repo
                        .load_queued_command_intents_page(&pair_owned, 0, &[])
                        .await?;
                    Ok(eligible_total.max(0) as usize)
                })
            })
            .await
            .map_err(business)
    }

    async fn pool_for_pair(&self, pair_id: &str) -> Result<DatabasePool, BusinessError> {
        let mut failed = false;
        for pool in self.holdings.values() {
            let pair_id = pair_id.to_owned();
            let found = PgUnitOfWork::new(pool.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let pair_id = pair_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        Ok(InstallationPairRepository::load_pair(&mut repo, &pair_id)
                            .await?
                            .is_some())
                    })
                })
                .await;
            match found {
                Ok(true) => return Ok(pool.clone()),
                Ok(false) => {}
                Err(_) => failed = true,
            }
        }
        if failed {
            Err(destination_unavailable())
        } else {
            Err(pair_not_found())
        }
    }
}

impl PairCommandDestination for PairCommandBackend {
    fn charge_verifier(&self) -> Option<VerifyingKey> {
        self.charge_verifier
    }

    fn charge_registry<'a>(
        &'a self,
        pair_id: &'a str,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<PublicationRegistry>> {
        let _ = now;
        Box::pin(async move {
            let pool = self.pool_for_pair(pair_id).await?;
            let pair_id = pair_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let pair_id = pair_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        let (_, registry) =
                            load_pair_source_registry(&mut repo, &pair_id).await?;
                        Ok(registry)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn execute<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt> {
        self.execute_addressed(pair_id, sender, envelope, None, now)
    }

    fn execute_addressed<'a>(
        &'a self,
        pair_id: &'a str,
        sender: &'a PairSenderIdentity,
        envelope: &'a CommandEnvelope,
        target: Option<&'a PairChargeTargetWire>,
        now: i64,
    ) -> PairDestinationFuture<'a, CommandReceipt> {
        Box::pin(async move {
            let pool = self.pool_for_pair(pair_id).await?;
            let owner = self.owner.clone();
            let local = self.local.clone();
            let sender = sender.clone();
            let envelope = envelope.clone();
            let pair_id = pair_id.to_owned();
            let target = target.cloned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let owner = owner.clone();
                    let local = local.clone();
                    let sender = sender.clone();
                    let envelope = envelope.clone();
                    let pair_id = pair_id.clone();
                    let target = target.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        execute_pair_command_destination_addressed(
                            &mut repo,
                            owner.as_ref(),
                            &sender,
                            local.as_ref(),
                            &pair_id,
                            &envelope,
                            target.as_ref(),
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn lookup<'a>(
        &'a self,
        pair_id: &'a str,
        command_id: &'a str,
        sender: &'a PairSenderIdentity,
        now: i64,
    ) -> PairDestinationFuture<'a, Option<CommandReceipt>> {
        Box::pin(async move {
            let pool = self.pool_for_pair(pair_id).await?;
            let owner = self.owner.clone();
            let local = self.local.clone();
            let sender = sender.clone();
            let pair_id = pair_id.to_owned();
            let command_id = command_id.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let owner = owner.clone();
                    let local = local.clone();
                    let sender = sender.clone();
                    let pair_id = pair_id.clone();
                    let command_id = command_id.clone();
                    Box::pin(async move {
                        let mut repo = PgFieldSharing::new(&mut *connection);
                        lookup_pair_command_destination_recorded(
                            &mut repo,
                            owner.as_ref(),
                            &sender,
                            local.as_ref(),
                            &pair_id,
                            &command_id,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

fn tls_config() -> Result<rustls::ClientConfig, FieldSharingError> {
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| unavailable())?
    .with_root_certificates(rustls::RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
    .with_no_client_auth())
}

#[derive(Debug)]
struct PinMismatch;

impl std::fmt::Display for PinMismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("peer certificate fingerprint mismatch")
    }
}

impl std::error::Error for PinMismatch {}

#[derive(Debug)]
struct PinnedPeerVerifier {
    inner: Arc<rustls::client::WebPkiServerVerifier>,
    pin: String,
}

impl ServerCertVerifier for PinnedPeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        intermediates: &[rustls::pki_types::CertificateDer<'_>],
        server_name: &rustls::pki_types::ServerName<'_>,
        ocsp_response: &[u8],
        now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)?;
        if pin_matches(&self.pin, end_entity.as_ref()) {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::Other(rustls::OtherError(Arc::new(
                    PinMismatch,
                ))),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

fn webpki_roots() -> rustls::RootCertStore {
    rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned())
}

fn pinned_tls_config(pin: &str) -> Result<rustls::ClientConfig, FieldSharingError> {
    pinned_tls_config_with_roots(pin, webpki_roots())
}

fn pinned_tls_config_with_roots(
    pin: &str,
    roots: rustls::RootCertStore,
) -> Result<rustls::ClientConfig, FieldSharingError> {
    if !hex64(pin) {
        return Err(unavailable().into());
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let inner = rustls::client::WebPkiServerVerifier::builder_with_provider(
        Arc::new(roots),
        provider.clone(),
    )
    .build()
    .map_err(|_| unavailable())?;
    let verifier = PinnedPeerVerifier {
        inner,
        pin: pin.to_owned(),
    };
    Ok(rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth())
}

fn host_loopback(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        Some(url::Host::Domain(host)) => host == "localhost",
        None => false,
    }
}

fn host_unspecified(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(address)) => address.is_unspecified(),
        Some(url::Host::Ipv6(address)) => address.is_unspecified(),
        _ => false,
    }
}

fn peer_base(base: &str) -> Result<url::Url, FieldSharingError> {
    let authority = base.split("://").nth(1).unwrap_or_default();
    let host_port = authority.split(['/', '?', '#']).next().unwrap_or_default();
    let raw_host = host_port.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default();
    if raw_host.ends_with('.') {
        return Err(unavailable().into());
    }
    let parsed = url::Url::parse(base).map_err(|_| unavailable())?;
    if parsed.host_str().is_some_and(|host| host.ends_with('.')) {
        return Err(unavailable().into());
    }
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || host_unspecified(&parsed)
    {
        return Err(unavailable().into());
    }
    let allowed =
        parsed.scheme() == "https" || (parsed.scheme() == "http" && host_loopback(&parsed));
    if !allowed {
        return Err(unavailable().into());
    }
    Ok(parsed)
}

fn request_allowed(url: &url::Url) -> bool {
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || host_unspecified(url)
    {
        return false;
    }
    url.scheme() == "https" || (url.scheme() == "http" && host_loopback(url))
}

fn segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn peer_url(
    base: &str,
    pair_id: &str,
    command_id: Option<&str>,
) -> Result<String, FieldSharingError> {
    let mut parsed = peer_base(base)?;
    let prefix = parsed.path().trim_end_matches('/').to_owned();
    let mut path = format!("{prefix}/internal/installation-pairs/{}", segment(pair_id));
    if let Some(command_id) = command_id {
        path.push_str(&format!("/commands/{}", segment(command_id)));
    }
    parsed.set_path(&path);
    if parsed.cannot_be_a_base() || parsed.path() != path {
        return Err(unavailable().into());
    }
    parsed.set_query(None);
    parsed.set_fragment(None);
    Ok(parsed.to_string())
}

async fn peer_request(
    method: reqwest::Method,
    url: &str,
    identity: Option<&PairInstallationIdentity>,
    body: Option<&PairCommandEnvelopeWire>,
    tls_fingerprint: Option<&str>,
    additional_roots: &[rustls::pki_types::CertificateDer<'static>],
) -> Result<(u16, Vec<u8>), FieldSharingError> {
    let parsed = url::Url::parse(url).map_err(|_| unavailable())?;
    if !request_allowed(&parsed) {
        return Err(unavailable().into());
    }
    let config = if parsed.scheme() == "https" {
        let pin = tls_fingerprint.ok_or_else(unavailable)?;
        if additional_roots.is_empty() {
            pinned_tls_config(pin)?
        } else {
            let mut roots = webpki_roots();
            for root in additional_roots {
                roots.add(root.clone()).map_err(|_| unavailable())?;
            }
            pinned_tls_config_with_roots(pin, roots)?
        }
    } else {
        tls_config()?
    };
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(config)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(1);
    if parsed.scheme() == "https" {
        builder = builder.https_only(true);
    }
    let client = builder.build().map_err(|_| unavailable())?;
    let mut request = client.request(method, url).timeout(Duration::from_secs(10));
    if let Some(identity) = identity {
        for (name, value) in identity.headers() {
            request = request.header(name, value);
        }
    }
    if let Some(body) = body {
        request = request.json(body);
    }
    let mut response = request.send().await.map_err(|_| unavailable())?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if bytes.len() + chunk.len() > BODY_LIMIT {
            return Err(unavailable().into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((status, bytes))
}

#[derive(Clone)]
pub struct PairEnvelopeSealant {
    pub key: SealKey,
}

pub struct HttpPairCommandTransport {
    peers: BTreeMap<String, PairPeerDestination>,
    identity: Option<PairInstallationIdentity>,
    known: BTreeMap<String, String>,
    sealant: Option<PairEnvelopeSealant>,
    source_registry: Option<PublicationRegistry>,
    charge_target: Option<PairChargeTargetWire>,
    charge_targets: BTreeMap<String, PairChargeTargetWire>,
    masked_hashes: BTreeMap<String, (String, String)>,
    additional_roots: Vec<rustls::pki_types::CertificateDer<'static>>,
}

impl HttpPairCommandTransport {
    pub fn new(
        peers: BTreeMap<String, String>,
        identity: Option<PairInstallationIdentity>,
    ) -> Self {
        Self::new_pinned(
            peers
                .into_iter()
                .map(|(pair_id, base)| (pair_id, PairPeerDestination::new(base)))
                .collect(),
            identity,
        )
    }

    pub fn new_pinned(
        peers: BTreeMap<String, PairPeerDestination>,
        identity: Option<PairInstallationIdentity>,
    ) -> Self {
        Self {
            peers,
            identity,
            known: BTreeMap::new(),
            sealant: None,
            source_registry: None,
            charge_target: None,
            charge_targets: BTreeMap::new(),
            masked_hashes: BTreeMap::new(),
            additional_roots: Vec::new(),
        }
    }

    pub fn with_charge_target(mut self, target: PairChargeTargetWire) -> Self {
        self.charge_target = Some(target);
        self
    }

    pub fn set_charge_target(
        &mut self,
        target: PairChargeTargetWire,
    ) -> Result<(), BusinessError> {
        target.validate()?;
        if self.sealant.is_none() {
            return Err(charge_target_seal_required());
        }
        self.charge_target = Some(target);
        Ok(())
    }

    pub fn with_seal(mut self, sealant: PairEnvelopeSealant) -> Self {
        self.sealant = Some(sealant);
        self
    }

    pub fn with_source_registry(mut self, registry: PublicationRegistry) -> Self {
        self.source_registry = Some(registry);
        self
    }

    pub fn with_additional_roots(
        mut self,
        roots: Vec<rustls::pki_types::CertificateDer<'static>>,
    ) -> Self {
        self.additional_roots = roots;
        self
    }

    pub fn validated(
        peers: BTreeMap<String, PairPeerDestination>,
        identity: Option<PairInstallationIdentity>,
    ) -> Result<Self, BusinessError> {
        validate_peer_map(&peers)?;
        Ok(Self::new_pinned(peers, identity))
    }

    pub(crate) fn remember_verified_intent(
        &mut self,
        command_id: &str,
        pair_id: &str,
    ) -> Result<(), BusinessError> {
        if command_id.is_empty()
            || command_id.chars().count() > 200
            || command_id.chars().any(char::is_control)
            || command_id.chars().any(char::is_whitespace)
        {
            return Err(transport_invalid());
        }
        RecordId::new(pair_id).map_err(|_| transport_invalid())?;
        if let Some(bound_pair) = self.known.get(command_id) {
            if bound_pair != pair_id {
                return Err(transport_invalid());
            }
            return Ok(());
        }
        self.known.insert(command_id.to_owned(), pair_id.to_owned());
        Ok(())
    }

    pub(crate) fn remember_verified_intent_record(
        &mut self,
        intent: &CommandIntent,
        now: i64,
    ) -> Result<(), BusinessError> {
        self.remember_verified_intent(&intent.command_id, intent.pair_id.as_str())?;
        if let Some(masked) = self.masked_intent_hash(intent, now) {
            if masked != intent.payload_hash {
                self.masked_hashes
                    .entry(intent.command_id.clone())
                    .or_insert((masked, intent.payload_hash.clone()));
            }
        }
        Ok(())
    }

    fn masked_intent_hash(&self, intent: &CommandIntent, now: i64) -> Option<String> {
        if let Some(registry) = &self.source_registry {
            if let Ok(masked) = crate::pair_field_masking::mask_intent(registry, intent, now) {
                return Some(masked.payload_hash);
            }
        }
        let fields: Vec<ProjectedField<i64>> = intent
            .fields
            .iter()
            .map(|field| ProjectedField {
                key: field.key.clone(),
                value: if field.masked {
                    crate::pair_field_masking::MASKED_VALUE
                } else {
                    field.value
                },
                masked: field.masked,
            })
            .collect();
        let target = intent.target.as_ref().map(domain_target_wire);
        charge_payload_hash(
            &intent.pair_id,
            &intent.package_id,
            &intent.kind,
            &intent.purpose,
            &fields,
            target.as_ref(),
        )
        .ok()
    }
}

fn masked_hash(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    target: Option<&PairChargeTargetWire>,
) -> Option<String> {
    let mut source = envelope.clone();
    if let Some(param) = target {
        match source.target.as_ref().map(domain_target_wire) {
            Some(existing) if existing != *param => return None,
            Some(_) => {}
            None => source.target = Some(charge_target_domain(param)),
        }
    }
    crate::pair_field_masking::mask_envelope(registry, &source, now_millis())
        .ok()
        .map(|masked| masked.payload_hash)
}

impl PairCommandTransport for HttpPairCommandTransport {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            let pair_id = envelope.pair_id.as_str().to_owned();
            validate_peer_map(&self.peers).map_err(FieldSharingError::from)?;
            let destination = self
                .peers
                .get(&pair_id)
                .ok_or_else(|| -> FieldSharingError { peer_not_configured().into() })?
                .clone();
            destination.validate().map_err(FieldSharingError::from)?;
            let url = peer_url(&destination.base_url, &pair_id, None)?;
            let base_url = format!("{}/commands", url.trim_end_matches('/'));
            let configured_target = if envelope.kind == CHARGE_TO_ROOM_KIND {
                self.charge_target.clone()
            } else {
                None
            };
            let target = if envelope.kind == CHARGE_TO_ROOM_KIND {
                effective_charge_target(envelope, configured_target.as_ref())
            } else {
                None
            };
            if let Some(target) = &target {
                target.validate().map_err(FieldSharingError::from)?;
            }
            if envelope.kind == CHARGE_TO_ROOM_KIND {
                if let (Some(env_target), Some(configured)) = (&envelope.target, &configured_target)
                {
                    if domain_target_wire(env_target) != *configured {
                        return Err(charge_target_mismatch().into());
                    }
                }
                if target.is_some() && self.sealant.is_none() {
                    return Err(charge_target_seal_required().into());
                }
                let known_target = self
                    .charge_targets
                    .get(&envelope.command_id)
                    .cloned();
                if known_target.is_some() && known_target.as_ref() != target.as_ref() {
                    return Err(charge_target_mismatch().into());
                }
                if known_target.is_none() {
                    if let Some(target) = &target {
                        self.charge_targets
                            .insert(envelope.command_id.clone(), target.clone());
                    }
                }
                if let Some(target) = &target {
                    let recomputed = charge_payload_hash(
                        &envelope.pair_id,
                        &envelope.package_id,
                        &envelope.kind,
                        &envelope.purpose,
                        &envelope.fields,
                        Some(target),
                    )
                    .map_err(FieldSharingError::from)?;
                    if recomputed != envelope.payload_hash {
                        return Err(transport_invalid().into());
                    }
                }
            }
            let registry = self
                .source_registry
                .as_ref()
                .ok_or_else(|| -> FieldSharingError { field_not_registered().into() })?;
            let (wire, masked_hash) = match &self.sealant {
                Some(sealant) => {
                    let wire = crate::pair_field_masking::seal_wire_targeted(
                        registry,
                        envelope,
                        now_millis(),
                        target.as_ref(),
                        &sealant.key,
                    )
                    .map_err(FieldSharingError::from)?;
                    (wire, masked_hash(registry, envelope, target.as_ref()))
                }
                None => {
                    let masked = crate::pair_field_masking::mask_envelope(
                        registry,
                        envelope,
                        now_millis(),
                    )
                    .map_err(FieldSharingError::from)?;
                    let hash = masked.payload_hash.clone();
                    (envelope_wire_with_target(&masked, target.as_ref()), Some(hash))
                }
            };
            self.remember_verified_intent(&envelope.command_id, &pair_id)
                .map_err(FieldSharingError::from)?;
            if let Some(masked) = &masked_hash {
                if *masked != envelope.payload_hash {
                    self.masked_hashes.entry(envelope.command_id.clone()).or_insert((
                        masked.clone(),
                        envelope.payload_hash.clone(),
                    ));
                }
            }
            let (status, bytes) = peer_request(
                reqwest::Method::POST,
                &base_url,
                self.identity.as_ref(),
                Some(&wire),
                destination.tls_fingerprint.as_deref(),
                &self.additional_roots,
            )
            .await?;
            if status != 200 {
                return Err(unavailable().into());
            }
            let parsed = serde_json::from_slice::<PairCommandReceiptWire>(&bytes)
                .map_err(|_| transport_invalid())
                .and_then(|wire| receipt_from_wire(&wire))
                .and_then(|receipt| receipt.validate().map(|()| receipt));
            Ok(match parsed {
                Ok(mut receipt)
                    if receipt.command_id == envelope.command_id
                        && receipt.pair_id == envelope.pair_id =>
                {
                    if let Some(masked) = &masked_hash {
                        if receipt.payload_hash == *masked
                            && *masked != envelope.payload_hash
                        {
                            receipt.payload_hash = envelope.payload_hash.clone();
                        }
                    }
                    TransportReply::Receipt(receipt)
                }
                _ => TransportReply::Unknown,
            })
        })
    }

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
        Box::pin(async move {
            if self.peers.is_empty() {
                return Err(peer_not_configured().into());
            }
            validate_peer_map(&self.peers).map_err(FieldSharingError::from)?;
            let Some(pair_id) = self.known.get(command_id).cloned() else {
                return Ok(None);
            };
            let destination = self
                .peers
                .get(&pair_id)
                .ok_or_else(|| -> FieldSharingError { peer_not_configured().into() })?
                .clone();
            destination.validate().map_err(FieldSharingError::from)?;
            let url = peer_url(&destination.base_url, &pair_id, Some(command_id))?;
            match peer_request(
                reqwest::Method::GET,
                &url,
                self.identity.as_ref(),
                None,
                destination.tls_fingerprint.as_deref(),
                &self.additional_roots,
            )
            .await
            {
                Ok((200, bytes)) => {
                    let receipt_wire: PairCommandReceiptWire =
                        serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
                    let mut receipt =
                        receipt_from_wire(&receipt_wire).map_err(FieldSharingError::from)?;
                    if receipt.validate().is_err() {
                        return Err(unavailable().into());
                    }
                    if receipt.command_id != command_id || receipt.pair_id.as_str() != pair_id {
                        return Err(unavailable().into());
                    }
                    if let Some((masked, original)) = self.masked_hashes.get(command_id) {
                        if receipt.payload_hash == *masked {
                            receipt.payload_hash = original.clone();
                        }
                    }
                    Ok(Some(receipt))
                }
                Ok((404, _)) => Ok(None),
                Ok(_) => Err(unavailable().into()),
                Err(_) => Err(unavailable().into()),
            }
        })
    }
}

fn error_status(kind: FailureKind) -> StatusCode {
    StatusCode::from_u16(match kind {
        FailureKind::InvalidInput => 422,
        FailureKind::Unauthenticated => 401,
        FailureKind::Forbidden => 403,
        FailureKind::NotFound => 404,
        FailureKind::Conflict => 409,
        FailureKind::Unavailable => 503,
    })
    .unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
}

fn error_response(error: BusinessError) -> Response {
    (
        error_status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

async fn execute_pair_command(
    State(backend): State<Arc<dyn PairCommandDestination>>,
    Path(pair_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PairCommandEnvelopeWire>,
) -> Response {
    let envelope = match envelope_from_wire(&body) {
        Ok(envelope) => envelope,
        Err(error) => return error_response(error),
    };
    if envelope.fields.iter().any(|field| {
        field.masked && field.value != crate::pair_field_masking::MASKED_VALUE
    }) {
        return error_response(transport_invalid());
    }
    let (envelope, target) = if envelope.kind == CHARGE_TO_ROOM_KIND {
        let Some(verifier) = backend.charge_verifier() else {
            return error_response(destination_unavailable());
        };
        let verified_now = now_millis();
        let registry = match backend.charge_registry(&pair_id, verified_now).await {
            Ok(Some(registry)) => registry,
            Ok(None) => return error_response(field_not_registered()),
            Err(error) => return error_response(error),
        };
        let (verified_envelope, verified_target) = match crate::pair_field_masking::verify_sealed_envelope_targeted(
            &registry,
            &body,
            verified_now,
            &verifier,
        ) {
            Ok(verified) => verified,
            Err(error) => return error_response(error),
        };
        if verified_envelope != envelope {
            return error_response(transport_invalid());
        }
        match verified_target {
            Some(target) => (verified_envelope, Some(target)),
            None => return error_response(charge_target_required()),
        }
    } else {
        let target = match validated_wire_target(&body) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        (envelope, target)
    };
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    match backend
        .execute_addressed(&pair_id, &sender, &envelope, target.as_ref(), now_millis())
        .await
    {
        Ok(receipt) => Json(receipt_wire(&receipt)).into_response(),
        Err(error) => error_response(error),
    }
}

async fn lookup_pair_command(
    State(backend): State<Arc<dyn PairCommandDestination>>,
    Path((pair_id, command_id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    match backend
        .lookup(&pair_id, &command_id, &sender, now_millis())
        .await
    {
        Ok(Some(receipt)) => Json(receipt_wire(&receipt)).into_response(),
        Ok(None) => error_response(transport_command_not_found()),
        Err(error) => error_response(error),
    }
}

fn handshake_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_HANDSHAKE_CONFLICT",
        "This installation pair handshake conflicts with the existing proposal.",
    )
}

pub async fn propose_pair_handshake_destination<R>(
    repo: &mut R,
    signer: &handshake_auth::HandshakeSigner,
    sender: &PairSenderIdentity,
    wire: &PairHandshakeProposeWire,
    now: i64,
) -> Result<InstallationPair, R::Error>
where
    R: InstallationPairRepository,
{
    if let Err(error) = handshake_auth::require_fresh(wire.signed_at_ms, now) {
        return Err(error.into());
    }
    if !hex64(&wire.initiator_fingerprint)
        || !hex64(&wire.peer_fingerprint)
        || !hex64(&wire.grant_revision)
    {
        return Err(sender_unauthenticated().into());
    }
    if let Err(error) = handshake_auth::verify_propose(wire) {
        return Err(error.into());
    }
    if sender.installation_id != wire.initiator_installation_id
        || sender.fingerprint != wire.initiator_fingerprint
        || sender.public_key.as_deref() != Some(wire.initiator_public_key.as_str())
    {
        return Err(sender_unauthenticated().into());
    }
    if wire.peer_installation_id != signer.installation_id()
        || wire.peer_fingerprint != signer.fingerprint()
    {
        return Err(sender_unauthenticated().into());
    }
    let company_id = match CompanyId::new(wire.company_id.clone()) {
        Ok(company_id) => company_id,
        Err(_) => return Err(transport_invalid().into()),
    };
    let holding_id = match HoldingId::new(wire.holding_id.clone()) {
        Ok(holding_id) => holding_id,
        Err(_) => return Err(transport_invalid().into()),
    };
    if company_id != *signer.company_id() || holding_id != *signer.holding_id() {
        return Err(cross_company_forbidden().into());
    }
    if let Err(error) = crate::pair_handshake::require_propose_timing_at(wire, now) {
        return Err(error.into());
    }
    let input = ProposePair {
        id: match RecordId::new(wire.pair_id.clone()) {
            Ok(id) => id,
            Err(_) => return Err(transport_invalid().into()),
        },
        holding_id: holding_id.clone(),
        company_id: company_id.clone(),
        initiator_company_id: company_id.clone(),
        peer_company_id: signer.company_id().clone(),
        initiator_installation_id: match InstallationId::new(
            wire.initiator_installation_id.clone(),
        ) {
            Ok(id) => id,
            Err(_) => return Err(transport_invalid().into()),
        },
        peer_installation_id: match InstallationId::new(signer.installation_id().to_owned()) {
            Ok(id) => id,
            Err(_) => return Err(transport_invalid().into()),
        },
        peer_fingerprint: wire.initiator_fingerprint.clone(),
        confirmed_fingerprint: wire.initiator_fingerprint.clone(),
        agreement_ref: wire.agreement_ref.clone(),
        grant_revision: wire.grant_revision.clone(),
        initiator_person_id: wire.initiator_person_id.clone(),
        initiator_user_id: match UserId::new(wire.initiator_user_id.clone()) {
            Ok(id) => id,
            Err(_) => return Err(transport_invalid().into()),
        },
        proposed_at: wire.proposed_at,
        effective_at: None,
        expires_at: Some(wire.expires_at),
    };
    let candidate = match propose_pair(input.clone()) {
        Ok(pair) => pair,
        Err(error) => return Err(error.into()),
    };
    match repo.load_pair(wire.pair_id.as_str()).await? {
        Some(existing) => {
            if existing.holding_id == candidate.holding_id
                && existing.company_id == candidate.company_id
                && existing.initiator_company_id == candidate.initiator_company_id
                && existing.peer_company_id == candidate.peer_company_id
                && existing.initiator_installation_id == candidate.initiator_installation_id
                && existing.peer_installation_id == candidate.peer_installation_id
                && existing.peer_fingerprint == candidate.peer_fingerprint
                && existing.agreement_ref == candidate.agreement_ref
                && existing.grant_revision == candidate.grant_revision
                && existing.initiator_person_id == candidate.initiator_person_id
                && existing.initiator_user_id == candidate.initiator_user_id
                && existing.expires_at == candidate.expires_at
            {
                if let Err(error) =
                    crate::pair_handshake::require_propose_matches_pair_at(wire, &existing, now)
                {
                    return Err(error.into());
                }
                Ok(existing)
            } else {
                Err(handshake_conflict().into())
            }
        }
        None => propose_installation_pair(repo, input).await,
    }
}

pub async fn confirm_pair_handshake_destination<R>(
    repo: &mut R,
    wire: &PairHandshakeConfirmWire,
    now: i64,
) -> Result<InstallationPair, R::Error>
where
    R: InstallationPairRepository,
{
    if let Err(error) = handshake_auth::require_fresh(wire.signed_at_ms, now) {
        return Err(error.into());
    }
    let pair = match repo.load_pair(wire.pair_id.as_str()).await? {
        Some(pair) => pair,
        None => return Err(pair_not_found().into()),
    };
    if wire.peer_fingerprint != pair.peer_fingerprint
        || wire.peer_installation_id != pair.peer_installation_id.as_str()
    {
        return Err(fingerprint_mismatch().into());
    }
    if let Err(error) = handshake_auth::verify_confirm(wire) {
        return Err(error.into());
    }
    let company_id = match CompanyId::new(wire.company_id.clone()) {
        Ok(company_id) => company_id,
        Err(_) => return Err(transport_invalid().into()),
    };
    let holding_id = match HoldingId::new(wire.holding_id.clone()) {
        Ok(holding_id) => holding_id,
        Err(_) => return Err(transport_invalid().into()),
    };
    if company_id != pair.company_id || holding_id != pair.holding_id {
        return Err(cross_company_forbidden().into());
    }
    if wire.agreement_ref != pair.agreement_ref {
        return Err(pair_state_invalid().into());
    }
    if let Err(error) = handshake_auth::verify_confirm_for_pair(wire, &pair, now) {
        return Err(error.into());
    }
    if pair.state == PairState::Active {
        let approver_matches =
            pair.peer_approver_person_id.as_deref() == Some(wire.approver_person_id.as_str())
                && pair
                    .peer_approver_user_id
                    .as_ref()
                    .is_some_and(|user| user.as_str() == wire.approver_user_id.as_str());
        if approver_matches && wire.grant_revision == pair.grant_revision {
            return Ok(pair);
        }
        return Err(pair_state_invalid().into());
    }
    let approver_user_id = match UserId::new(wire.approver_user_id.clone()) {
        Ok(id) => id,
        Err(_) => return Err(transport_invalid().into()),
    };
    let decide = DecidePair {
        approver_person_id: wire.approver_person_id.clone(),
        approver_user_id,
        peer_fingerprint: pair.peer_fingerprint.clone(),
        peer_grant_revision: wire.grant_revision.clone(),
        expected_version: pair.version,
    };
    decide_installation_pair(repo, wire.pair_id.as_str(), &decide, now).await
}

pub(crate) fn handshake_peer_url(base: &str, suffix: &str) -> Result<String, BusinessError> {
    if suffix != "propose" && suffix != "confirm" {
        return Err(peer_config_invalid());
    }
    let mut parsed = peer_base(base).map_err(|_| peer_config_invalid())?;
    let prefix = parsed.path().trim_end_matches('/').to_owned();
    let path = format!("{prefix}/internal/installation-pairs/handshake/{suffix}");
    parsed.set_path(&path);
    if parsed.cannot_be_a_base() || parsed.path() != path {
        return Err(peer_config_invalid());
    }
    parsed.set_query(None);
    parsed.set_fragment(None);
    Ok(parsed.to_string())
}

pub(crate) async fn peer_post_json<T>(
    url: &str,
    identity: Option<&PairInstallationIdentity>,
    body: &T,
    tls_fingerprint: Option<&str>,
) -> Result<(u16, Vec<u8>), BusinessError>
where
    T: Serialize,
{
    let parsed = url::Url::parse(url).map_err(|_| unavailable())?;
    if !request_allowed(&parsed) {
        return Err(unavailable());
    }
    let config = if parsed.scheme() == "https" {
        pinned_tls_config(tls_fingerprint.ok_or_else(unavailable)?).map_err(business)?
    } else {
        tls_config().map_err(business)?
    };
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(config)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(1);
    if parsed.scheme() == "https" {
        builder = builder.https_only(true);
    }
    let client = builder.build().map_err(|_| unavailable())?;
    let mut request = client.post(url).timeout(Duration::from_secs(10));
    if let Some(identity) = identity {
        for (name, value) in identity.headers() {
            request = request.header(name, value);
        }
    }
    let mut response = request
        .json(body)
        .send()
        .await
        .map_err(|_| unavailable())?;
    let status = response.status().as_u16();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if bytes.len() + chunk.len() > BODY_LIMIT {
            return Err(unavailable());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((status, bytes))
}

pub fn pair_command_router(backend: Arc<dyn PairCommandDestination>) -> Router {
    Router::new()
        .route(
            "/internal/installation-pairs/{pair_id}/commands",
            post(execute_pair_command),
        )
        .route(
            "/internal/installation-pairs/{pair_id}/commands/{command_id}",
            get(lookup_pair_command),
        )
        .with_state(backend)
}

async fn detach_pair_preflight_handler(
    State(backend): State<Arc<PairCommandBackend>>,
    Path(pair_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    let proof = match detach_auth::DetachProof::from_headers(&headers) {
        Ok(proof) => proof,
        Err(error) => return error_response(error),
    };
    match backend
        .detach_preflight_pinned(&pair_id, &sender, &proof, now_millis())
        .await
    {
        Ok(preflight) => Json(preflight).into_response(),
        Err(error) => error_response(error),
    }
}

async fn detach_pair_with_clearance_handler(
    State(backend): State<Arc<PairCommandBackend>>,
    Path(pair_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PairDetachRequestWire>,
) -> Response {
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    let approval = match body.approval.to_approval() {
        Ok(approval) => approval,
        Err(error) => return error_response(error),
    };
    let proof = match detach_auth::DetachProof::from_headers(&headers) {
        Ok(proof) => proof,
        Err(error) => return error_response(error),
    };
    match backend
        .detach_pair_with_clearance_pinned(
            &pair_id,
            &sender,
            &approval,
            body.expected_version,
            &proof,
            now_millis(),
        )
        .await
    {
        Ok(outcome) => Json(PairDetachOutcomeWire {
            pair_id: outcome.pair.id.as_str().to_owned(),
            state: outcome.pair.state.as_str().to_owned(),
            version: outcome.pair.version,
            terminal_at: outcome.pair.terminal_at,
            clearance: PairDetachClearanceWire {
                manifest_ref: outcome.clearance.manifest_ref.clone(),
                rollback_plan_ref: outcome.clearance.rollback_plan_ref.clone(),
                closed_count: outcome.clearance.closed_count,
                reconciled_count: outcome.clearance.reconciled_count,
                carried_count: outcome.clearance.carried_count,
                decided_at: outcome.clearance.decided_at,
            },
        })
        .into_response(),
        Err(error) => error_response(error),
    }
}

pub fn pair_detach_router(backend: Arc<PairCommandBackend>) -> Router {
    Router::new()
        .route(
            "/internal/installation-pairs/{pair_id}/detach/preflight",
            get(detach_pair_preflight_handler),
        )
        .route(
            "/internal/installation-pairs/{pair_id}/detach",
            post(detach_pair_with_clearance_handler),
        )
        .with_state(backend)
}

async fn handshake_propose_handler(
    State(backend): State<Arc<PairCommandBackend>>,
    headers: HeaderMap,
    Json(body): Json<PairHandshakeProposeWire>,
) -> Response {
    let sender = match PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    match backend
        .propose_pair_pinned(&sender, &body, now_millis())
        .await
    {
        Ok(pair) => Json(handshake_receipt_wire(&pair)).into_response(),
        Err(error) => match backend.handshake_signer() {
            Some(signer) => match signer.deny_wire(&body.pair_id, error.code, now_millis()) {
                Ok(deny) => (error_status(error.kind), Json(deny)).into_response(),
                Err(_) => error_response(error),
            },
            None => error_response(error),
        },
    }
}

async fn handshake_confirm_handler(
    State(backend): State<Arc<PairCommandBackend>>,
    Json(body): Json<PairHandshakeConfirmWire>,
) -> Response {
    match backend.confirm_pair_activation(&body, now_millis()).await {
        Ok(pair) => Json(handshake_receipt_wire(&pair)).into_response(),
        Err(error) => error_response(error),
    }
}

pub fn pair_handshake_router(backend: Arc<PairCommandBackend>) -> Router {
    Router::new()
        .route(
            "/internal/installation-pairs/handshake/propose",
            post(handshake_propose_handler),
        )
        .route(
            "/internal/installation-pairs/handshake/confirm",
            post(handshake_confirm_handler),
        )
        .with_state(backend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        CommandCallerBinding, CommandInput, CommandStatus, FieldAccess, FieldAccessGrant, FieldClass,
        FieldDisposition, FieldSharingPolicy, InstallationId, InstallationPair, PairAppGrant,
        PairAppGrantState, PairReplayAfterLookup, PairReplayPrepare, PairState, PairVerifyPrepare,
        PublicationRegistry, PublishedField, SharingDisposition, SnapshotFreshness,
        command_payload_hash, finalize_replay_lookup, finalize_replay_send,
        finalize_verify_pair_command, lookup_prepared_pair_verify, lookup_prepared_replay,
        pair_app_permission_ids, prepare_and_send_pair_command, prepare_replay_lookup,
        send_prepared_replay, validate_field_publications, verify_pair_command,
    };
    use erpx_identity_access_server::public::field_sharing_replay::{
        CentralCopyRetention, FieldRevocationTombstone,
    };
    use erpx_platform_shared_server::public::{HoldingId, UserId};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn revision() -> String {
        "a".repeat(64)
    }

    #[test]
    fn verify_finalize_now_advances_past_seeded_now_after_lookup_wait() {
        let started = Instant::now() - Duration::from_millis(300);
        let finalize_now = verify_finalize_now(400, started);
        assert!(finalize_now >= 700);
        assert!(finalize_now > 400);
    }

    #[test]
    fn replay_lookup_finalize_now_advances_past_seeded_now_after_lookup_wait() {
        let started = Instant::now() - Duration::from_millis(300);
        let finalize_now = replay_lookup_finalize_now(400, started);
        assert!(finalize_now >= 700);
        assert!(finalize_now > 400);
    }

    #[test]
    fn replay_send_finalize_now_advances_past_lookup_now_after_send_wait() {
        let started = Instant::now() - Duration::from_millis(250);
        let finalize_now = replay_send_finalize_now(700, started);
        assert!(finalize_now >= 950);
        assert!(finalize_now > 700);
    }

    #[test]
    fn remember_verified_intent_rejects_conflicting_pair_binding() {
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), None);
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let error = transport
            .remember_verified_intent("cmd-0001", "pair-2")
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        assert_eq!(
            transport.known.get("cmd-0001").map(|bound| bound.as_str()),
            Some("pair-1")
        );
    }

    #[test]
    fn remember_verified_intent_rejects_invalid_ids() {
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), None);
        let error = transport
            .remember_verified_intent("", "pair-1")
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        let error = transport
            .remember_verified_intent("cmd-0001", "")
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        assert!(transport.known.is_empty());
    }

    #[test]
    fn remember_verified_intent_accepts_multibyte_command_id_within_char_limit() {
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), None);
        let command_id = "\u{e9}".repeat(101);
        assert!(command_id.len() > 200);
        assert_eq!(command_id.chars().count(), 101);
        transport
            .remember_verified_intent(&command_id, "pair-1")
            .unwrap();
        assert_eq!(
            transport.known.get(&command_id).map(|bound| bound.as_str()),
            Some("pair-1")
        );
        let boundary = "\u{e9}".repeat(200);
        transport
            .remember_verified_intent(&boundary, "pair-1")
            .unwrap();
        let too_long = "\u{e9}".repeat(201);
        let error = transport
            .remember_verified_intent(&too_long, "pair-1")
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        assert!(!transport.known.contains_key(&too_long));
    }

    #[test]
    fn proof_text_accepts_multibyte_charge_target_within_char_limit() {
        let within = "\u{e9}".repeat(101);
        assert!(within.len() > 200);
        assert_eq!(within.chars().count(), 101);
        let valid = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: within,
            stay_id: "stay-1".to_owned(),
        };
        valid.validate().unwrap();
        charge_target_domain(&valid).validate().unwrap();
        let boundary = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: "\u{e9}".repeat(200),
            stay_id: "stay-1".to_owned(),
        };
        boundary.validate().unwrap();
        let too_long = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: "\u{e9}".repeat(201),
            stay_id: "stay-1".to_owned(),
        };
        assert_eq!(
            too_long.validate().unwrap_err().code,
            transport_invalid().code
        );
    }

    #[test]
    fn proof_text_accepts_multibyte_scoped_owner_kind_within_char_limit() {
        let owner: Arc<dyn PairCommandOwner> = Arc::new(DeniedPairCommandOwner);
        let within = "\u{e9}".repeat(101);
        assert!(within.len() > 200);
        assert_eq!(within.chars().count(), 101);
        ScopedPairCommandOwner::try_new(BTreeMap::from([(
            within.clone(),
            Arc::clone(&owner),
        )]))
        .unwrap();
        let boundary = "\u{e9}".repeat(200);
        ScopedPairCommandOwner::try_new(BTreeMap::new())
            .unwrap()
            .with_owner(boundary, Arc::clone(&owner))
            .unwrap();
        let too_long = "\u{e9}".repeat(201);
        let error = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            too_long.clone(),
            Arc::clone(&owner),
        )]))
        .err()
        .unwrap();
        assert_eq!(error.code, transport_invalid().code);
        let error = ScopedPairCommandOwner::try_new(BTreeMap::new())
            .unwrap()
            .with_owner(too_long, owner)
            .err()
            .unwrap();
        assert_eq!(error.code, transport_invalid().code);
    }

    #[test]
    fn proof_text_accepts_multibyte_detach_refs_within_char_limit() {
        let within = "\u{e9}".repeat(101);
        assert!(within.len() > 200);
        assert_eq!(within.chars().count(), 101);
        let mut stored_pair = pair();
        stored_pair.agreement_ref = within.clone();
        let mut proof = detach_proof();
        proof.agreement_ref = within.clone();
        proof.manifest_ref = "\u{e8}".repeat(101);
        let mut reasons = Vec::new();
        push_stored_proof_reasons(&mut reasons, &stored_pair, &proof, 300);
        assert!(reasons.is_empty(), "{reasons:?}");
        proof.manifest_ref = "\u{e8}".repeat(200);
        let mut reasons = Vec::new();
        push_stored_proof_reasons(&mut reasons, &stored_pair, &proof, 300);
        assert!(reasons.is_empty(), "{reasons:?}");
        proof.manifest_ref = "\u{e8}".repeat(201);
        let mut reasons = Vec::new();
        push_stored_proof_reasons(&mut reasons, &stored_pair, &proof, 300);
        assert_eq!(reasons, vec!["DETACH_SUCCESSOR_PROOF_INVALID".to_owned()]);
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
            peer_fingerprint: "b".repeat(64),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            state: PairState::Active,
            version: 2,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: Some("person-peer".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-peer").unwrap()),
            proposed_at: 100,
            effective_at: Some(200),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        }
    }

    fn registry() -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: revision(),
            freshness: SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 100,
                fresh_until: i64::MAX / 2,
                digest: "e".repeat(64),
            },
            fields: vec![PublishedField {
                key: key(),
                sharing: SharingDisposition::Shareable,
                purpose: "charge".to_owned(),
                kind: FieldClass::Normal,
                effective_at: 150,
            }],
        }
    }

    fn policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(i64::MAX / 2),
        }
    }

    fn access() -> FieldAccessGrant {
        FieldAccessGrant {
            key: key(),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 0,
                    max: 100_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }
    }

    fn grant() -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.sell".to_owned()],
            grant_revision: revision(),
            state: PairAppGrantState::Active,
            version: 1,
        }
    }

    fn envelope() -> CommandEnvelope {
        let fields = vec![ProjectedField {
            key: key(),
            value: 1500,
            masked: false,
        }];
        CommandEnvelope {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: command_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                "pos",
                "charge_to_room",
                "charge",
                &fields,
            )
            .unwrap(),
            grant_revision: revision(),
            prepared_at: 200,
            fields,
            target: None,
        }
    }

    fn sender() -> PairSenderIdentity {
        PairSenderIdentity {
            installation_id: "install-a".to_owned(),
            fingerprint: "c".repeat(64),
            public_key: None,
        }
    }

    fn local() -> PairInstallationIdentity {
        PairInstallationIdentity {
            installation_id: "install-b".to_owned(),
            fingerprint: "b".repeat(64),
            public_key: "d".repeat(64),
        }
    }

    fn sender_key() -> SealKey {
        SealKey::from_seed(&[7u8; 32]).unwrap()
    }

    fn sealed_transport_to(base: String) -> HttpPairCommandTransport {
        transport_to(base).with_seal(PairEnvelopeSealant { key: sender_key() })
    }

    fn masked_registry() -> PublicationRegistry {
        let mut masked = registry();
        masked.fields[0].sharing = SharingDisposition::ShareableMasked;
        masked
    }

    fn charge_target(account_id: &str) -> PairChargeTargetWire {
        PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: account_id.to_owned(),
            stay_id: "stay-1".to_owned(),
        }
    }

    fn addressed_envelope(target: &PairChargeTargetWire) -> CommandEnvelope {
        let mut addressed = envelope();
        addressed.target = Some(charge_target_domain(target));
        addressed.payload_hash = charge_payload_hash(
            &addressed.pair_id,
            &addressed.package_id,
            &addressed.kind,
            &addressed.purpose,
            &addressed.fields,
            Some(target),
        )
        .unwrap();
        addressed
    }

    fn addressed_input(target: &PairChargeTargetWire) -> CommandInput {
        let mut addressed = input();
        addressed.target = Some(charge_target_domain(target));
        addressed
    }

    fn input() -> CommandInput {
        CommandInput {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            fields: vec![(key(), 1500)],
            target: None,
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        policies: Vec<FieldSharingPolicy>,
        registry: Option<PublicationRegistry>,
        access: Vec<FieldAccessGrant>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
        tombstones: Vec<FieldRevocationTombstone>,
        fail_next_tombstone_load: bool,
        fail_queued_pairs: BTreeSet<String>,
        queued_load_pairs: Vec<String>,
        detach_work: Option<Vec<DetachWorkItem>>,
        detach_proof: Option<erpx_identity_access_server::public::field_sharing::DetachSuccessorProof>,
        pair_saves: usize,
    }

    fn repo() -> FakeRepo {
        FakeRepo {
            pair: Some(pair()),
            grants: vec![grant()],
            policies: vec![policy()],
            registry: Some(registry()),
            access: vec![access()],
            ..FakeRepo::default()
        }
    }

    impl PairCommandRepository for FakeRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error> {
            Box::pin(async move { Ok(self.grants.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { Ok(self.registry.clone()) })
        }

        fn load_field_access<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { Ok(self.access.clone()) })
        }

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move {
                if self.fail_next_tombstone_load {
                    self.fail_next_tombstone_load = false;
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "TEST_TOMBSTONE_LOAD_FAILED",
                        "Test tombstone load failure.",
                    )
                    .into());
                }
                Ok(self
                    .tombstones
                    .iter()
                    .filter(|row| row.pair_id.as_str() == pair_id)
                    .cloned()
                    .collect())
            })
        }

        fn load_queued_command_intents<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<CommandIntent>, Self::Error> {
            Box::pin(async move {
                self.queued_load_pairs.push(pair_id.to_owned());
                if self.fail_queued_pairs.contains(pair_id) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "TEST_PAIR_LOAD_FAILED",
                        "Test pair load failure.",
                    )
                    .into());
                }
                let receipt_ids: Vec<String> = self
                    .receipts
                    .iter()
                    .map(|row| row.command_id.clone())
                    .collect();
                let mut queued: Vec<CommandIntent> = self
                    .intents
                    .iter()
                    .filter(|row| {
                        row.pair_id.as_str() == pair_id && !receipt_ids.contains(&row.command_id)
                    })
                    .cloned()
                    .collect();
                queued.sort_by(|left, right| {
                    left.prepared_at
                        .cmp(&right.prepared_at)
                        .then_with(|| left.command_id.cmp(&right.command_id))
                });
                Ok(queued)
            })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                match self
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) if row.payload_hash == intent.payload_hash => *row = intent.clone(),
                    Some(_) => {}
                    None => self.intents.push(intent.clone()),
                }
                Ok(())
            })
        }

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            Box::pin(async move {
                let Some(intent) = self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned()
                else {
                    return Ok(None);
                };
                let Some(pair) = self.pair.clone() else {
                    return Ok(None);
                };
                Ok(Some(CommandCallerBinding {
                    command_id: intent.command_id.clone(),
                    pair_id: intent.pair_id.clone(),
                    company_id: intent.company_id.clone(),
                    holding_id: pair.holding_id.clone(),
                    branch_id: RecordId::new("branch-1").unwrap(),
                    user_id: pair.initiator_user_id.clone(),
                    submitted_at: intent.prepared_at,
                }))
            })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if !self
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }
    }

    impl InstallationPairRepository for FakeRepo {
        type Error = FieldSharingError;

        fn load_pair<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<InstallationPair>, Self::Error> {
            Box::pin(async move { Ok(self.pair.clone()) })
        }

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn save_pair<'a>(
            &'a mut self,
            pair: &'a InstallationPair,
        ) -> PairFuture<'a, InstallationPair, Self::Error> {
            Box::pin(async move {
                self.pair_saves += 1;
                self.pair = Some(pair.clone());
                Ok(pair.clone())
            })
        }

        fn load_detach_open_work<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<DetachWorkItem>, Self::Error> {
            Box::pin(async move {
                match &self.detach_work {
                    Some(items) => Ok(items.clone()),
                    None => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "DETACH_OPEN_WORK_UNSUPPORTED",
                        "This repository cannot load detachment open work.",
                    )
                    .into()),
                }
            })
        }

        fn load_detach_successor_proof<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<
            'a,
            erpx_identity_access_server::public::field_sharing::DetachSuccessorProof,
            Self::Error,
        > {
            Box::pin(async move {
                match &self.detach_proof {
                    Some(proof) => Ok(proof.clone()),
                    None => Err(BusinessError::new(
                        FailureKind::Conflict,
                        "DETACH_SUCCESSOR_PROOF_UNSUPPORTED",
                        "This repository cannot load the successor permission proof for detachment.",
                    )
                    .into()),
                }
            })
        }
    }

    fn detach_approval() -> DetachApproval {
        DetachApproval {
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            grant_revision: revision(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
        }
    }

    fn detach_proof() -> erpx_identity_access_server::public::field_sharing::DetachSuccessorProof {
        erpx_identity_access_server::public::field_sharing::DetachSuccessorProof {
            pair_id: RecordId::new("pair-1").unwrap(),
            pair_version: 2,
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
            verified_at: 250,
        }
    }

    #[tokio::test]
    async fn detach_preflight_legacy_stays_closed_and_redacted() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        let preflight = detach_pair_preflight_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            300,
        )
        .await
        .unwrap();
        assert!(!preflight.eligible);
        assert!(preflight
            .reasons
            .contains(&"PAIR_SENDER_UNAUTHENTICATED".to_owned()));
        assert!(preflight.successor_proof.is_none());
        assert!(preflight.open_work.is_none());
        assert_eq!(fake.pair_saves, 0);
    }

    #[tokio::test]
    async fn detach_with_clearance_rejects_self_approval_and_missing_proof() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let mut self_approval = detach_approval();
        self_approval.branch_approver_person_id = "person-initiator".to_owned();
        self_approval.branch_approver_user_id = UserId::new("user-initiator").unwrap();
        let error = detach_pair_with_clearance_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &self_approval,
            2,
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(fake.pair_saves, 0);
        let mut fake = repo();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        fake.detach_work = Some(Vec::new());
        let error = detach_pair_with_clearance_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_approval(),
            2,
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(fake.pair_saves, 0);
    }

    #[tokio::test]
    async fn detach_with_clearance_fails_closed_without_cryptographic_sender_verifier() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let error = detach_pair_with_clearance_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_approval(),
            2,
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(fake.pair_saves, 0);
    }

    #[cfg(feature = "existing-business")]
    fn detach_seed() -> [u8; 32] {
        [21u8; 32]
    }

    #[cfg(feature = "existing-business")]
    fn detach_signer() -> detach_auth::DetachSigner {
        detach_auth::DetachSigner::new(
            "install-b",
            "install-a",
            "pair-1",
            detach_auth::DetachDirection::InitiatorToPeer,
            &hex::encode(detach_seed()),
        )
        .unwrap()
        .with_agreement_ref(pair().agreement_ref)
    }

    #[cfg(feature = "existing-business")]
    fn detach_pins() -> detach_auth::DetachPins {
        let pin = detach_auth::DetachPin::new(
            "install-b",
            "install-a",
            "pair-1",
            detach_auth::DetachDirection::InitiatorToPeer,
            &hex::encode(detach_signer().public_key().unwrap()),
        )
        .unwrap();
        detach_auth::DetachPins::new(vec![pin]).unwrap()
    }

    #[cfg(feature = "existing-business")]
    fn detach_write_proof(
        approval: &DetachApproval,
        expected_version: i64,
        signed_at: i64,
    ) -> detach_auth::DetachProof {
        detach_signer()
            .write_proof(approval, expected_version, signed_at)
            .unwrap()
    }

    #[cfg(feature = "existing-business")]
    fn detach_preflight_proof(signed_at: i64) -> detach_auth::DetachProof {
        detach_signer().preflight_proof(signed_at).unwrap()
    }

    #[cfg(feature = "existing-business")]
    #[tokio::test]
    async fn detach_with_clearance_pinned_succeeds_once_and_replay_fails() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let approval = detach_approval();
        fake.pair.as_mut().unwrap().peer_approver_person_id =
            Some(approval.centre_approver_person_id.clone());
        fake.pair.as_mut().unwrap().peer_approver_user_id =
            Some(approval.centre_approver_user_id.clone());
        let proof = detach_write_proof(&approval, 2, 300);
        let outcome = detach_pair_with_clearance_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &approval,
            2,
            &detach_pins(),
            Some(&proof),
            300,
        )
        .await
        .unwrap();
        assert_eq!(outcome.pair.state, PairState::Detached);
        assert_eq!(fake.pair_saves, 1);
        let replay = detach_pair_with_clearance_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &approval,
            2,
            &detach_pins(),
            Some(&proof),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(fake.pair_saves, 1);
        assert_eq!(error_code(&replay), "PAIR_SENDER_UNAUTHENTICATED");
    }

    #[cfg(feature = "existing-business")]
    #[tokio::test]
    async fn detach_with_clearance_pinned_rejects_tamper_and_missing_pins() {
        let proof = detach_write_proof(&detach_approval(), 2, 300);
        let trusted = trusted_initiator_sender();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        let mut fake = repo();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let mut tampered = detach_approval();
        tampered.rollback_plan_ref = "rollback-2".to_owned();
        let error = detach_pair_with_clearance_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &tampered,
            2,
            &detach_pins(),
            Some(&proof),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(fake.pair_saves, 0);
        let mut fake = repo();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let error = detach_pair_with_clearance_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_approval(),
            2,
            &detach_auth::DetachPins::empty(),
            Some(&proof),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(fake.pair_saves, 0);
    }

    #[cfg(feature = "existing-business")]
    #[tokio::test]
    async fn detach_with_clearance_pinned_self_approval_forbidden_after_crypto() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let mut self_approval = detach_approval();
        self_approval.branch_approver_person_id = "person-initiator".to_owned();
        self_approval.branch_approver_user_id = UserId::new("user-initiator").unwrap();
        fake.pair.as_mut().unwrap().peer_approver_person_id =
            Some(self_approval.centre_approver_person_id.clone());
        fake.pair.as_mut().unwrap().peer_approver_user_id =
            Some(self_approval.centre_approver_user_id.clone());
        let proof = detach_write_proof(&self_approval, 2, 300);
        let error = detach_pair_with_clearance_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &self_approval,
            2,
            &detach_pins(),
            Some(&proof),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "DETACH_SELF_APPROVAL_FORBIDDEN");
        assert_eq!(fake.pair_saves, 0);
    }

    #[cfg(feature = "existing-business")]
    #[tokio::test]
    async fn detach_preflight_pinned_valid_eligible_bad_proof_redacted() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let proof = detach_preflight_proof(300);
        let preflight = detach_pair_preflight_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_pins(),
            Some(&proof),
            300,
        )
        .await
        .unwrap();
        assert!(preflight.eligible);
        assert!(preflight.reasons.is_empty());
        assert!(preflight.successor_proof.is_none());
        assert_eq!(preflight.open_work.as_ref().map(Vec::len), Some(0));
        let wrong_domain = detach_write_proof(&detach_approval(), 2, 300);
        let redacted = detach_pair_preflight_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_pins(),
            Some(&wrong_domain),
            300,
        )
        .await
        .unwrap();
        assert!(!redacted.eligible);
        assert!(redacted.open_work.is_none());
        assert_eq!(
            redacted.reasons,
            vec!["PAIR_SENDER_UNAUTHENTICATED".to_owned()]
        );
        assert_eq!(fake.pair_saves, 0);
    }

    #[cfg(feature = "existing-business")]
    #[tokio::test]
    async fn detach_preflight_pinned_stale_successor_proof_rejected() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let now = 250 + DETACH_PROOF_MAX_AGE_MS + 1;
        let proof = detach_preflight_proof(now);
        let preflight = detach_pair_preflight_pinned_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &detach_pins(),
            Some(&proof),
            now,
        )
        .await
        .unwrap();
        assert!(preflight.successor_proof.is_none());
        assert!(preflight
            .reasons
            .contains(&"DETACH_SUCCESSOR_PROOF_INVALID".to_owned()));
        assert!(!preflight.eligible);
    }

    #[tokio::test]
    async fn detach_preflight_redacts_proof_and_rejects_stale_proof() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        fake.detach_proof = Some(detach_proof());
        let fresh =
            detach_pair_preflight_destination(&mut fake, &trusted, Some(&local), "pair-1", 300)
                .await
                .unwrap();
        assert!(fresh.successor_proof.is_none());
        assert!(fresh.open_work.is_none());
        assert!(
            !fresh
                .reasons
                .contains(&"DETACH_SUCCESSOR_PROOF_INVALID".to_owned())
        );
        let mut stale_proof = detach_proof();
        stale_proof.verified_at = 250;
        fake.detach_proof = Some(stale_proof);
        let stale = detach_pair_preflight_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            250 + DETACH_PROOF_MAX_AGE_MS + 1,
        )
        .await
        .unwrap();
        assert!(stale.successor_proof.is_none());
        assert!(stale.open_work.is_none());
        assert!(stale
            .reasons
            .contains(&"PAIR_SENDER_UNAUTHENTICATED".to_owned()));
        assert!(!stale.eligible);
    }

    #[tokio::test]
    async fn detach_preflight_rejects_bound_proof_mismatches() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        fake.detach_work = Some(Vec::new());
        let mut version_proof = detach_proof();
        version_proof.pair_version = 1;
        fake.detach_proof = Some(version_proof);
        let stale_version =
            detach_pair_preflight_destination(&mut fake, &trusted, Some(&local), "pair-1", 300)
                .await
                .unwrap();
        assert!(!stale_version.eligible);
        assert!(stale_version
            .reasons
            .contains(&"INSTALLATION_PAIR_REVISION_STALE".to_owned()));
        assert!(stale_version.successor_proof.is_none());
        let mut agreement_proof = detach_proof();
        agreement_proof.agreement_ref = "agreement-2".to_owned();
        fake.detach_proof = Some(agreement_proof);
        let stale_agreement =
            detach_pair_preflight_destination(&mut fake, &trusted, Some(&local), "pair-1", 300)
                .await
                .unwrap();
        assert!(!stale_agreement.eligible);
        assert!(stale_agreement
            .reasons
            .contains(&"DETACH_SUCCESSOR_PROOF_INVALID".to_owned()));
        assert!(stale_agreement.successor_proof.is_none());
        let mut manifest_proof = detach_proof();
        manifest_proof.rollback_plan_ref = "manifest-1".to_owned();
        fake.detach_proof = Some(manifest_proof);
        let stale_manifest =
            detach_pair_preflight_destination(&mut fake, &trusted, Some(&local), "pair-1", 300)
                .await
                .unwrap();
        assert!(!stale_manifest.eligible);
        assert!(stale_manifest
            .reasons
            .contains(&"DETACH_SUCCESSOR_PROOF_INVALID".to_owned()));
        assert!(stale_manifest.successor_proof.is_none());
        assert_eq!(fake.pair_saves, 0);
    }

    struct CountingOwner {
        calls: Arc<AtomicUsize>,
        outcome: ReceiptOutcome,
    }

    impl PairCommandOwner for CountingOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            let outcome = self.outcome;
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (outcome, None)
            })
        }

        fn execute_addressed<'a>(
            &'a self,
            envelope: &'a CommandEnvelope,
            _target: Option<&'a PairChargeTargetWire>,
        ) -> PairOwnerFuture<'a> {
            self.execute(envelope)
        }
    }

    struct RecordedOwner {
        calls: Arc<AtomicUsize>,
    }

    impl PairCommandOwner for RecordedOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (ReceiptOutcome::Confirmed, None)
            })
        }

        fn execute_addressed<'a>(
            &'a self,
            envelope: &'a CommandEnvelope,
            _target: Option<&'a PairChargeTargetWire>,
        ) -> PairOwnerFuture<'a> {
            self.execute(envelope)
        }

        fn recorded<'a>(
            &'a self,
            _envelope: &'a CommandEnvelope,
            _target: Option<&'a PairChargeTargetWire>,
        ) -> PairOwnerRecordedFuture<'a> {
            Box::pin(async move { Some((ReceiptOutcome::Confirmed, None)) })
        }
    }

    struct ProbeOwner {
        calls: Arc<AtomicUsize>,
        recorded_entered: Arc<tokio::sync::Notify>,
        recorded_gate: Arc<tokio::sync::Notify>,
    }

    impl PairCommandOwner for ProbeOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                (ReceiptOutcome::Confirmed, None)
            })
        }

        fn recorded<'a>(
            &'a self,
            _envelope: &'a CommandEnvelope,
            _target: Option<&'a PairChargeTargetWire>,
        ) -> PairOwnerRecordedFuture<'a> {
            let entered = self.recorded_entered.clone();
            let gate = self.recorded_gate.clone();
            Box::pin(async move {
                entered.notify_one();
                gate.notified().await;
                None
            })
        }
    }

    struct TransientOwner {
        calls: Arc<AtomicUsize>,
    }

    impl PairCommandOwner for TransientOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            Box::pin(async move {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    (
                        ReceiptOutcome::Denied,
                        Some("PAIR_DESTINATION_UNAVAILABLE".to_owned()),
                    )
                } else {
                    (ReceiptOutcome::Confirmed, None)
                }
            })
        }
    }

    fn error_code(error: &FieldSharingError) -> &'static str {
        match error {
            FieldSharingError::Business(error) => error.code,
            FieldSharingError::Persistence(_) => "PERSISTENCE",
        }
    }

    #[tokio::test]
    async fn pair_command_destination_confirms_once_and_replays_receipt() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn unclassified_policy_denied_before_owner() {
        let mut fake = repo();
        let mut pol = policy();
        pol.field_class = None;
        fake.policies = vec![pol];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("FIELD_SHARING_NOT_SHAREABLE")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pair_command_destination_recorded_owner_outcome_survives_revision_migration() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            counting,
        )]))
        .unwrap();
        let local = local();
        let first = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(first.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        fake.receipts.clear();
        fake.pair.as_mut().unwrap().grant_revision = "b".repeat(64);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed.command_id, "cmd-0001");
        assert_eq!(replayed.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Confirmed);
        let mut fresh_env = envelope();
        fresh_env.command_id = "cmd-0002".to_owned();
        let fresh = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &fresh_env,
            410,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&fresh), "FIELD_SHARING_POLICY_STALE");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
        let retried = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &fresh_env,
            420,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&retried), "FIELD_SHARING_POLICY_STALE");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn stale_migration_reconciles_scoped_recorded_owner_without_execute() {
        let mut fake = repo();
        fake.pair.as_mut().unwrap().grant_revision = "b".repeat(64);
        let calls = Arc::new(AtomicUsize::new(0));
        let recorded: Arc<dyn PairCommandOwner> = Arc::new(RecordedOwner {
            calls: calls.clone(),
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            recorded,
        )]))
        .unwrap();
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Confirmed);
        let mut forged = envelope();
        forged.command_id = "cmd-forged".to_owned();
        forged.payload_hash = "f".repeat(64);
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &forged,
            410,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == transport_invalid().code
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn legacy_stale_denied_receipt_reconsults_recorded_owner() {
        let mut fake = repo();
        fake.pair.as_mut().unwrap().grant_revision = "b".repeat(64);
        let env = envelope();
        fake.receipts.push(CommandReceipt {
            command_id: env.command_id.clone(),
            pair_id: env.pair_id.clone(),
            package_id: env.package_id.clone(),
            kind: env.kind.clone(),
            payload_hash: env.payload_hash.clone(),
            outcome: ReceiptOutcome::Denied,
            reason: Some("FIELD_SHARING_POLICY_STALE".to_owned()),
            recorded_at: 300,
            checked_at: 300,
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let recorded: Arc<dyn PairCommandOwner> = Arc::new(RecordedOwner {
            calls: calls.clone(),
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            recorded,
        )]))
        .unwrap();
        let local = local();
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "FIELD_SHARING_POLICY_STALE");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Denied);
        assert_eq!(
            fake.receipts[0].reason.as_deref(),
            Some("FIELD_SHARING_POLICY_STALE")
        );
        let lookup_error = lookup_pair_command_destination(
            &mut fake,
            &sender(),
            Some(&local),
            "pair-1",
            &env.command_id,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&lookup_error), "FIELD_SHARING_POLICY_STALE");
    }

    #[tokio::test]
    async fn default_wildcard_policy_and_access_destination_confirmed() {
        let mut fake = repo();
        let mut pol = policy();
        pol.field_id = "*".to_owned();
        fake.policies = vec![pol];
        let mut acc = access();
        acc.key.field_id = "*".to_owned();
        fake.access = vec![acc];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn duplicate_wildcard_policies_deny_as_not_registered() {
        let mut fake = repo();
        let mut pol = policy();
        pol.field_id = "*".to_owned();
        fake.policies = vec![pol.clone(), pol];
        let mut acc = access();
        acc.key.field_id = "*".to_owned();
        fake.access = vec![acc];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("FIELD_SHARING_NOT_REGISTERED")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    fn wildcard_ceiling_repo(disposition: FieldDisposition) -> FakeRepo {
        let mut fake = repo();
        let mut ceiling_policy = policy();
        ceiling_policy.field_id = "*".to_owned();
        fake.policies.push(ceiling_policy);
        let mut ceiling_access = access();
        ceiling_access.key.field_id = "*".to_owned();
        ceiling_access.access.disposition = disposition;
        fake.access.push(ceiling_access);
        fake
    }

    fn envelope_with_value(value: i64) -> CommandEnvelope {
        let mut env = envelope();
        env.fields[0].value = value;
        env.payload_hash = command_payload_hash(
            &env.pair_id,
            "pos",
            "charge_to_room",
            "charge",
            &env.fields,
        )
        .unwrap();
        env
    }

    #[tokio::test]
    async fn explicit_wildcard_ceiling_denies_exact_value_outside_default_range() {
        let mut fake = wildcard_ceiling_repo(FieldDisposition::Ranged { min: 0, max: 2_000 });
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope_with_value(3_500),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("FIELD_SHARING_VALUE_OUT_OF_RANGE")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let mut fake = wildcard_ceiling_repo(FieldDisposition::Locked);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("FIELD_SHARING_LOCKED"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn stale_or_ambiguous_wildcard_does_not_block_exact_destination() {
        let mut fake = wildcard_ceiling_repo(FieldDisposition::Ranged { min: 0, max: 2_000 });
        fake.policies[1].grant_revision = "b".repeat(64);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope_with_value(3_500),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut fake = wildcard_ceiling_repo(FieldDisposition::Ranged { min: 0, max: 2_000 });
        let mut successor = fake.policies[1].clone();
        successor.version = 2;
        fake.policies.push(successor);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope_with_value(3_500),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn scoped_recorded_waits_for_in_flight_owner() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GatedOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut blocked_env = envelope();
        blocked_env.command_id = "cmd-blocked".to_owned();
        let scoped_first = scoped.clone();
        let first_env = blocked_env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let scoped_probe = scoped.clone();
        let probe_env = blocked_env.clone();
        let probe = tokio::spawn(async move { scoped_probe.recorded(&probe_env, None).await });
        wait_for_waiters(&scoped, "cmd-blocked", 1).await;
        gate.notify_waiters();
        let recorded = tokio::time::timeout(Duration::from_secs(5), probe)
            .await
            .expect("recorded probe must settle after leader completion")
            .unwrap();
        assert_eq!(recorded, Some((ReceiptOutcome::Confirmed, None)));
        let outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("leader must finish")
            .unwrap();
        assert_eq!(outcome.0, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn scoped_recorded_delegation_blocks_concurrent_execute_until_probe_resolves() {
        let calls = Arc::new(AtomicUsize::new(0));
        let recorded_entered = Arc::new(tokio::sync::Notify::new());
        let recorded_gate = Arc::new(tokio::sync::Notify::new());
        let probe_owner: Arc<dyn PairCommandOwner> = Arc::new(ProbeOwner {
            calls: calls.clone(),
            recorded_entered: recorded_entered.clone(),
            recorded_gate: recorded_gate.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                probe_owner,
            )]))
            .unwrap(),
        );
        let mut env = envelope();
        env.command_id = "cmd-probe".to_owned();
        let scoped_probe = scoped.clone();
        let probe_env = env.clone();
        let probe = tokio::spawn(async move { scoped_probe.recorded(&probe_env, None).await });
        tokio::time::timeout(Duration::from_secs(5), recorded_entered.notified())
            .await
            .unwrap();
        let scoped_first = scoped.clone();
        let first_env = env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        wait_for_waiters(&scoped, "cmd-probe", 1).await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        recorded_gate.notify_waiters();
        let recorded = tokio::time::timeout(Duration::from_secs(5), probe)
            .await
            .expect("recorded probe must settle after inner resolves")
            .unwrap();
        let outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("leader must finish after probe")
            .unwrap();
        assert_eq!(outcome.0, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(
            recorded.is_none()
                || recorded == Some((ReceiptOutcome::Confirmed, None))
        );
    }

    #[test]
    fn legacy_envelope_wire_omits_target_and_parses_without_it() {
        let wire = envelope_wire(&envelope());
        let json = serde_json::to_string(&wire).unwrap();
        assert!(!json.contains("\"target\""), "{json}");
        let parsed: PairCommandEnvelopeWire = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, wire);
        assert_eq!(validated_wire_target(&parsed).unwrap(), None);
        assert_eq!(envelope_from_wire(&parsed).unwrap(), envelope());
        let bogus = json.replacen('{', "{\"bogus\":1,", 1);
        assert!(serde_json::from_str::<PairCommandEnvelopeWire>(&bogus).is_err());
    }

    #[test]
    fn addressed_envelope_wire_carries_validated_target() {
        let target = charge_target("account-2");
        let wire = envelope_wire_with_target(&envelope(), Some(&target));
        let json = serde_json::to_string(&wire).unwrap();
        assert!(json.contains("\"account_id\":\"account-2\""), "{json}");
        let parsed: PairCommandEnvelopeWire = serde_json::from_str(&json).unwrap();
        assert_eq!(validated_wire_target(&parsed).unwrap(), Some(target));
        let invalid = PairChargeTargetWire {
            property_id: "property 1".to_owned(),
            account_id: "account-1".to_owned(),
            stay_id: "stay-1".to_owned(),
        };
        assert_eq!(
            invalid.validate().unwrap_err().code,
            transport_invalid().code
        );
    }

    #[tokio::test]
    async fn confirmed_receipt_replay_never_executes_owner_and_changed_target_conflicts() {
        let mut fake = repo();
        let first_target = charge_target("account-2");
        let stored = addressed_envelope(&first_target);
        fake.intents.push(CommandIntent {
            command_id: stored.command_id.clone(),
            pair_id: stored.pair_id.clone(),
            company_id: stored.company_id.clone(),
            package_id: stored.package_id.clone(),
            kind: stored.kind.clone(),
            purpose: stored.purpose.clone(),
            payload_hash: stored.payload_hash.clone(),
            grant_revision: stored.grant_revision.clone(),
            prepared_at: stored.prepared_at,
            sent_at: Some(300),
            fields: stored.fields.clone(),
            target: stored.target.clone(),
        });
        fake.receipts.push(CommandReceipt {
            command_id: stored.command_id.clone(),
            pair_id: stored.pair_id.clone(),
            package_id: stored.package_id.clone(),
            kind: stored.kind.clone(),
            payload_hash: stored.payload_hash.clone(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let local = local();
        let same = execute_pair_command_destination_addressed(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &stored,
            Some(&first_target),
            400,
        )
        .await
        .unwrap();
        assert_eq!(same.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(same.recorded_at, 250);
        let changed_target = charge_target("account-3");
        let changed_env = addressed_envelope(&changed_target);
        let changed = execute_pair_command_destination_addressed(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &changed_env,
            Some(&changed_target),
            410,
        )
        .await
        .unwrap();
        assert_eq!(changed.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(changed.reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(changed.payload_hash, stored.payload_hash);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Confirmed);
        assert_eq!(fake.receipts[0].payload_hash, stored.payload_hash);
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn targeted_first_execution_stores_durable_target_binding() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let target = charge_target("account-2");
        let env = addressed_envelope(&target);
        let local = local();
        let receipt = execute_pair_command_destination_addressed(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            Some(&target),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].target, Some(charge_target_domain(&target)));
        assert_eq!(fake.intents[0].payload_hash, env.payload_hash);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].payload_hash, env.payload_hash);
        let fresh_calls = Arc::new(AtomicUsize::new(0));
        let fresh_owner = CountingOwner {
            calls: fresh_calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let replayed = execute_pair_command_destination_addressed(
            &mut fake,
            &fresh_owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            Some(&target),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(fresh_calls.load(Ordering::SeqCst), 0);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn targeted_execution_rejects_legacy_payload_hash() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let target = charge_target("account-2");
        let local = local();
        let receipt = execute_pair_command_destination_addressed(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            Some(&target),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some(transport_invalid().code));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].target, Some(charge_target_domain(&target)));
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Denied);
    }

    #[test]
    fn targeted_payload_hash_binds_every_target_field() {
        let env = envelope();
        let hash = |target: Option<&PairChargeTargetWire>| {
            charge_payload_hash(
                &env.pair_id,
                &env.package_id,
                &env.kind,
                &env.purpose,
                &env.fields,
                target,
            )
            .unwrap()
        };
        let legacy = hash(None);
        let account_2 = charge_target("account-2");
        let targeted = hash(Some(&account_2));
        assert_eq!(targeted, hash(Some(&account_2)));
        assert_ne!(targeted, legacy);
        assert_ne!(hash(Some(&charge_target("account-3"))), targeted);
        let mut other_property = account_2.clone();
        other_property.property_id = "property-2".to_owned();
        assert_ne!(hash(Some(&other_property)), targeted);
        let mut other_stay = account_2.clone();
        other_stay.stay_id = "stay-2".to_owned();
        assert_ne!(hash(Some(&other_stay)), targeted);
    }

    #[tokio::test]
    async fn addressed_destination_denies_target_on_non_charge_kind() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut addressed = envelope();
        addressed.kind = "sync_lead".to_owned();
        addressed.payload_hash = command_payload_hash(
            &addressed.pair_id,
            &addressed.package_id,
            &addressed.kind,
            &addressed.purpose,
            &addressed.fields,
        )
        .unwrap();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        let target = charge_target("account-2");
        let receipt = execute_pair_command_destination_addressed(
            &mut fake,
            &owner,
            &trusted,
            Some(&local),
            "pair-1",
            &addressed,
            Some(&target),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some(transport_invalid().code));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn scoped_owner_conflicts_same_command_with_different_target() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            counting,
        )]))
        .unwrap();
        let env = envelope();
        let first_target = charge_target("account-2");
        let (outcome, _) = owner.execute_addressed(&env, Some(&first_target)).await;
        assert_eq!(outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let (outcome, reason) = owner
            .execute_addressed(&env, Some(&charge_target("account-3")))
            .await;
        assert_eq!(outcome, ReceiptOutcome::Conflicted);
        assert_eq!(reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let (outcome, _) = owner.execute_addressed(&env, Some(&first_target)).await;
        assert_eq!(outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let (outcome, _) = owner.execute_addressed(&env, None).await;
        assert_eq!(outcome, ReceiptOutcome::Conflicted);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn non_charge_envelope() -> CommandEnvelope {
        let mut env = envelope();
        env.kind = "field_note".to_owned();
        env.payload_hash = charge_payload_hash(
            &RecordId::new("pair-1").unwrap(),
            &env.package_id,
            &env.kind,
            &env.purpose,
            &env.fields,
            None,
        )
        .unwrap();
        env
    }

    fn trusted_initiator_sender() -> PairSenderIdentity {
        let signer = handshake_auth::HandshakeSigner::from_seed(
            [11u8; 32],
            "install-a",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        PairSenderIdentity {
            installation_id: signer.installation_id().to_owned(),
            fingerprint: signer.fingerprint(),
            public_key: Some(signer.public_key_hex()),
        }
    }

    fn trusted_peer_sender() -> PairSenderIdentity {
        let signer = handshake_auth::HandshakeSigner::from_seed(
            [13u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        PairSenderIdentity {
            installation_id: signer.installation_id().to_owned(),
            fingerprint: signer.fingerprint(),
            public_key: Some(signer.public_key_hex()),
        }
    }

    fn peer_local() -> PairInstallationIdentity {
        let signer = handshake_auth::HandshakeSigner::from_seed(
            [12u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        PairInstallationIdentity {
            installation_id: signer.installation_id().to_owned(),
            fingerprint: signer.fingerprint(),
            public_key: signer.public_key_hex(),
        }
    }

    fn initiator_local() -> PairInstallationIdentity {
        let signer = handshake_auth::HandshakeSigner::from_seed(
            [14u8; 32],
            "install-a",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        PairInstallationIdentity {
            installation_id: signer.installation_id().to_owned(),
            fingerprint: signer.fingerprint(),
            public_key: signer.public_key_hex(),
        }
    }

    #[tokio::test]
    async fn non_charge_initiator_self_asserted_headers_denied_zero_rows() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let error = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &sender(),
            Some(&local()),
            "pair-1",
            &non_charge_envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn non_charge_initiator_bound_key_wrong_stored_fingerprint_denied() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let error = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &trusted_initiator_sender(),
            Some(&local()),
            "pair-1",
            &non_charge_envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_FINGERPRINT_MISMATCH");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn non_charge_initiator_bound_to_stored_executes_once_and_replays() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let env = non_charge_envelope();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let denied = lookup_pair_command_destination(
            &mut fake,
            &sender(),
            None,
            "pair-1",
            &env.command_id,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&denied), "PAIR_SENDER_UNAUTHENTICATED");
        let found = lookup_pair_command_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            &env.command_id,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(found, receipt);
    }

    #[tokio::test]
    async fn non_charge_peer_bound_to_stored_executes_at_initiator_destination() {
        let mut fake = repo();
        let trusted = trusted_peer_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = initiator_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let env = non_charge_envelope();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_charge_initiator_destination_identity_substitution_denied() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        let substituted = PairSenderIdentity {
            installation_id: "install-a".to_owned(),
            fingerprint: local.fingerprint.clone(),
            public_key: Some(local.public_key.clone()),
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let error = execute_pair_command_destination(
            &mut fake,
            &*counting,
            &substituted,
            Some(&local),
            "pair-1",
            &non_charge_envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_FINGERPRINT_MISMATCH");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    fn foreign_key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "lead".to_owned(),
            field_id: "lead.contact_name".to_owned(),
        }
    }

    fn wrong_package_repo() -> FakeRepo {
        let mut fake = repo();
        fake.registry.as_mut().unwrap().fields.push(PublishedField {
            key: foreign_key(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            kind: FieldClass::Normal,
            effective_at: 150,
        });
        let mut foreign_policy = policy();
        foreign_policy.app_id = "crm".to_owned();
        foreign_policy.module_id = "crm".to_owned();
        foreign_policy.record_type = "lead".to_owned();
        foreign_policy.field_id = "lead.contact_name".to_owned();
        fake.policies.push(foreign_policy);
        let mut foreign_access = access();
        foreign_access.key = foreign_key();
        fake.access.push(foreign_access);
        fake
    }

    fn wrong_package_envelope(fields: Vec<ProjectedField<i64>>) -> CommandEnvelope {
        let mut env = non_charge_envelope();
        env.fields = fields;
        env.payload_hash = charge_payload_hash(
            &env.pair_id,
            &env.package_id,
            &env.kind,
            &env.purpose,
            &env.fields,
            None,
        )
        .unwrap();
        env
    }

    #[tokio::test]
    async fn non_charge_wrong_package_field_denied_before_owner() {
        let mut fake = wrong_package_repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let env = wrong_package_envelope(vec![ProjectedField {
            key: foreign_key(),
            value: 1500,
            masked: false,
        }]);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some(field_publication_invalid().code)
        );
        assert_eq!(receipt.package_id.as_str(), "pos");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn non_charge_mixed_package_fields_denied_before_owner() {
        let mut fake = wrong_package_repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let env = wrong_package_envelope(vec![
            ProjectedField {
                key: key(),
                value: 1500,
                masked: false,
            },
            ProjectedField {
                key: foreign_key(),
                value: 1500,
                masked: false,
            },
        ]);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &trusted,
            Some(&local),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some(field_publication_invalid().code)
        );
        assert_eq!(receipt.package_id.as_str(), "pos");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[test]
    fn sender_pin_charge_exempt_admits_self_asserted_initiator() {
        let pair = pair();
        assert!(
            authenticate_sender(&pair, &sender(), Some(&local()), Some(CHARGE_TO_ROOM_KIND))
                .is_ok()
        );
    }

    #[test]
    fn sender_pin_initiator_denied_without_charge_exemption() {
        let pair = pair();
        assert_eq!(
            authenticate_sender(&pair, &sender(), Some(&local()), None)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        assert_eq!(
            authenticate_sender(&pair, &trusted_initiator_sender(), Some(&local()), None)
                .unwrap_err()
                .code,
            "INSTALLATION_FINGERPRINT_MISMATCH"
        );
    }

    #[test]
    fn sender_pin_counterparty_mirrored_both_directions() {
        let mut pair = pair();
        let peer = trusted_peer_sender();
        pair.peer_fingerprint = peer.fingerprint.clone();
        assert!(
            authenticate_sender(&pair, &peer, Some(&initiator_local()), None).is_ok()
        );
        assert_eq!(
            authenticate_sender(&pair, &peer, Some(&peer_local()), None)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let stranger = PairSenderIdentity {
            installation_id: "install-x".to_owned(),
            fingerprint: "c".repeat(64),
            public_key: None,
        };
        assert_eq!(
            authenticate_sender(&pair, &stranger, None, None)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    struct GatedOwner {
        calls: Arc<AtomicUsize>,
        gate: Arc<tokio::sync::Notify>,
        entered: Arc<tokio::sync::Notify>,
    }

    impl PairCommandOwner for GatedOwner {
        fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            let gate = self.gate.clone();
            let entered = self.entered.clone();
            let blocked = envelope.command_id == "cmd-blocked";
            Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                if blocked {
                    entered.notify_one();
                    gate.notified().await;
                }
                (ReceiptOutcome::Confirmed, None)
            })
        }
    }

    #[tokio::test]
    async fn scoped_owner_blocked_command_does_not_block_other_command() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GatedOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut blocked_env = envelope();
        blocked_env.command_id = "cmd-blocked".to_owned();
        let mut other_env = envelope();
        other_env.command_id = "cmd-other".to_owned();
        let scoped_first = scoped.clone();
        let first_env = blocked_env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let other = tokio::time::timeout(
            Duration::from_secs(5),
            scoped.execute_addressed(&other_env, None),
        )
        .await
        .expect("other command must not wait on the blocked command");
        assert_eq!(other.0, ReceiptOutcome::Confirmed);
        let scoped_dup = scoped.clone();
        let dup_env = blocked_env.clone();
        let duplicate = tokio::spawn(async move {
            scoped_dup.execute_addressed(&dup_env, None).await
        });
        gate.notify_waiters();
        let first_outcome = first.await.unwrap();
        let duplicate_outcome = duplicate.await.unwrap();
        assert_eq!(first_outcome.0, ReceiptOutcome::Confirmed);
        assert_eq!(duplicate_outcome, first_outcome);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    struct GateOnceOwner {
        calls: Arc<AtomicUsize>,
        gate: Arc<tokio::sync::Notify>,
        entered: Arc<tokio::sync::Notify>,
    }

    impl PairCommandOwner for GateOnceOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            let gate = self.gate.clone();
            let entered = self.entered.clone();
            Box::pin(async move {
                let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
                if first {
                    entered.notify_one();
                    gate.notified().await;
                }
                (ReceiptOutcome::Confirmed, None)
            })
        }
    }

    async fn wait_for_waiters(scoped: &ScopedPairCommandOwner, command_id: &str, expected: usize) {
        let settled = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let count = {
                    let seen = scoped
                        .seen
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    seen.in_flight
                        .get(command_id)
                        .map(|flight| flight.waiters.len())
                        .unwrap_or(0)
                };
                if count == expected {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        settled.expect("waiter registration must settle");
    }

    #[tokio::test]
    async fn scoped_owner_concurrent_duplicates_all_wake_with_stable_outcome() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GatedOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut blocked_env = envelope();
        blocked_env.command_id = "cmd-blocked".to_owned();
        let scoped_first = scoped.clone();
        let first_env = blocked_env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let mut duplicates = Vec::new();
        for _ in 0..3 {
            let scoped_dup = scoped.clone();
            let dup_env = blocked_env.clone();
            duplicates.push(tokio::spawn(async move {
                scoped_dup.execute_addressed(&dup_env, None).await
            }));
        }
        wait_for_waiters(&scoped, "cmd-blocked", 3).await;
        gate.notify_waiters();
        let first_outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("leader must finish")
            .unwrap();
        assert_eq!(first_outcome.0, ReceiptOutcome::Confirmed);
        for duplicate in duplicates {
            let outcome = tokio::time::timeout(Duration::from_secs(5), duplicate)
                .await
                .expect("every waiter must be woken")
                .unwrap();
            assert_eq!(outcome, first_outcome);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn scoped_owner_leader_cancellation_promotes_waiter() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GateOnceOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut env = envelope();
        env.command_id = "cmd-cancelled-leader".to_owned();
        let scoped_first = scoped.clone();
        let first_env = env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let scoped_dup = scoped.clone();
        let dup_env = env.clone();
        let duplicate = tokio::spawn(async move {
            scoped_dup.execute_addressed(&dup_env, None).await
        });
        wait_for_waiters(&scoped, "cmd-cancelled-leader", 1).await;
        first.abort();
        let _ = first.await;
        let outcome = tokio::time::timeout(Duration::from_secs(5), duplicate)
            .await
            .expect("waiter must be promoted after leader cancellation")
            .unwrap();
        assert_eq!(outcome.0, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let replayed = scoped.execute_addressed(&env, None).await;
        assert_eq!(replayed, outcome);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    struct SwapFlightOwner {
        seen: Arc<std::sync::Mutex<ScopedSeen>>,
    }

    impl PairCommandOwner for SwapFlightOwner {
        fn execute<'a>(&'a self, envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let seen = self.seen.clone();
            let command_id = envelope.command_id.clone();
            Box::pin(async move {
                let mut seen = seen_lock(&seen);
                if let Some(flight) = seen.in_flight.get_mut(&command_id) {
                    flight.identity = "swapped-claim".to_owned();
                }
                drop(seen);
                (ReceiptOutcome::Confirmed, None)
            })
        }
    }

    #[tokio::test]
    async fn scoped_owner_stale_leader_completion_is_rejected() {
        let seen = Arc::new(std::sync::Mutex::new(ScopedSeen {
            completed: BTreeMap::new(),
            order: VecDeque::new(),
            in_flight: BTreeMap::new(),
        }));
        let swapping: Arc<dyn PairCommandOwner> = Arc::new(SwapFlightOwner {
            seen: seen.clone(),
        });
        let scoped = ScopedPairCommandOwner {
            owners: BTreeMap::from([("charge_to_room".to_owned(), swapping)]),
            seen: seen.clone(),
        };
        let mut env = envelope();
        env.command_id = "cmd-stale-claim".to_owned();
        let outcome = scoped.execute_addressed(&env, None).await;
        assert_eq!(outcome.0, ReceiptOutcome::Confirmed);
        let seen = seen_lock(&seen);
        assert!(!seen.completed.contains_key("cmd-stale-claim"));
        assert_eq!(
            seen.in_flight
                .get("cmd-stale-claim")
                .map(|flight| flight.identity.as_str()),
            Some("swapped-claim")
        );
    }

    #[tokio::test]
    async fn scoped_owner_waiter_cancellation_removes_waiter_and_leader_completes() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GatedOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut blocked_env = envelope();
        blocked_env.command_id = "cmd-blocked".to_owned();
        let scoped_first = scoped.clone();
        let first_env = blocked_env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let scoped_dup = scoped.clone();
        let dup_env = blocked_env.clone();
        let duplicate = tokio::spawn(async move {
            scoped_dup.execute_addressed(&dup_env, None).await
        });
        wait_for_waiters(&scoped, "cmd-blocked", 1).await;
        duplicate.abort();
        let _ = duplicate.await;
        wait_for_waiters(&scoped, "cmd-blocked", 0).await;
        gate.notify_waiters();
        let outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("leader must finish after waiter cancellation")
            .unwrap();
        assert_eq!(outcome.0, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let replayed = scoped.execute_addressed(&blocked_env, None).await;
        assert_eq!(replayed, outcome);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn scoped_owner_seen_cache_is_bounded() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let scoped = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            counting,
        )]))
        .unwrap();
        let mut env = envelope();
        for index in 0..=SCOPED_PAIR_COMMAND_SEEN_MAX {
            env.command_id = format!("cmd-{index}");
            scoped.execute_addressed(&env, None).await;
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 1
        );
        env.command_id = format!("cmd-{}", SCOPED_PAIR_COMMAND_SEEN_MAX);
        scoped.execute_addressed(&env, None).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 1
        );
        env.command_id = "cmd-0".to_owned();
        scoped.execute_addressed(&env, None).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            SCOPED_PAIR_COMMAND_SEEN_MAX + 2
        );
    }

    #[tokio::test]
    async fn scoped_owner_denied_outcome_is_not_cached_and_retries_owner() {
        let calls = Arc::new(AtomicUsize::new(0));
        let transient: Arc<dyn PairCommandOwner> = Arc::new(TransientOwner {
            calls: calls.clone(),
        });
        let scoped = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            transient,
        )]))
        .unwrap();
        let mut env = envelope();
        env.command_id = "cmd-transient".to_owned();
        let first = scoped.execute_addressed(&env, None).await;
        assert_eq!(
            first,
            (
                ReceiptOutcome::Denied,
                Some("PAIR_DESTINATION_UNAVAILABLE".to_owned())
            )
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let retried = scoped.execute_addressed(&env, None).await;
        assert_eq!(retried, (ReceiptOutcome::Confirmed, None));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let replayed = scoped.execute_addressed(&env, None).await;
        assert_eq!(replayed, retried);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    struct GatedTransientOwner {
        calls: Arc<AtomicUsize>,
        gate: Arc<tokio::sync::Notify>,
        entered: Arc<tokio::sync::Notify>,
    }

    impl PairCommandOwner for GatedTransientOwner {
        fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
            let calls = self.calls.clone();
            let gate = self.gate.clone();
            let entered = self.entered.clone();
            Box::pin(async move {
                if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    entered.notify_one();
                    gate.notified().await;
                    (
                        ReceiptOutcome::Denied,
                        Some("PAIR_DESTINATION_UNAVAILABLE".to_owned()),
                    )
                } else {
                    (ReceiptOutcome::Confirmed, None)
                }
            })
        }
    }

    #[tokio::test]
    async fn scoped_owner_concurrent_waiters_retry_after_transient_denied() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let entered = Arc::new(tokio::sync::Notify::new());
        let gated: Arc<dyn PairCommandOwner> = Arc::new(GatedTransientOwner {
            calls: calls.clone(),
            gate: gate.clone(),
            entered: entered.clone(),
        });
        let scoped = Arc::new(
            ScopedPairCommandOwner::try_new(BTreeMap::from([(
                "charge_to_room".to_owned(),
                gated,
            )]))
            .unwrap(),
        );
        let mut env = envelope();
        env.command_id = "cmd-transient-waiters".to_owned();
        let scoped_first = scoped.clone();
        let first_env = env.clone();
        let first = tokio::spawn(async move {
            scoped_first.execute_addressed(&first_env, None).await
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        let mut duplicates = Vec::new();
        for _ in 0..2 {
            let scoped_dup = scoped.clone();
            let dup_env = env.clone();
            duplicates.push(tokio::spawn(async move {
                scoped_dup.execute_addressed(&dup_env, None).await
            }));
        }
        wait_for_waiters(&scoped, "cmd-transient-waiters", 2).await;
        gate.notify_waiters();
        let first_outcome = tokio::time::timeout(Duration::from_secs(5), first)
            .await
            .expect("leader must finish")
            .unwrap();
        assert_eq!(
            first_outcome,
            (
                ReceiptOutcome::Denied,
                Some("PAIR_DESTINATION_UNAVAILABLE".to_owned())
            )
        );
        for duplicate in duplicates {
            let outcome = tokio::time::timeout(Duration::from_secs(5), duplicate)
                .await
                .expect("waiter must retry after transient denial")
                .unwrap();
            assert_eq!(outcome, (ReceiptOutcome::Confirmed, None));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let replayed = scoped.execute_addressed(&env, None).await;
        assert_eq!(replayed, (ReceiptOutcome::Confirmed, None));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn destination_transient_denied_is_not_persisted_and_retry_confirms() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let transient: Arc<dyn PairCommandOwner> = Arc::new(TransientOwner {
            calls: calls.clone(),
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            transient,
        )]))
        .unwrap();
        let local = local();
        let first = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(first.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            first.reason.as_deref(),
            Some("PAIR_DESTINATION_UNAVAILABLE")
        );
        assert!(fake.receipts.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let retried = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(retried.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Confirmed);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            500,
        )
        .await
        .unwrap();
        assert_eq!(replayed, retried);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn destination_preseeded_transient_denied_receipt_retries_owner() {
        let mut fake = repo();
        let env = envelope();
        fake.receipts.push(CommandReceipt {
            command_id: env.command_id.clone(),
            pair_id: env.pair_id.clone(),
            package_id: env.package_id.clone(),
            kind: env.kind.clone(),
            payload_hash: env.payload_hash.clone(),
            outcome: ReceiptOutcome::Denied,
            reason: Some("PAIR_DESTINATION_UNAVAILABLE".to_owned()),
            recorded_at: 300,
            checked_at: 300,
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let transient: Arc<dyn PairCommandOwner> = Arc::new(TransientOwner {
            calls: calls.clone(),
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            transient,
        )]))
        .unwrap();
        let local = local();
        let first = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            400,
        )
        .await
        .unwrap();
        assert_eq!(first.outcome, ReceiptOutcome::Denied);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let retried = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            500,
        )
        .await
        .unwrap();
        assert_eq!(retried.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &env,
            600,
        )
        .await
        .unwrap();
        assert_eq!(replayed.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(replayed.reason, None);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn transport_sends_configured_charge_target_and_legacy_omits_it() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut fake = repo();
        let mut transport = sealed_transport_to(base).with_charge_target(charge_target("account-2"));
        let outcome = prepare_and_send_pair_command(
            &mut fake,
            &mut transport,
            &addressed_input(&charge_target("account-2")),
            200,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let start = sent[0].find('{').unwrap();
        let wire: PairCommandEnvelopeWire = serde_json::from_str(&sent[0][start..]).unwrap();
        assert_eq!(wire.target, Some(charge_target("account-2")));
        assert_eq!(
            wire.payload_hash,
            addressed_envelope(&charge_target("account-2")).payload_hash
        );
        assert_eq!(wire.seal.as_ref().unwrap().len(), 128);
        drop(sent);
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(!sent[0].contains("\"target\""), "{}", sent[0]);
    }

    #[tokio::test]
    async fn unsigned_targeted_send_is_refused_without_post() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut fake = repo();
        let mut transport = transport_to(base).with_charge_target(charge_target("account-2"));
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.receipt, None);
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sealed_target_change_on_same_transport_is_refused_without_post() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut transport =
            sealed_transport_to(base).with_charge_target(charge_target("account-2"));
        let sent: TransportReply = transport
            .send(&addressed_envelope(&charge_target("account-2")))
            .await
            .unwrap();
        assert!(matches!(sent, TransportReply::Receipt(_)));
        assert_eq!(requests.lock().unwrap().len(), 1);
        transport
            .set_charge_target(charge_target("account-3"))
            .unwrap();
        let error = transport
            .send(&addressed_envelope(&charge_target("account-2")))
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), PAIR_CHARGE_TARGET_MISMATCH);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn scoped_pair_owner_confirms_queued_command_end_to_end() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let owner = ScopedPairCommandOwner::try_new(BTreeMap::from([(
            "charge_to_room".to_owned(),
            counting,
        )]))
        .unwrap();
        let local = local();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(300));
        assert_eq!(fake.receipts.len(), 1);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let direct = owner.execute(&envelope()).await;
        assert_eq!(direct.0, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut conflicted = envelope();
        conflicted.fields[0].value = 1600;
        conflicted.payload_hash = command_payload_hash(
            &conflicted.pair_id,
            &conflicted.package_id,
            &conflicted.kind,
            &conflicted.purpose,
            &conflicted.fields,
        )
        .unwrap();
        let direct = owner.execute(&conflicted).await;
        assert_eq!(direct.0, ReceiptOutcome::Conflicted);
        assert_eq!(direct.1.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn scoped_pair_owner_denies_unregistered_kind_before_delegate() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let counting: Arc<dyn PairCommandOwner> = Arc::new(CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        });
        let owner =
            ScopedPairCommandOwner::try_new(BTreeMap::from([("other_kind".to_owned(), counting)]))
                .unwrap();
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("PAIR_DESTINATION_OWNER_NOT_CONFIGURED")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
        let invalid: Arc<dyn PairCommandOwner> = Arc::new(DeniedPairCommandOwner);
        let error = ScopedPairCommandOwner::try_new(BTreeMap::from([("".to_owned(), invalid)]))
            .err()
            .unwrap();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
    }

    #[test]
    fn charge_to_room_registry_defines_kind_package_and_amount_field() {
        assert_eq!(CHARGE_TO_ROOM_KIND, "charge_to_room");
        assert_eq!(CHARGE_TO_ROOM_PACKAGE, "pos");
        assert_eq!(pair_command_kinds(), ["charge_to_room"]);
        let publications = charge_to_room_field_publications();
        validate_field_publications(&publications).unwrap();
        assert_eq!(publications.len(), 1);
        assert_eq!(publications[0].key, key());
        assert_eq!(publications[0].kind, FieldClass::Normal);
        assert_eq!(envelope().kind, CHARGE_TO_ROOM_KIND);
        assert_eq!(envelope().package_id, CHARGE_TO_ROOM_PACKAGE);
        assert_eq!(
            pair_app_permission_ids(CHARGE_TO_ROOM_PACKAGE),
            Some(&["pos.sell"][..])
        );
        assert_eq!(envelope().fields[0].key, publications[0].key);
    }

    #[tokio::test]
    async fn pair_command_destination_locked_field_denied_before_owner() {
        let mut fake = repo();
        fake.access = vec![FieldAccessGrant {
            key: key(),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("FIELD_SHARING_LOCKED"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_destination_cross_company_denied_before_owner() {
        let mut fake = repo();
        let mut stored = pair();
        stored.peer_company_id = CompanyId::new("company-2").unwrap();
        fake.pair = Some(stored);
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("CROSS_COMPANY_PAIRING_FORBIDDEN")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pair_command_destination_cross_company_replay_denied_before_owner() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        fake.pair.as_mut().unwrap().peer_company_id = CompanyId::new("company-2").unwrap();
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn pair_command_destination_sender_mismatch_records_nothing() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut stranger = sender();
        stranger.installation_id = "install-x".to_owned();
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &stranger,
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_destination_lookup_unknown_creates_nothing() {
        let mut fake = repo();
        let trusted = trusted_initiator_sender();
        fake.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        let found = lookup_pair_command_destination(
            &mut fake,
            &trusted,
            Some(&local),
            "pair-1",
            "cmd-missing",
        )
        .await
        .unwrap();
        assert!(found.is_none());
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    struct FakeDestination {
        fake: Arc<tokio::sync::Mutex<FakeRepo>>,
        owner: Arc<CountingOwner>,
        local: PairInstallationIdentity,
    }

    impl PairCommandDestination for FakeDestination {
        fn charge_verifier(&self) -> Option<VerifyingKey> {
            Some(sender_key().verifying_key())
        }

        fn charge_registry<'a>(
            &'a self,
            _pair_id: &'a str,
            _now: i64,
        ) -> PairDestinationFuture<'a, Option<PublicationRegistry>> {
            Box::pin(async move {
                let fake = self.fake.lock().await;
                Ok(fake.registry.clone())
            })
        }

        fn execute_addressed<'a>(
            &'a self,
            pair_id: &'a str,
            sender: &'a PairSenderIdentity,
            envelope: &'a CommandEnvelope,
            target: Option<&'a PairChargeTargetWire>,
            now: i64,
        ) -> PairDestinationFuture<'a, CommandReceipt> {
            Box::pin(async move {
                let mut fake = self.fake.lock().await;
                execute_pair_command_destination_addressed(
                    &mut *fake,
                    self.owner.as_ref(),
                    sender,
                    Some(&self.local),
                    pair_id,
                    envelope,
                    target,
                    now,
                )
                .await
                .map_err(business)
            })
        }

        fn execute<'a>(
            &'a self,
            pair_id: &'a str,
            sender: &'a PairSenderIdentity,
            envelope: &'a CommandEnvelope,
            now: i64,
        ) -> PairDestinationFuture<'a, CommandReceipt> {
            Box::pin(async move {
                let mut fake = self.fake.lock().await;
                execute_pair_command_destination(
                    &mut *fake,
                    self.owner.as_ref(),
                    sender,
                    Some(&self.local),
                    pair_id,
                    envelope,
                    now,
                )
                .await
                .map_err(business)
            })
        }

        fn lookup<'a>(
            &'a self,
            pair_id: &'a str,
            command_id: &'a str,
            sender: &'a PairSenderIdentity,
            now: i64,
        ) -> PairDestinationFuture<'a, Option<CommandReceipt>> {
            Box::pin(async move {
                let mut fake = self.fake.lock().await;
                lookup_pair_command_destination_recorded(
                    &mut *fake,
                    self.owner.as_ref(),
                    sender,
                    Some(&self.local),
                    pair_id,
                    command_id,
                    now,
                )
                .await
                .map_err(business)
            })
        }
    }

    #[tokio::test]
    async fn pair_command_routes_post_get_replay_and_unknown_lookup() {
        use axum::http::Request;
        use tower::ServiceExt;
        let trusted = trusted_initiator_sender();
        let sender_fingerprint = trusted.fingerprint.clone();
        let sender_public_key = trusted.public_key.clone().unwrap();
        let mut seeded = repo();
        seeded.pair.as_mut().unwrap().peer_fingerprint = trusted.fingerprint.clone();
        let local = peer_local();
        assert_ne!(local.fingerprint, trusted.fingerprint);
        let fake = Arc::new(tokio::sync::Mutex::new(seeded));
        let calls = Arc::new(AtomicUsize::new(0));
        let dest: Arc<dyn PairCommandDestination> = Arc::new(FakeDestination {
            fake: fake.clone(),
            owner: Arc::new(CountingOwner {
                calls: calls.clone(),
                outcome: ReceiptOutcome::Confirmed,
            }),
            local,
        });
        let app = pair_command_router(dest);
        let body = serde_json::to_string(
            &crate::pair_field_masking::seal_wire_targeted(
                &registry(),
                &addressed_envelope(&charge_target("account-2")),
                200,
                Some(&charge_target("account-2")),
                &sender_key(),
            )
            .unwrap(),
        )
        .unwrap();
        let post = |body: String| {
            Request::builder()
                .method("POST")
                .uri("/internal/installation-pairs/pair-1/commands")
                .header(INSTALLATION_ID_HEADER, "install-a")
                .header(INSTALLATION_FINGERPRINT_HEADER, sender_fingerprint.clone())
                .header(INSTALLATION_PUBLIC_KEY_HEADER, sender_public_key.clone())
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body))
                .unwrap()
        };
        let response = app.clone().oneshot(post(body.clone())).await.unwrap();
        assert_eq!(response.status(), 200);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let wire: PairCommandReceiptWire = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(wire.outcome, "confirmed");
        assert_eq!(wire.command_id, "cmd-0001");
        let replay = app.clone().oneshot(post(body)).await.unwrap();
        assert_eq!(replay.status(), 200);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let get = |uri: &str| {
            Request::builder()
                .method("GET")
                .uri(uri)
                .header(INSTALLATION_ID_HEADER, "install-a")
                .header(INSTALLATION_FINGERPRINT_HEADER, sender_fingerprint.clone())
                .header(INSTALLATION_PUBLIC_KEY_HEADER, sender_public_key.clone())
                .body(axum::body::Body::empty())
                .unwrap()
        };
        let found = app
            .clone()
            .oneshot(get("/internal/installation-pairs/pair-1/commands/cmd-0001"))
            .await
            .unwrap();
        assert_eq!(found.status(), 200);
        let missing = app
            .clone()
            .oneshot(get(
                "/internal/installation-pairs/pair-1/commands/cmd-missing",
            ))
            .await
            .unwrap();
        assert_eq!(missing.status(), 404);
        let refused = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/internal/installation-pairs/pair-1/commands")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::to_string(
                            &crate::pair_field_masking::seal_wire_targeted(
                                &registry(),
                                &addressed_envelope(&charge_target("account-2")),
                                200,
                                Some(&charge_target("account-2")),
                                &sender_key(),
                            )
                            .unwrap(),
                        )
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refused.status(), 403);
        let stored = fake.lock().await;
        assert_eq!(stored.receipts.len(), 1);
        assert_eq!(stored.intents.len(), 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn pair_command_send_without_registry_evidence_denied_before_wire() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut transport = HttpPairCommandTransport::new(
            BTreeMap::from([("pair-1".to_owned(), base)]),
            Some(source_identity()),
        )
        .with_seal(PairEnvelopeSealant { key: sender_key() });
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "FIELD_SHARING_NOT_REGISTERED");
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_send_denies_stale_unmasked_after_policy_flip() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut sealed =
            sealed_transport_to(base).with_source_registry(masked_registry());
        let error = sealed
            .send(&addressed_envelope(&charge_target("account-2")))
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "FIELD_PUBLICATION_INVALID");
        assert!(requests.lock().unwrap().is_empty());
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut plain = transport_to(base).with_source_registry(masked_registry());
        let error = plain.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "FIELD_PUBLICATION_INVALID");
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_unsealed_send_masks_owner_masked_fields() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut transport = transport_to(base).with_source_registry(masked_registry());
        let mut env = envelope();
        env.fields[0].masked = true;
        env.payload_hash = command_payload_hash(
            &env.pair_id,
            &env.package_id,
            &env.kind,
            &env.purpose,
            &env.fields,
        )
        .unwrap();
        let reply = transport.send(&env).await.unwrap();
        assert!(matches!(reply, TransportReply::Receipt(_)));
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        let wire: PairCommandEnvelopeWire =
            serde_json::from_str(sent[0].rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(wire.fields.len(), 1);
        assert!(wire.fields[0].masked);
        assert_eq!(wire.fields[0].value, 0);
        assert_ne!(wire.payload_hash, env.payload_hash);
        crate::pair_field_masking::verify_masked_envelope(
            &masked_registry(),
            &envelope_from_wire(&wire).unwrap(),
            200,
        )
        .unwrap();
    }

    fn masked_envelope() -> CommandEnvelope {
        let mut env = envelope();
        env.fields[0].masked = true;
        env.payload_hash = command_payload_hash(
            &env.pair_id,
            &env.package_id,
            &env.kind,
            &env.purpose,
            &env.fields,
        )
        .unwrap();
        env
    }

    #[tokio::test]
    async fn pair_command_masked_send_receipt_matches_intent_hash() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let env = masked_envelope();
        let mut plain = transport_to(base.clone()).with_source_registry(masked_registry());
        let reply = plain.send(&env).await.unwrap();
        assert!(matches!(
            reply,
            TransportReply::Receipt(ref receipt)
                if receipt.payload_hash == env.payload_hash
                    && matches!(receipt.outcome, ReceiptOutcome::Confirmed)
        ));
        let sent = requests.lock().unwrap();
        let wire: PairCommandEnvelopeWire =
            serde_json::from_str(sent[0].rsplit('\n').next().unwrap()).unwrap();
        assert_ne!(wire.payload_hash, env.payload_hash);
        drop(sent);
        let mut sealed = sealed_transport_to(base).with_source_registry(masked_registry());
        let reply = sealed.send(&env).await.unwrap();
        assert!(matches!(
            reply,
            TransportReply::Receipt(ref receipt) if receipt.payload_hash == env.payload_hash
        ));
    }

    #[tokio::test]
    async fn pair_command_masked_lookup_receipt_matches_intent_hash() {
        let (base, _requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let env = masked_envelope();
        let mut transport = transport_to(base).with_source_registry(masked_registry());
        assert!(transport.send(&env).await.is_err());
        let found = transport.lookup_receipt("cmd-0001").await.unwrap().unwrap();
        assert_eq!(found.payload_hash, env.payload_hash);
    }

    #[tokio::test]
    async fn pair_command_masked_fresh_lookup_receipt_matches_intent_hash() {
        let (base, _requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let env = masked_envelope();
        let mut sent = transport_to(base.clone()).with_source_registry(masked_registry());
        assert!(sent.send(&env).await.is_err());
        let intent = CommandIntent {
            command_id: env.command_id.clone(),
            pair_id: env.pair_id.clone(),
            company_id: env.company_id.clone(),
            package_id: env.package_id.clone(),
            kind: env.kind.clone(),
            purpose: env.purpose.clone(),
            payload_hash: env.payload_hash.clone(),
            grant_revision: env.grant_revision.clone(),
            prepared_at: env.prepared_at,
            sent_at: Some(200),
            fields: env.fields.clone(),
            target: env.target.clone(),
        };
        let mut fresh = transport_to(base).with_source_registry(masked_registry());
        fresh
            .remember_verified_intent_record(&intent, 300)
            .unwrap();
        let found = fresh.lookup_receipt("cmd-0001").await.unwrap().unwrap();
        assert_eq!(found.payload_hash, env.payload_hash);
    }

    #[tokio::test]
    async fn pair_command_masked_send_keeps_unrelated_receipt_hash() {
        let (base, _requests) = stub_server(StubMode::HashMismatch).await;
        let env = masked_envelope();
        let mut transport = transport_to(base).with_source_registry(masked_registry());
        let reply = transport.send(&env).await.unwrap();
        assert!(matches!(
            reply,
            TransportReply::Receipt(ref receipt) if receipt.payload_hash == "f".repeat(64)
        ));
    }

    #[tokio::test]
    async fn pair_command_route_rejects_stale_signed_wire_under_current_registry() {
        use axum::http::Request;
        use tower::ServiceExt;
        let mut flipped = repo();
        flipped.registry = Some(masked_registry());
        let fake = Arc::new(tokio::sync::Mutex::new(flipped));
        let calls = Arc::new(AtomicUsize::new(0));
        let dest: Arc<dyn PairCommandDestination> = Arc::new(FakeDestination {
            fake: fake.clone(),
            owner: Arc::new(CountingOwner {
                calls: calls.clone(),
                outcome: ReceiptOutcome::Confirmed,
            }),
            local: local(),
        });
        let app = pair_command_router(dest);
        let body = serde_json::to_string(
            &crate::pair_field_masking::seal_envelope(
                &registry(),
                &addressed_envelope(&charge_target("account-2")),
                200,
                &sender_key(),
            )
            .unwrap(),
        )
        .unwrap();
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/internal/installation-pairs/pair-1/commands")
                    .header(INSTALLATION_ID_HEADER, "install-a")
                    .header(INSTALLATION_FINGERPRINT_HEADER, "c".repeat(64))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 422);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("FIELD_PUBLICATION_INVALID"), "{text}");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let stored = fake.lock().await;
        assert!(stored.receipts.is_empty());
        assert!(stored.intents.is_empty());
    }

    fn wildcard_key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn wildcard_registry() -> PublicationRegistry {
        let mut reg = masked_registry();
        reg.fields[0].key = wildcard_key("room_charge.items[].amount");
        reg
    }

    fn wildcard_envelope(field_id: &str, value: i64, masked: bool) -> CommandEnvelope {
        let mut env = envelope();
        env.fields = vec![ProjectedField {
            key: wildcard_key(field_id),
            value,
            masked,
        }];
        env.payload_hash = command_payload_hash(
            &env.pair_id,
            &env.package_id,
            &env.kind,
            &env.purpose,
            &env.fields,
        )
        .unwrap();
        env
    }

    #[tokio::test]
    async fn wildcard_masked_concrete_destination_confirmed() {
        let mut fake = repo();
        fake.registry = Some(wildcard_registry());
        let mut pol = policy();
        pol.field_id = "room_charge.items[0].amount".to_owned();
        pol.sharing = SharingDisposition::ShareableMasked;
        fake.policies = vec![pol];
        let mut acc = access();
        acc.key = wildcard_key("room_charge.items[0].amount");
        fake.access = vec![acc];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let env = wildcard_envelope("room_charge.items[0].amount", 0, true);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn wildcard_masked_pattern_policy_destination_confirmed() {
        let mut fake = repo();
        fake.registry = Some(wildcard_registry());
        let mut pol = policy();
        pol.field_id = "room_charge.items[].amount".to_owned();
        pol.sharing = SharingDisposition::ShareableMasked;
        fake.policies = vec![pol];
        let mut acc = access();
        acc.key = wildcard_key("room_charge.items[].amount");
        fake.access = vec![acc];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let env = wildcard_envelope("room_charge.items[0].amount", 0, true);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn wildcard_masked_pattern_policy_concrete_tombstone_denied() {
        let mut fake = repo();
        fake.registry = Some(wildcard_registry());
        let mut pol = policy();
        pol.field_id = "room_charge.items[].amount".to_owned();
        pol.sharing = SharingDisposition::ShareableMasked;
        fake.policies = vec![pol];
        let mut acc = access();
        acc.key = wildcard_key("room_charge.items[].amount");
        fake.access = vec![acc];
        let mut concrete = policy();
        concrete.field_id = "room_charge.items[0].amount".to_owned();
        concrete.sharing = SharingDisposition::ShareableMasked;
        fake.tombstones = vec![
            FieldRevocationTombstone::for_field(
                &concrete,
                "person-peer",
                "revoked-for-replay-test",
                300,
                CentralCopyRetention::RevokeCentralCopy,
                false,
            )
            .unwrap(),
        ];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let env = wildcard_envelope("room_charge.items[0].amount", 0, true);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn destination_denies_wildcard_payload_and_unmasked_masked_fields() {
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut fake = repo();
        fake.registry = Some(wildcard_registry());
        let env = wildcard_envelope("room_charge.items[].amount", 0, true);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some("FIELD_SHARING_NOT_REGISTERED")
        );
        let mut fake = repo();
        fake.registry = Some(masked_registry());
        let env = wildcard_envelope("room_charge.amount", 1500, false);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some(field_publication_invalid().code)
        );
        let mut fake = repo();
        fake.registry = Some(masked_registry());
        let env = wildcard_envelope("room_charge.amount", 1500, true);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &env,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            receipt.reason.as_deref(),
            Some(field_publication_invalid().code)
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[derive(Clone, Copy, PartialEq)]
    enum StubMode {
        Confirm,
        ConfirmAfterLookupMiss,
        HashMismatch,
        NotFound,
        Drop,
        DropFirst,
        MalformedBody,
        InvalidReceipt,
        InvalidLookupReceipt,
        LostReplyConfirmLookup,
    }

    fn receipt_wire_for(body: &str, hash: &str) -> PairCommandReceiptWire {
        let sent: PairCommandEnvelopeWire = serde_json::from_str(body).unwrap();
        PairCommandReceiptWire {
            command_id: sent.command_id,
            pair_id: sent.pair_id,
            package_id: sent.package_id,
            kind: sent.kind,
            payload_hash: hash.to_owned(),
            outcome: "confirmed".to_owned(),
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    async fn read_request(socket: &mut tokio::net::TcpStream) -> (String, String) {
        let mut buf = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            let read = socket.read(&mut chunk).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..read]);
            if let Some(pos) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                let len = head
                    .lines()
                    .filter_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                    })
                    .next()
                    .unwrap_or(0);
                if buf.len() >= pos + 4 + len {
                    return (
                        head,
                        String::from_utf8_lossy(&buf[pos + 4..pos + 4 + len]).to_string(),
                    );
                }
            }
        }
        (String::from_utf8_lossy(&buf).to_string(), String::new())
    }

    async fn stub_server(mode: StubMode) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests: Arc<std::sync::Mutex<Vec<String>>> =
            Arc::new(std::sync::Mutex::new(Vec::new()));
        let stored: Arc<std::sync::Mutex<Option<String>>> =
            Arc::new(std::sync::Mutex::new(None));
        let posts = Arc::new(AtomicUsize::new(0));
        let captured = requests.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let captured = captured.clone();
                let stored = stored.clone();
                let posts = posts.clone();
                tokio::spawn(async move {
                    let (head, body) = read_request(&mut socket).await;
                    captured.lock().unwrap().push(format!("{head}\n{body}"));
                    if mode == StubMode::LostReplyConfirmLookup {
                        if head.starts_with("POST ") {
                            *stored.lock().unwrap() = Some(body.clone());
                            return;
                        }
                        if head.starts_with("GET ") {
                            let held = stored.lock().unwrap().clone();
                            let (code, payload) = match held {
                                Some(saved_body) => {
                                    let sent: PairCommandEnvelopeWire =
                                        serde_json::from_str(&saved_body).unwrap();
                                    (
                                        200,
                                        serde_json::to_string(&receipt_wire_for(
                                            &saved_body,
                                            &sent.payload_hash.clone(),
                                        ))
                                        .unwrap(),
                                    )
                                }
                                None => (
                                    404,
                                    "{\"error\":{\"code\":\"PAIR_COMMAND_NOT_FOUND\"}}".to_owned(),
                                ),
                            };
                            let reason = if code == 200 { "OK" } else { "Not Found" };
                            let response = format!(
                                "HTTP/1.1 {code} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                                payload.len()
                            );
                            let _ = socket.write_all(response.as_bytes()).await;
                            return;
                        }
                    }
                    if mode == StubMode::Drop {
                        return;
                    }
                    if mode == StubMode::DropFirst
                        && head.starts_with("POST ")
                        && posts.fetch_add(1, Ordering::SeqCst) == 0
                    {
                        return;
                    }
                    let (code, payload) = match mode {
                        StubMode::MalformedBody => (200, "not-a-receipt".to_owned()),
                        StubMode::InvalidReceipt => (
                            200,
                            serde_json::to_string(&receipt_wire_for(&body, "bad")).unwrap(),
                        ),
                        StubMode::InvalidLookupReceipt => (
                            200,
                            serde_json::to_string(&PairCommandReceiptWire {
                                command_id: "cmd-0001".to_owned(),
                                pair_id: "pair-1".to_owned(),
                                package_id: "pos".to_owned(),
                                kind: "charge_to_room".to_owned(),
                                payload_hash: envelope().payload_hash,
                                outcome: "denied".to_owned(),
                                reason: None,
                                recorded_at: 0,
                                checked_at: 0,
                            })
                            .unwrap(),
                        ),
                        StubMode::ConfirmAfterLookupMiss if head.starts_with("GET ") => (
                            404,
                            "{\"error\":{\"code\":\"PAIR_COMMAND_NOT_FOUND\"}}".to_owned(),
                        ),
                        StubMode::ConfirmAfterLookupMiss
                        | StubMode::Confirm
                        | StubMode::DropFirst => {
                            let sent: PairCommandEnvelopeWire =
                                serde_json::from_str(&body).unwrap();
                            (
                                200,
                                serde_json::to_string(&receipt_wire_for(
                                    &body,
                                    &sent.payload_hash.clone(),
                                ))
                                .unwrap(),
                            )
                        }
                        StubMode::HashMismatch => (
                            200,
                            serde_json::to_string(&receipt_wire_for(&body, &"f".repeat(64)))
                                .unwrap(),
                        ),
                        StubMode::NotFound => (
                            404,
                            "{\"error\":{\"code\":\"PAIR_COMMAND_NOT_FOUND\"}}".to_owned(),
                        ),
                        StubMode::Drop | StubMode::LostReplyConfirmLookup => unreachable!(),
                    };
                    let reason = if code == 200 { "OK" } else { "Not Found" };
                    let response = format!(
                        "HTTP/1.1 {code} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = socket.write_all(response.as_bytes()).await;
                });
            }
        });
        (format!("http://127.0.0.1:{port}"), requests)
    }

    fn source_identity() -> PairInstallationIdentity {
        PairInstallationIdentity {
            installation_id: "install-a".to_owned(),
            fingerprint: "c".repeat(64),
            public_key: "d".repeat(64),
        }
    }

    fn transport_to(base: String) -> HttpPairCommandTransport {
        HttpPairCommandTransport::new(
            BTreeMap::from([("pair-1".to_owned(), base)]),
            Some(source_identity()),
        )
        .with_source_registry(registry())
    }

    #[tokio::test]
    async fn pair_command_transport_send_confirms_through_prepare() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(200));
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("/internal/installation-pairs/pair-1/commands"));
        assert!(sent[0].contains("install-a"));
        assert!(sent[0].contains(&"c".repeat(64)));
    }

    #[tokio::test]
    async fn pair_command_transport_lookup_not_found_is_none() {
        let (base, _requests) = stub_server(StubMode::NotFound).await;
        let mut transport = transport_to(base);
        transport
            .known
            .insert("cmd-missing".to_owned(), "pair-1".to_owned());
        let found = transport.lookup_receipt("cmd-missing").await.unwrap();
        assert!(found.is_none());
    }

    #[tokio::test]
    async fn pair_command_transport_lookup_without_known_scope_skips_peers() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let mut transport = transport_to(base);
        let found = transport.lookup_receipt("cmd-missing").await.unwrap();
        assert!(found.is_none());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_lookup_scoped_to_known_pair_ignores_other_peers() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut transport = HttpPairCommandTransport::new_pinned(
            BTreeMap::from([
                (
                    "pair-1".to_owned(),
                    PairPeerDestination::new(base),
                ),
                (
                    "pair-2".to_owned(),
                    PairPeerDestination::new(format!("http://127.0.0.1:{closed_port}")),
                ),
            ]),
            Some(source_identity()),
        );
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let found = transport.lookup_receipt("cmd-0001").await.unwrap();
        assert!(found.is_none());
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert!(
            requests.lock().unwrap()[0]
                .contains("/internal/installation-pairs/pair-1/commands/cmd-0001")
        );
        let found = transport.lookup_receipt("cmd-other").await.unwrap();
        assert!(found.is_none());
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn pair_command_lookup_malformed_denied_receipt_is_unavailable() {
        let (base, requests) = stub_server(StubMode::InvalidLookupReceipt).await;
        let mut transport = transport_to(base);
        transport
            .known
            .insert("cmd-0001".to_owned(), "pair-1".to_owned());
        let error = transport.lookup_receipt("cmd-0001").await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_TRANSPORT_UNAVAILABLE");
        assert_eq!(
            transport.known.get("cmd-0001").map(String::as_str),
            Some("pair-1")
        );
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("GET "));
    }

    #[tokio::test]
    async fn pair_command_lost_reply_stays_awaiting_outcome() {
        let (base, _requests) = stub_server(StubMode::Drop).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn pair_command_hash_mismatch_receipt_conflicted_unsaved() {
        let (base, _requests) = stub_server(StubMode::HashMismatch).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_malformed_success_is_unknown_outcome() {
        let (base, _requests) = stub_server(StubMode::MalformedBody).await;
        let mut transport = transport_to(base);
        let reply = transport.send(&envelope()).await.unwrap();
        assert!(matches!(reply, TransportReply::Unknown));
        assert_eq!(
            transport.known.get("cmd-0001").map(String::as_str),
            Some("pair-1")
        );

        let (base, _requests) = stub_server(StubMode::InvalidReceipt).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_offline_retry_preserves_command_identity() {
        let (base, requests) = stub_server(StubMode::DropFirst).await;
        let mut transport = transport_to(base);
        assert!(transport.send(&envelope()).await.is_err());
        let reply = transport.send(&envelope()).await.unwrap();
        let receipt = match reply {
            TransportReply::Receipt(receipt) => receipt,
            TransportReply::Unknown => panic!("offline retry must confirm on second send"),
        };
        assert_eq!(receipt.command_id, "cmd-0001");
        assert_eq!(receipt.pair_id.as_str(), "pair-1");
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 2);
        let bodies: Vec<PairCommandEnvelopeWire> = sent
            .iter()
            .map(|request| serde_json::from_str(request.rsplit('\n').next().unwrap()).unwrap())
            .collect();
        assert_eq!(bodies[0].command_id, "cmd-0001");
        assert_eq!(bodies[1].command_id, bodies[0].command_id);
        assert_eq!(bodies[1].payload_hash, bodies[0].payload_hash);
        assert_eq!(bodies[1].pair_id, bodies[0].pair_id);
    }

    #[tokio::test]
    async fn pair_command_send_rejects_command_id_bound_to_other_pair() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let mut transport = transport_to(base);
        transport
            .known
            .insert("cmd-0001".to_owned(), "pair-2".to_owned());
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_COMMAND_INVALID");
        assert!(requests.lock().unwrap().is_empty());
        assert_eq!(
            transport.known.get("cmd-0001").map(String::as_str),
            Some("pair-2")
        );
    }

    #[tokio::test]
    async fn pair_command_absent_peer_config_fails_closed() {
        let mut fake = repo();
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), Some(source_identity()));
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_nonloopback_http_peer_rejected() {
        let mut transport = transport_to("http://example.com:9999".to_owned());
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_CONFIG_INVALID");
    }

    #[tokio::test]
    async fn pair_command_https_without_pin_fails_closed() {
        let mut transport = transport_to("https://peer.example:8443".to_owned());
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_CONFIG_INVALID");
    }

    #[test]
    fn pair_peer_url_rejects_credentials_query_fragment_and_unspecified() {
        for base in [
            "https://user:secret@peer.example",
            "https://peer.example?next=/admin",
            "https://peer.example#fragment",
            "http://127.0.0.1./",
            "http://localhost./",
            "https://0.0.0.0",
        ] {
            assert!(peer_url(base, "pair-1", None).is_err(), "{base}");
        }
    }

    #[test]
    fn pair_peer_url_builds_from_parsed_base() {
        assert_eq!(
            peer_url("https://peer.example/base/", "pair-1", None).unwrap(),
            "https://peer.example/base/internal/installation-pairs/pair-1"
        );
        assert_eq!(
            peer_url("http://[0:0:0:0:0:0:0:1]:9999", "pair-1", Some("cmd-1")).unwrap(),
            "http://[::1]:9999/internal/installation-pairs/pair-1/commands/cmd-1"
        );
    }

    #[test]
    fn pair_tls_pin_requires_exact_sha256_hex() {
        let der = b"peer-certificate-der";
        let pin = sha256_hex(der);
        assert!(pin_matches(&pin, der));
        assert!(!pin_matches(&"a".repeat(64), der));
        assert!(!pin_matches(&pin.to_ascii_uppercase(), der));
        assert!(pinned_tls_config(&pin).is_ok());
        assert!(pinned_tls_config("not-hex").is_err());
    }

    #[tokio::test]
    async fn pair_command_destination_inconsistent_public_key_denied_before_owner() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut forged = sender();
        forged.public_key = Some("d".repeat(64));
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &forged,
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_destination_consistent_public_key_confirms() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let secret = [7u8; 32];
        let public_key = sha256_hex(&secret);
        let mut bound = sender();
        bound.fingerprint = sha256_hex(&unhex(&public_key).unwrap());
        bound.public_key = Some(public_key);
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &bound,
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn pair_peer_destination_try_new_enforces_endpoint_and_trust() {
        let pin = "a".repeat(64);
        let pinned =
            PairPeerDestination::try_new("https://peer.example:8443", Some(pin.clone())).unwrap();
        assert_eq!(pinned.base_url, "https://peer.example:8443/");
        assert_eq!(pinned.tls_fingerprint.as_deref(), Some(pin.as_str()));
        assert!(PairPeerDestination::try_new("http://127.0.0.1:9999", None).is_ok());
        assert!(PairPeerDestination::try_new("https://peer.example", None).is_err());
        assert!(
            PairPeerDestination::try_new("https://peer.example", Some("A".repeat(64))).is_err()
        );
        assert!(
            PairPeerDestination::try_new("https://peer.example", Some("xyz".to_owned())).is_err()
        );
        assert!(PairPeerDestination::try_new("http://127.0.0.1:9999", Some(pin.clone())).is_err());
        assert!(PairPeerDestination::try_new("http://example.com:9999", None).is_err());
        for base in [
            "https://user@peer.example",
            "https://peer.example?next=/admin",
            "https://peer.example#fragment",
            "https://0.0.0.0",
            "http://localhost./",
            "",
        ] {
            assert!(
                PairPeerDestination::try_new(base, Some(pin.clone())).is_err(),
                "{base}"
            );
        }
    }

    #[test]
    fn pair_peer_destinations_from_json_validates_mapping() {
        let pin = "b".repeat(64);
        let raw = format!(
            r#"[{{"pair_id":"pair-1","base_url":"https://peer.example:8443","tls_fingerprint":"{pin}"}},{{"pair_id":"pair-2","base_url":"http://127.0.0.1:9999"}}]"#
        );
        let peers = pair_peer_destinations_from_json(&raw).unwrap();
        assert_eq!(peers.len(), 2);
        assert_eq!(
            peers["pair-1"].tls_fingerprint.as_deref(),
            Some(pin.as_str())
        );
        assert_eq!(peers["pair-1"].base_url, "https://peer.example:8443/");
        assert!(pair_peer_destinations_from_json("[]").unwrap().is_empty());
        for raw in [
            "".to_owned(),
            "  ".to_owned(),
            "not-json".to_owned(),
            r#"[{"pair_id":"pair-1","base_url":"https://peer.example"}]"#.to_owned(),
            r#"[{"pair_id":"pair-1","base_url":"https://peer.example","tls_fingerprint":"zz"}]"#
                .to_owned(),
            format!(
                r#"[{{"pair_id":"pair-1","base_url":"https://peer.example","tls_fingerprint":"{pin}"}},{{"pair_id":"pair-1","base_url":"https://peer.example","tls_fingerprint":"{pin}"}}]"#
            ),
            format!(
                r#"[{{"pair_id":"pair-1","base_url":"https://peer.example:8443","tls_fingerprint":"{pin}"}},{{"pair_id":"pair-2","base_url":"https://peer.example:8443","tls_fingerprint":"{pin}"}}]"#
            ),
            format!(
                r#"[{{"pair_id":"","base_url":"https://peer.example","tls_fingerprint":"{pin}"}}]"#
            ),
            format!(
                r#"[{{"pair_id":"pair-1","base_url":"https://peer.example","tls_fingerprint":"{pin}","extra":true}}]"#
            ),
            r#"[{"pair_id":"pair-1","base_url":"http://example.com"}]"#.to_owned(),
            r#"[{"pair_id":"pair-1","base_url":"http://127.0.0.1:9999","tls_fingerprint":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]"#
                .to_owned(),
        ] {
            assert!(pair_peer_destinations_from_json(&raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn pair_peer_transport_validated_rejects_unpinned_https_eagerly() {
        let peers = BTreeMap::from([(
            "pair-1".to_owned(),
            PairPeerDestination::new("https://peer.example".to_owned()),
        )]);
        assert!(HttpPairCommandTransport::validated(peers, None).is_err());
        let peers = BTreeMap::from([(
            "pair-1".to_owned(),
            PairPeerDestination::pinned("https://peer.example".to_owned(), "a".repeat(64)),
        )]);
        assert!(HttpPairCommandTransport::validated(peers, None).is_ok());
        let peers = BTreeMap::from([(
            "".to_owned(),
            PairPeerDestination::pinned("https://peer.example".to_owned(), "a".repeat(64)),
        )]);
        assert!(HttpPairCommandTransport::validated(peers, None).is_err());
        let shared = PairPeerDestination::pinned("https://peer.example".to_owned(), "a".repeat(64));
        let peers = BTreeMap::from([
            ("pair-1".to_owned(), shared.clone()),
            ("pair-2".to_owned(), shared),
        ]);
        assert!(HttpPairCommandTransport::validated(peers, None).is_err());
        let mut peers = BTreeMap::new();
        for index in 0..=REPLAY_POLL_MAX_PAIRS {
            peers.insert(
                format!("pair-{index}"),
                PairPeerDestination::pinned(format!("https://peer{index}.example"), "a".repeat(64)),
            );
        }
        assert!(HttpPairCommandTransport::validated(peers, None).is_err());
    }

    #[test]
    fn pair_peer_transport_validated_rejects_canonical_duplicate_bindings() {
        let pin = "a".repeat(64);
        for (left, right) in [
            ("https://peer.example", "https://peer.example/"),
            ("https://peer.example", "https://peer.example:443"),
            ("https://peer.example:443/", "https://PEER.example"),
            ("https://peer.example/api", "https://peer.example/api/"),
        ] {
            let peers = BTreeMap::from([
                (
                    "pair-1".to_owned(),
                    PairPeerDestination::pinned(left.to_owned(), pin.clone()),
                ),
                (
                    "pair-2".to_owned(),
                    PairPeerDestination::pinned(right.to_owned(), pin.clone()),
                ),
            ]);
            assert!(
                HttpPairCommandTransport::validated(peers, None).is_err(),
                "{left} vs {right}"
            );
        }
        let raw = r#"[{"pair_id":"pair-1","base_url":"https://peer.example:443","tls_fingerprint":"{pin}"},{"pair_id":"pair-2","base_url":"https://peer.example","tls_fingerprint":"{pin}"}]"#
            .replace("{pin}", &pin);
        assert!(pair_peer_destinations_from_json(&raw).is_err());
        let peers = BTreeMap::from([
            (
                "pair-1".to_owned(),
                PairPeerDestination::pinned(
                    "https://peer.example/api".to_owned(),
                    pin.clone(),
                ),
            ),
            (
                "pair-2".to_owned(),
                PairPeerDestination::pinned(
                    "https://peer.example/other".to_owned(),
                    pin,
                ),
            ),
        ]);
        assert!(HttpPairCommandTransport::validated(peers, None).is_ok());
    }

    #[tokio::test]
    async fn pair_command_send_rejects_duplicate_peer_bindings_before_request() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let peer = PairPeerDestination::new(base);
        let peers = BTreeMap::from([
            ("pair-1".to_owned(), peer.clone()),
            ("pair-2".to_owned(), peer),
        ]);
        let mut transport =
            HttpPairCommandTransport::new_pinned(peers, Some(source_identity()));
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_CONFIG_INVALID");
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_lookup_rejects_duplicate_peer_bindings_before_request() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let peer = PairPeerDestination::new(base);
        let peers = BTreeMap::from([
            ("pair-1".to_owned(), peer.clone()),
            ("pair-2".to_owned(), peer),
        ]);
        let mut transport =
            HttpPairCommandTransport::new_pinned(peers, Some(source_identity()));
        transport
            .known
            .insert("cmd-0001".to_owned(), "pair-1".to_owned());
        let error = transport.lookup_receipt("cmd-0001").await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_CONFIG_INVALID");
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_failed_send_still_scopes_receipt_lookup() {
        let (base, _requests) = stub_server(StubMode::Drop).await;
        let mut transport = transport_to(base);
        assert!(transport.send(&envelope()).await.is_err());
        assert_eq!(
            transport.known.get("cmd-0001").map(String::as_str),
            Some("pair-1")
        );
    }

    #[tokio::test]
    async fn pair_command_lost_reply_fresh_seeded_verify_confirms_without_resend() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut transport = transport_to(base.clone());
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, Some(200));
        assert_eq!(requests.lock().unwrap().len(), 1);

        let mut fresh = transport_to(base.clone());
        let held = verify_pair_command(&mut fake, &mut fresh, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(held.status, CommandStatus::AwaitingOutcome);
        assert!(fake.receipts.is_empty());
        assert_eq!(requests.lock().unwrap().len(), 1);

        fresh
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let verified = verify_pair_command(&mut fake, &mut fresh, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(
            verified.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].checked_at, 400);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(
            fresh.known.get("cmd-0001").map(String::as_str),
            Some("pair-1")
        );

        let mut restarted = transport_to(base);
        let again = verify_pair_command(&mut fake, &mut restarted, "cmd-0001", 500)
            .await
            .unwrap();
        assert_eq!(again.status, CommandStatus::Confirmed);
        assert_eq!(fake.receipts.len(), 1);

        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("POST "));
        assert!(seen[0].contains("/internal/installation-pairs/pair-1/commands"));
        assert!(seen[1].contains("GET "));
        assert!(seen[1].contains("/internal/installation-pairs/pair-1/commands/cmd-0001"));
    }

    #[tokio::test]
    async fn pair_replay_after_lost_reply_looks_up_before_resend() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut transport = transport_to(base.clone());
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(fake.intents[0].kind, CHARGE_TO_ROOM_KIND);
        assert_eq!(fake.intents[0].sent_at, Some(200));
        assert_eq!(requests.lock().unwrap().len(), 1);

        let mut fresh = transport_to(base);
        assert!(fresh.known.is_empty());
        fresh
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut fresh,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let replayed = &report.outcomes[0];
        assert_eq!(replayed.command_id, "cmd-0001");
        assert_eq!(replayed.status, CommandStatus::Confirmed);
        assert!(!replayed.resent);
        assert_eq!(
            replayed.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(200));
        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("POST /internal/installation-pairs/pair-1/commands"));
        assert!(seen[1].contains("GET "));
        assert!(seen[1].contains("/internal/installation-pairs/pair-1/commands/cmd-0001"));
    }

    #[tokio::test]
    async fn pair_command_verify_revoked_persists_receipt_and_reports_held() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut transport = transport_to(base.clone());
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(fake.receipts.is_empty());

        fake.tombstones = vec![revoked_tombstone()];
        let mut fresh = transport_to(base.clone());
        seed_lookup(&mut fake, &mut fresh, "pair-1", "cmd-0001")
            .await
            .unwrap();
        let verified = verify_pair_command(&mut fake, &mut fresh, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(
            verified.held.as_deref(),
            Some("FIELD_SHARING_REVOKED")
        );
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].checked_at, 400);
        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("POST "));
        assert!(seen[1].contains("GET "));
    }

    #[tokio::test]
    async fn pair_command_verify_seed_rejects_cross_pair_intent_without_peer_call() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        let mut transport = transport_to(base);
        let error = seed_lookup(&mut fake, &mut transport, "pair-2", "cmd-0001")
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.known.is_empty());
        assert!(requests.lock().unwrap().is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_verify_seed_rejects_cross_pair_receipt_without_peer_call() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        fake.receipts = vec![CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-2").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: envelope().payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }];
        let mut transport = transport_to(base);
        let error = seed_lookup(&mut fake, &mut transport, "pair-1", "cmd-0001")
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_PAIR_NOT_FOUND");
        assert!(transport.known.is_empty());
        assert!(requests.lock().unwrap().is_empty());
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_verify_seed_confirms_owned_pair_by_get_only() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut transport = transport_to(base.clone());
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(requests.lock().unwrap().len(), 1);
        let mut fresh = transport_to(base);
        let seeded = seed_lookup(&mut fake, &mut fresh, "pair-1", "cmd-0001")
            .await
            .unwrap();
        assert!(seeded.is_some());
        assert_eq!(
            fresh.known.get("cmd-0001").map(String::as_str),
            Some("pair-1")
        );
        let verified = verify_pair_command(&mut fake, &mut fresh, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(fake.receipts.len(), 1);
        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("GET "));
        assert!(seen[1].contains("/internal/installation-pairs/pair-1/commands/cmd-0001"));
    }

    #[tokio::test]
    async fn pair_command_verify_seed_unknown_command_seeds_nothing() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let mut fake = repo();
        let mut transport = transport_to(base);
        let seeded = seed_lookup(&mut fake, &mut transport, "pair-1", "cmd-missing")
            .await
            .unwrap();
        assert!(seeded.is_none());
        assert!(transport.known.is_empty());
        assert!(requests.lock().unwrap().is_empty());
        let error = verify_pair_command(&mut fake, &mut transport, "cmd-missing", 300)
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_COMMAND_NOT_FOUND");
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_verify_split_fresh_transport_confirms_by_get_only() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut transport = transport_to(base.clone());
        let outcome = prepare_and_send_pair_command(&mut fake, &mut transport, &input(), 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(requests.lock().unwrap().len(), 1);

        let mut fresh = transport_to(base);
        let prepared =
            match prepare_verify_scoped(&mut fake, "pair-1", "cmd-0001", 400)
                .await
                .unwrap()
            {
                PairVerifyPrepare::Ready(prepared) => prepared,
                PairVerifyPrepare::Done(_) => panic!("stored receipt must not short-circuit"),
            };
        assert!(fresh.known.is_empty());
        fresh
            .known
            .insert(prepared.intent.command_id.clone(), "pair-1".to_owned());
        let lookup = lookup_prepared_pair_verify(&mut fresh, &prepared).await;
        let verified =
            finalize_verify_pair_command(&mut fake, prepared, lookup, 400)
                .await
                .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(
            verified.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].checked_at, 400);
        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("POST "));
        assert!(seen[1].contains("GET "));
        assert!(seen[1].contains("/internal/installation-pairs/pair-1/commands/cmd-0001"));
    }

    #[tokio::test]
    async fn pair_verify_split_rejects_cross_pair_before_peer_call() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        let error = prepare_verify_scoped(&mut fake, "pair-2", "cmd-0001", 400)
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_PAIR_NOT_FOUND");
        assert!(requests.lock().unwrap().is_empty());
        assert!(fake.receipts.is_empty());

        fake.receipts = vec![CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-2").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: envelope().payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }];
        let error = prepare_verify_scoped(&mut fake, "pair-1", "cmd-0001", 400)
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "INSTALLATION_PAIR_NOT_FOUND");
        assert!(requests.lock().unwrap().is_empty());
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_verify_stored_receipt_short_circuits_invalid_peer_map() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        fake.receipts = vec![CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: envelope().payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }];
        let peer = PairPeerDestination::new(base);
        let peers = BTreeMap::from([
            ("pair-1".to_owned(), peer.clone()),
            ("pair-2".to_owned(), peer),
        ]);
        let mut transport =
            HttpPairCommandTransport::new_pinned(peers, Some(source_identity()));
        seed_lookup(&mut fake, &mut transport, "pair-1", "cmd-0001")
            .await
            .unwrap();
        let verified = verify_pair_command(&mut fake, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Confirmed);
        assert_eq!(fake.receipts.len(), 1);
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_verify_invalid_peer_map_without_receipt_stays_awaiting() {
        let (base, requests) = stub_server(StubMode::NotFound).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        let peer = PairPeerDestination::new(base);
        let peers = BTreeMap::from([
            ("pair-1".to_owned(), peer.clone()),
            ("pair-2".to_owned(), peer),
        ]);
        let mut transport =
            HttpPairCommandTransport::new_pinned(peers, Some(source_identity()));
        seed_lookup(&mut fake, &mut transport, "pair-1", "cmd-0001")
            .await
            .unwrap();
        let verified = verify_pair_command(&mut fake, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::AwaitingOutcome);
        assert!(verified.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_command_destination_rejects_cross_pair_envelope_before_owner() {
        let mut fake = repo();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let mut foreign = envelope();
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        foreign.payload_hash = command_payload_hash(
            &foreign.pair_id,
            &foreign.package_id,
            &foreign.kind,
            &foreign.purpose,
            &foreign.fields,
        )
        .unwrap();
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &foreign,
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_COMMAND_INVALID");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert!(fake.receipts.is_empty());
    }

    #[tokio::test]
    async fn pair_command_destination_lookup_hides_cross_pair_receipt() {
        let mut fake = repo();
        fake.receipts = vec![CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-2").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: envelope().payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }];
        let hidden = lookup_pair_command_destination(
            &mut fake,
            &sender(),
            Some(&local()),
            "pair-1",
            "cmd-0001",
        )
        .await
        .unwrap();
        assert!(hidden.is_none());
        let found = lookup_pair_command_destination(
            &mut fake,
            &sender(),
            Some(&local()),
            "pair-2",
            "cmd-0001",
        )
        .await
        .unwrap();
        assert_eq!(found.unwrap().pair_id.as_str(), "pair-2");
    }

    #[tokio::test]
    async fn pair_command_send_refuses_unconfigured_peer_distinctly() {
        let mut transport = HttpPairCommandTransport::new(BTreeMap::new(), Some(source_identity()));
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_NOT_CONFIGURED");
    }

    #[tokio::test]
    async fn pair_command_send_refuses_http_pin_before_request() {
        let (base, requests) = stub_server(StubMode::Confirm).await;
        let peers = BTreeMap::from([(
            "pair-1".to_owned(),
            PairPeerDestination::pinned(base, "a".repeat(64)),
        )]);
        let mut transport = HttpPairCommandTransport::new_pinned(peers, Some(source_identity()));
        let error = transport.send(&envelope()).await.unwrap_err();
        assert_eq!(error_code(&error), "PAIR_PEER_CONFIG_INVALID");
        assert!(requests.lock().unwrap().is_empty());
    }

    fn queued_intent(command_id: &str, prepared_at: i64) -> CommandIntent {
        let source = envelope();
        CommandIntent {
            command_id: command_id.to_owned(),
            pair_id: source.pair_id,
            company_id: source.company_id,
            package_id: source.package_id,
            kind: source.kind,
            purpose: source.purpose,
            payload_hash: source.payload_hash,
            grant_revision: source.grant_revision,
            prepared_at,
            sent_at: None,
            fields: source.fields,
            target: source.target,
        }
    }

    fn revoked_tombstone() -> FieldRevocationTombstone {
        FieldRevocationTombstone::for_field(
            &policy(),
            "person-peer",
            "revoked-for-replay-test",
            300,
            CentralCopyRetention::RevokeCentralCopy,
            false,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn pair_replay_resends_queued_intent_and_confirms() {
        let (base, requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let mut transport = transport_to(base);
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.command_id, "cmd-0001");
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held, None);
        assert!(outcome.resent);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(300));
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert!(sent[0].contains("GET "));
        assert!(sent[0].contains("/internal/installation-pairs/pair-1/commands/cmd-0001"));
        assert!(sent[1].contains("POST /internal/installation-pairs/pair-1/commands"));
    }

    #[tokio::test]
    async fn pair_replay_drain_unseeded_transport_holds_without_second_send() {
        let (base, requests) = stub_server(StubMode::LostReplyConfirmLookup).await;
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.sent_at = Some(200);
        fake.intents = vec![intent];
        let mut transport = transport_to(base);
        assert!(transport.known.is_empty());
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.command_id, "cmd-0001");
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(
            outcome.held.as_deref(),
            Some("PAIR_TRANSPORT_UNAVAILABLE")
        );
        assert!(!outcome.resent);
        assert!(outcome.receipt.is_none());
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, Some(200));
        assert!(requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn pair_replay_split_marks_sent_before_wire_and_confirms() {
        let (base, requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        let queued = queued_intent("cmd-0001", 200);
        fake.intents = vec![queued.clone()];
        let mut transport = HttpPairCommandTransport::new(
            BTreeMap::from([("pair-1".to_owned(), base)]),
            Some(source_identity()),
        );
        let prepared = match prepare_replay_lookup(&mut fake, "pair-1", "cmd-0001", 300)
            .await
            .unwrap()
        {
            PairReplayPrepare::Lookup(prepared) => prepared,
            PairReplayPrepare::Done(_) => panic!("queued intent must need lookup"),
        };
        transport
            .known
            .insert(prepared.intent.command_id.clone(), "pair-1".to_owned());
        let lookup = lookup_prepared_replay(&mut transport, &prepared).await;
        let prepared_send =
            match finalize_replay_lookup(&mut fake, prepared, lookup, 300)
                .await
                .unwrap()
            {
                PairReplayAfterLookup::Send(prepared_send) => prepared_send,
                PairReplayAfterLookup::Done(_) => panic!("lookup miss must prepare send"),
            };
        assert_eq!(fake.intents[0].sent_at, Some(300));
        assert!(requests
            .lock()
            .unwrap()
            .iter()
            .all(|request| request.contains("GET ")));
        transport = transport.with_source_registry(prepared_send.registry.clone());
        let reply = send_prepared_replay(&mut transport, &prepared_send).await;
        let mut outcome = finalize_replay_send(&mut fake, prepared_send, reply)
            .await
            .unwrap();
        persist_durable_replay_receipt(&mut fake, &queued, &mut outcome, 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.held, None);
        assert!(outcome.resent);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.intents[0].sent_at, Some(300));
        let seen = requests.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].contains("GET "));
        assert!(seen[1].contains("POST /internal/installation-pairs/pair-1/commands"));
    }

    #[tokio::test]
    async fn pair_replay_revoked_intent_held_without_send() {
        let (base, requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        fake.tombstones = vec![revoked_tombstone()];
        let mut transport = transport_to(base);
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert!(!outcome.resent);
        assert_eq!(outcome.status, CommandStatus::NotYetSent);
        assert!(fake.receipts.is_empty());
        let sent = requests.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("GET "));
        assert!(!sent[0].contains("POST "));
    }

    #[tokio::test]
    async fn pair_replay_per_command_error_holds_one_and_continues() {
        let (base, _requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
        ];
        fake.fail_next_tombstone_load = true;
        let mut transport = transport_to(base);
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 2);
        assert_eq!(report.outcomes[0].command_id, "cmd-0001");
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("TEST_TOMBSTONE_LOAD_FAILED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(report.outcomes[1].command_id, "cmd-0002");
        assert_eq!(report.outcomes[1].status, CommandStatus::Confirmed);
        assert!(report.outcomes[1].resent);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].command_id, "cmd-0002");
    }

    #[tokio::test]
    async fn pair_command_destination_revoked_field_denied_before_owner() {
        let mut fake = repo();
        fake.tombstones = vec![revoked_tombstone()];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_destination_conflicting_replay_keeps_stored_intent() {
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let original = envelope();
        let mut mutated = envelope();
        mutated.fields[0].value = 1501;
        mutated.payload_hash = command_payload_hash(
            &mutated.pair_id,
            &mutated.package_id,
            &mutated.kind,
            &mutated.purpose,
            &mutated.fields,
        )
        .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let receipt = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &mutated,
            300,
        )
        .await
        .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(receipt.reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(receipt.payload_hash, original.payload_hash);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].payload_hash, original.payload_hash);
        assert_eq!(fake.intents[0].fields, original.fields);
        assert_eq!(fake.intents[0].sent_at, None);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].payload_hash, original.payload_hash);
        let replayed = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &original,
            400,
        )
        .await
        .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_command_destination_foreign_receipt_not_returned() {
        let mut fake = repo();
        fake.receipts = vec![CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-2").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            payload_hash: envelope().payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 200,
            checked_at: 200,
        }];
        let calls = Arc::new(AtomicUsize::new(0));
        let owner = CountingOwner {
            calls: calls.clone(),
            outcome: ReceiptOutcome::Confirmed,
        };
        let error = execute_pair_command_destination(
            &mut fake,
            &owner,
            &sender(),
            Some(&local()),
            "pair-1",
            &envelope(),
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "PAIR_COMMAND_INVALID");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(fake.intents.is_empty());
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].pair_id.as_str(), "pair-2");
    }

    struct MismatchTransport {
        receipt: CommandReceipt,
        lookup_hit: bool,
        sent: usize,
    }

    impl PairCommandTransport for MismatchTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            _envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            self.sent += 1;
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(TransportReply::Receipt(receipt)) })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            let found = if self.lookup_hit {
                Some(self.receipt.clone())
            } else {
                None
            };
            Box::pin(async move { Ok(found) })
        }
    }

    fn mismatched_peer_receipt() -> CommandReceipt {
        let intent = queued_intent("cmd-0001", 200);
        CommandReceipt {
            command_id: intent.command_id,
            pair_id: intent.pair_id,
            package_id: intent.package_id,
            kind: intent.kind,
            payload_hash: "f".repeat(64),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    #[tokio::test]
    async fn pair_replay_send_hash_mismatch_persists_local_conflicted_receipt() {
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let original_hash = fake.intents[0].payload_hash.clone();
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.held.as_deref(), Some("PAIR_COMMAND_INVALID"));
        assert!(outcome.resent);
        assert_eq!(transport.sent, 1);
        assert_eq!(fake.receipts.len(), 1);
        let stored = &fake.receipts[0];
        assert_eq!(stored.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(stored.reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(stored.payload_hash, original_hash);
        assert_eq!(stored.pair_id.as_str(), "pair-1");
        assert_eq!(stored.package_id, "pos");
        assert_eq!(stored.kind, "charge_to_room");
        assert_eq!(stored.recorded_at, 300);
        assert_eq!(outcome.receipt.as_ref(), Some(stored));
        let again = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            400,
        )
        .await
        .unwrap();
        assert!(again.outcomes.is_empty());
        assert_eq!(transport.sent, 1);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_replay_lookup_hash_mismatch_persists_local_conflicted_receipt() {
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let original_hash = fake.intents[0].payload_hash.clone();
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: true,
            sent: 0,
        };
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::PolicyChanged,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.held.as_deref(), Some("PAIR_COMMAND_INVALID"));
        assert!(!outcome.resent);
        assert_eq!(transport.sent, 0);
        assert_eq!(fake.receipts.len(), 1);
        assert_eq!(fake.receipts[0].outcome, ReceiptOutcome::Conflicted);
        assert_eq!(fake.receipts[0].payload_hash, original_hash);
        assert_eq!(
            outcome
                .receipt
                .as_ref()
                .map(|row| row.payload_hash.as_str()),
            Some(original_hash.as_str())
        );
    }

    #[tokio::test]
    async fn pair_replay_poll_empty_queue_noop() {
        let mut fake = repo();
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.trigger, QueuedReplayTrigger::NetworkRecovered);
        assert_eq!(report.polls, 0);
        assert!(report.outcomes.is_empty());
        assert_eq!(report.remaining_queued, 0);
        assert!(!report.budget_exhausted);
        assert_eq!(transport.sent, 0);
    }

    #[tokio::test]
    async fn pair_replay_poll_bounds_batch_and_reports_remaining() {
        let (base, _requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
            queued_intent("cmd-0003", 220),
        ];
        let mut transport = transport_to(base);
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 1,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.trigger, QueuedReplayTrigger::NetworkRecovered);
        assert_eq!(report.polls, 1);
        assert_eq!(report.outcomes.len(), 2);
        assert!(
            report
                .outcomes
                .iter()
                .all(|outcome| outcome.status == CommandStatus::Confirmed && outcome.resent)
        );
        assert_eq!(report.remaining_queued, 1);
        assert!(report.budget_exhausted);
        assert_eq!(fake.receipts.len(), 2);
    }

    #[tokio::test]
    async fn pair_replay_poll_continues_until_queue_drained() {
        let (base, _requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
            queued_intent("cmd-0003", 220),
        ];
        let mut transport = transport_to(base);
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.polls, 2);
        assert_eq!(report.outcomes.len(), 3);
        assert!(
            report
                .outcomes
                .iter()
                .all(|outcome| outcome.status == CommandStatus::Confirmed)
        );
        assert_eq!(report.remaining_queued, 0);
        assert!(!report.budget_exhausted);
        assert_eq!(fake.receipts.len(), 3);
    }

    #[tokio::test]
    async fn pair_replay_poll_stops_without_progress() {
        let (base, requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
        ];
        fake.tombstones = vec![revoked_tombstone()];
        let mut transport = transport_to(base);
        let config = PairReplayPollConfig {
            max_commands_per_poll: 1,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.polls, 1);
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("FIELD_SHARING_REVOKED")
        );
        assert!(!report.outcomes[0].resent);
        assert_eq!(report.remaining_queued, 2);
        assert!(!report.budget_exhausted);
        assert!(fake.receipts.is_empty());
        let sent = requests.lock().unwrap();
        assert!(sent.is_empty());
    }

    #[tokio::test]
    async fn pair_replay_poll_rejects_unbounded_config() {
        assert_eq!(
            PairReplayPollConfig::new(0, 1, Duration::from_millis(1))
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        assert_eq!(
            PairReplayPollConfig::new(REPLAY_POLL_MAX_COMMANDS + 1, 1, Duration::from_millis(1))
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        assert_eq!(
            PairReplayPollConfig::new(1, 0, Duration::from_millis(1))
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        assert_eq!(
            PairReplayPollConfig::new(1, REPLAY_POLL_MAX_POLLS + 1, Duration::from_millis(1))
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        assert_eq!(
            PairReplayPollConfig::new(1, 1, Duration::ZERO)
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        assert_eq!(
            PairReplayPollConfig::new(1, 1, Duration::from_secs(3601))
                .unwrap_err()
                .code,
            "PAIR_REPLAY_POLL_CONFIG_INVALID"
        );
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 0,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let error =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap_err();
        match &error {
            FieldSharingError::Business(business) => {
                assert_eq!(business.code, "PAIR_REPLAY_POLL_CONFIG_INVALID");
            }
            FieldSharingError::Persistence(_) => panic!("poll config must fail as business error"),
        }
        assert_eq!(transport.sent, 0);
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents.len(), 1);
        assert_eq!(fake.intents[0].sent_at, None);
    }

    #[tokio::test]
    async fn pair_replay_poll_all_drains_configured_pair() {
        let (base, _requests) = stub_server(StubMode::ConfirmAfterLookupMiss).await;
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let mut transport = transport_to(base);
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report = poll_pair_queues_on_recovery(
            &mut fake,
            &mut transport,
            &["pair-1".to_owned()],
            &config,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.trigger, QueuedReplayTrigger::NetworkRecovered);
        assert_eq!(report.reports.len(), 1);
        let pair = &report.reports["pair-1"];
        assert_eq!(pair.polls, 1);
        assert_eq!(pair.outcomes.len(), 1);
        assert_eq!(pair.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(report.remaining_queued, 0);
        assert!(!report.budget_exhausted);
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_replay_poll_all_empty_and_unbounded_rejected() {
        let mut fake = repo();
        fake.intents = vec![queued_intent("cmd-0001", 200)];
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let empty = poll_pair_queues_on_recovery(&mut fake, &mut transport, &[], &config, 300)
            .await
            .unwrap();
        assert!(empty.reports.is_empty());
        assert_eq!(empty.remaining_queued, 0);
        assert!(!empty.budget_exhausted);
        for pair_ids in [
            vec!["pair-1".to_owned(), "pair-1".to_owned()],
            vec!["".to_owned()],
            (0..=REPLAY_POLL_MAX_PAIRS)
                .map(|index| format!("pair-{index}"))
                .collect(),
        ] {
            let error =
                poll_pair_queues_on_recovery(&mut fake, &mut transport, &pair_ids, &config, 300)
                    .await
                    .unwrap_err();
            assert_eq!(error_code(&error), "PAIR_REPLAY_POLL_CONFIG_INVALID");
        }
        assert_eq!(transport.sent, 0);
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, None);
    }

    #[tokio::test]
    async fn pair_replay_poll_all_isolates_pair_load_failure() {
        let mut fake = repo();
        let mut second = queued_intent("cmd-0002", 200);
        second.pair_id = RecordId::new("pair-2").unwrap();
        fake.intents = vec![queued_intent("cmd-0001", 200), second];
        fake.fail_queued_pairs.insert("pair-1".to_owned());
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let (report, errors) = poll_pair_queues_on_recovery_isolated(
            &mut fake,
            &mut transport,
            &["pair-1".to_owned(), "pair-2".to_owned()],
            &config,
            300,
        )
        .await
        .unwrap();
        assert_eq!(errors.len(), 1);
        assert_eq!(error_code(&errors["pair-1"]), "TEST_PAIR_LOAD_FAILED");
        assert!(!report.reports.contains_key("pair-1"));
        assert!(report.reports.contains_key("pair-2"));
        assert!(fake.queued_load_pairs.iter().any(|pair| pair == "pair-1"));
        assert!(fake.queued_load_pairs.iter().any(|pair| pair == "pair-2"));
        assert!(fake.receipts.iter().all(|row| row.command_id != "cmd-0001"));
        let mut fake = repo();
        let mut second = queued_intent("cmd-0002", 200);
        second.pair_id = RecordId::new("pair-2").unwrap();
        fake.intents = vec![queued_intent("cmd-0001", 200), second];
        fake.fail_queued_pairs.insert("pair-1".to_owned());
        let mut transport = MismatchTransport {
            receipt: mismatched_peer_receipt(),
            lookup_hit: false,
            sent: 0,
        };
        let error = poll_pair_queues_on_recovery(
            &mut fake,
            &mut transport,
            &["pair-1".to_owned(), "pair-2".to_owned()],
            &config,
            300,
        )
        .await
        .unwrap_err();
        assert_eq!(error_code(&error), "TEST_PAIR_LOAD_FAILED");
        assert!(fake.queued_load_pairs.iter().any(|pair| pair == "pair-2"));
    }

    struct CountingTransport {
        found: BTreeMap<String, CommandReceipt>,
        lookup_errors: BTreeSet<String>,
        unknown_sends: BTreeSet<String>,
        lookups: Vec<String>,
        sends: Vec<String>,
    }

    fn matching_receipt(envelope: &CommandEnvelope) -> CommandReceipt {
        CommandReceipt {
            command_id: envelope.command_id.clone(),
            pair_id: envelope.pair_id.clone(),
            package_id: envelope.package_id.clone(),
            kind: envelope.kind.clone(),
            payload_hash: envelope.payload_hash.clone(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    impl PairCommandTransport for CountingTransport {
        type Error = FieldSharingError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            self.sends.push(envelope.command_id.clone());
            if self.unknown_sends.contains(&envelope.command_id) {
                return Box::pin(async move { Ok(TransportReply::Unknown) });
            }
            let receipt = matching_receipt(envelope);
            Box::pin(async move { Ok(TransportReply::Receipt(receipt)) })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            self.lookups.push(command_id.to_owned());
            if self.lookup_errors.contains(command_id) {
                return Box::pin(async move { Err(unavailable().into()) });
            }
            let found = self.found.get(command_id).cloned();
            Box::pin(async move { Ok(found) })
        }
    }

    #[tokio::test]
    async fn pair_replay_poll_unknown_send_held_once_then_lookup_resolves() {
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
        ];
        let mut transport = CountingTransport {
            found: BTreeMap::new(),
            lookup_errors: BTreeSet::new(),
            unknown_sends: BTreeSet::from(["cmd-0001".to_owned()]),
            lookups: Vec::new(),
            sends: Vec::new(),
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 1,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.polls, 1);
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.command_id, "cmd-0001");
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.held.as_deref(), Some("PAIR_TRANSPORT_UNAVAILABLE"));
        assert!(outcome.resent);
        assert!(outcome.receipt.is_none());
        assert_eq!(report.remaining_queued, 2);
        assert!(!report.budget_exhausted);
        assert_eq!(transport.sends, vec!["cmd-0001".to_owned()]);
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert!(fake.receipts.is_empty());
        assert_eq!(fake.intents[0].sent_at, Some(300));
        transport.unknown_sends.clear();
        transport.found.insert(
            "cmd-0001".to_owned(),
            matching_receipt(&queued_intent("cmd-0001", 200).envelope()),
        );
        let recovered =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 400)
                .await
                .unwrap();
        assert_eq!(recovered.outcomes.len(), 2);
        assert_eq!(recovered.outcomes[0].command_id, "cmd-0001");
        assert_eq!(recovered.outcomes[0].status, CommandStatus::Confirmed);
        assert_eq!(recovered.outcomes[0].held, None);
        assert!(!recovered.outcomes[0].resent);
        assert!(recovered.outcomes[0].receipt.is_some());
        assert_eq!(recovered.outcomes[1].command_id, "cmd-0002");
        assert_eq!(recovered.outcomes[1].status, CommandStatus::Confirmed);
        assert_eq!(
            transport.sends,
            vec!["cmd-0001".to_owned(), "cmd-0002".to_owned()]
        );
        assert_eq!(fake.receipts.len(), 2);
        assert_eq!(recovered.remaining_queued, 0);
    }

    #[tokio::test]
    async fn pair_replay_poll_intrinsic_conflict_persists_durable_receipt() {
        let mut fake = repo();
        let mut intent = queued_intent("cmd-0001", 200);
        intent.payload_hash = "f".repeat(64);
        fake.intents = vec![intent];
        let mut transport = CountingTransport {
            found: BTreeMap::new(),
            lookup_errors: BTreeSet::new(),
            unknown_sends: BTreeSet::new(),
            lookups: Vec::new(),
            sends: Vec::new(),
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.polls, 1);
        assert_eq!(report.outcomes.len(), 1);
        let outcome = &report.outcomes[0];
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.held.as_deref(), Some("PAIR_COMMAND_INVALID"));
        assert!(!outcome.resent);
        assert_eq!(fake.receipts.len(), 1);
        let stored = &fake.receipts[0];
        assert_eq!(stored.outcome, ReceiptOutcome::Conflicted);
        assert_eq!(stored.reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(stored.payload_hash, "f".repeat(64));
        assert_eq!(stored.pair_id.as_str(), "pair-1");
        assert_eq!(outcome.receipt.as_ref(), Some(stored));
        assert_eq!(report.remaining_queued, 0);
        let again =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 400)
                .await
                .unwrap();
        assert_eq!(again.polls, 0);
        assert!(again.outcomes.is_empty());
        assert_eq!(transport.lookups, vec!["cmd-0001".to_owned()]);
        assert!(transport.sends.is_empty());
        assert_eq!(fake.receipts.len(), 1);
    }

    #[tokio::test]
    async fn pair_replay_poll_unresolved_not_reattempted_within_run() {
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0002", 210),
            queued_intent("cmd-0003", 220),
        ];
        let mut transport = CountingTransport {
            found: BTreeMap::new(),
            lookup_errors: BTreeSet::from(["cmd-0001".to_owned()]),
            unknown_sends: BTreeSet::new(),
            lookups: Vec::new(),
            sends: Vec::new(),
        };
        let config = PairReplayPollConfig {
            max_commands_per_poll: 2,
            max_polls: 4,
            interval: Duration::from_millis(1),
        };
        let report =
            poll_pair_command_queue_on_recovery(&mut fake, &mut transport, "pair-1", &config, 300)
                .await
                .unwrap();
        assert_eq!(report.polls, 2);
        assert_eq!(report.outcomes.len(), 3);
        assert_eq!(report.outcomes[0].command_id, "cmd-0001");
        assert_eq!(
            report.outcomes[0].held.as_deref(),
            Some("PAIR_TRANSPORT_UNAVAILABLE")
        );
        assert!(!report.outcomes[0].resent);
        assert!(report.outcomes[0].receipt.is_none());
        assert_eq!(report.outcomes[1].command_id, "cmd-0002");
        assert_eq!(report.outcomes[1].status, CommandStatus::Confirmed);
        assert_eq!(report.outcomes[2].command_id, "cmd-0003");
        assert_eq!(report.outcomes[2].status, CommandStatus::Confirmed);
        assert_eq!(
            transport
                .lookups
                .iter()
                .filter(|id| *id == "cmd-0001")
                .count(),
            1
        );
        assert_eq!(
            transport.sends,
            vec!["cmd-0002".to_owned(), "cmd-0003".to_owned()]
        );
        assert_eq!(fake.receipts.len(), 2);
        assert_eq!(report.remaining_queued, 1);
        assert!(!report.budget_exhausted);
    }

    #[tokio::test]
    async fn pair_replay_drain_duplicate_uncertain_not_resent() {
        let mut fake = repo();
        fake.intents = vec![
            queued_intent("cmd-0001", 200),
            queued_intent("cmd-0001", 200),
        ];
        let mut transport = CountingTransport {
            found: BTreeMap::new(),
            lookup_errors: BTreeSet::new(),
            unknown_sends: BTreeSet::from(["cmd-0001".to_owned()]),
            lookups: Vec::new(),
            sends: Vec::new(),
        };
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(transport.sends, vec!["cmd-0001".to_owned()]);
        assert!(report.outcomes[0].resent);
        assert!(report.outcomes[0].receipt.is_none());
    }

    #[tokio::test]
    async fn pair_replay_drain_batch_is_bounded() {
        let mut fake = repo();
        fake.intents = (0..=REPLAY_POLL_MAX_COMMANDS)
            .map(|index| queued_intent(&format!("cmd-{index:04}"), 200 + index as i64))
            .collect();
        let mut transport = CountingTransport {
            found: BTreeMap::new(),
            lookup_errors: BTreeSet::new(),
            unknown_sends: BTreeSet::new(),
            lookups: Vec::new(),
            sends: Vec::new(),
        };
        let report = drain_pair_command_queue_per_command(
            &mut fake,
            &mut transport,
            "pair-1",
            QueuedReplayTrigger::NetworkRecovered,
            300,
        )
        .await
        .unwrap();
        assert_eq!(report.outcomes.len(), REPLAY_POLL_MAX_COMMANDS);
        assert_eq!(transport.sends.len(), REPLAY_POLL_MAX_COMMANDS);
        assert_eq!(fake.receipts.len(), REPLAY_POLL_MAX_COMMANDS);
    }

    const HANDSHAKE_NOW: i64 = 2_000_000;

    fn handshake_initiator_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [3u8; 32],
            "install-a",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn handshake_peer_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn handshake_propose_wire(
        initiator: &handshake_auth::HandshakeSigner,
        peer: &handshake_auth::HandshakeSigner,
    ) -> PairHandshakeProposeWire {
        let mut wire = PairHandshakeProposeWire {
            pair_id: "pair-1".to_owned(),
            initiator_installation_id: initiator.installation_id().to_owned(),
            initiator_public_key: initiator.public_key_hex(),
            initiator_fingerprint: initiator.fingerprint(),
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: "user-initiator".to_owned(),
            peer_installation_id: peer.installation_id().to_owned(),
            peer_fingerprint: peer.fingerprint(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            proposed_at: HANDSHAKE_NOW - 1000,
            expires_at: HANDSHAKE_NOW + 100_000,
            signed_at_ms: HANDSHAKE_NOW,
            signature: String::new(),
        };
        wire.signature = initiator.sign_propose(&wire).unwrap();
        wire
    }

    fn handshake_sender(
        initiator: &handshake_auth::HandshakeSigner,
    ) -> PairSenderIdentity {
        PairSenderIdentity {
            installation_id: initiator.installation_id().to_owned(),
            fingerprint: initiator.fingerprint(),
            public_key: Some(initiator.public_key_hex()),
        }
    }

    fn handshake_initiator_pair(peer_fingerprint: String) -> InstallationPair {
        InstallationPair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint,
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            state: PairState::Proposed,
            version: 1,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: None,
            peer_approver_user_id: None,
            proposed_at: HANDSHAKE_NOW - 1000,
            effective_at: None,
            expires_at: Some(HANDSHAKE_NOW + 100_000),
            decided_at: None,
            terminal_at: None,
        }
    }

    fn handshake_confirm_wire(
        peer: &handshake_auth::HandshakeSigner,
    ) -> PairHandshakeConfirmWire {
        let mut wire = PairHandshakeConfirmWire {
            pair_id: "pair-1".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            approver_user_id: "user-peer".to_owned(),
            peer_installation_id: peer.installation_id().to_owned(),
            peer_public_key: peer.public_key_hex(),
            peer_fingerprint: peer.fingerprint(),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            pair_version: 2,
            signed_at_ms: HANDSHAKE_NOW,
            signature: String::new(),
        };
        wire.signature = peer.sign_confirm(&wire).unwrap();
        wire
    }

    #[tokio::test]
    async fn handshake_propose_inserts_peer_proposed_from_local_facts() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let wire = handshake_propose_wire(&initiator, &peer);
        let sender = handshake_sender(&initiator);
        let mut repo = FakeRepo::default();
        let inserted = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap();
        assert_eq!(inserted.state, PairState::Proposed);
        assert_eq!(inserted.version, 1);
        assert_eq!(inserted.initiator_installation_id.as_str(), "install-a");
        assert_eq!(inserted.peer_installation_id.as_str(), "install-b");
        assert_eq!(inserted.peer_fingerprint, initiator.fingerprint());
        assert_eq!(inserted.company_id.as_str(), "company-1");
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_propose_tampered_and_wrong_key_denied_zero_rows() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let sender = handshake_sender(&initiator);

        let mut tampered = handshake_propose_wire(&initiator, &peer);
        tampered.agreement_ref = "agreement-2".to_owned();
        let mut repo = FakeRepo::default();
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &tampered,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "PAIR_SENDER_UNAUTHENTICATED"
        ));
        assert!(repo.pair.is_none());
        assert_eq!(repo.pair_saves, 0);

        let wrong_key_signer = handshake_auth::HandshakeSigner::from_seed(
            [9u8; 32],
            "install-a",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        let mut wrong_key = handshake_propose_wire(&initiator, &peer);
        wrong_key.signature = wrong_key_signer.sign_propose(&wrong_key).unwrap();
        let mut repo = FakeRepo::default();
        assert!(propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wrong_key,
            HANDSHAKE_NOW,
        )
        .await
        .is_err());
        assert!(repo.pair.is_none());
        assert_eq!(repo.pair_saves, 0);
    }

    #[tokio::test]
    async fn handshake_propose_bound_header_scope_expiry_stale_denied_zero_rows() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let sender = handshake_sender(&initiator);

        let mut bound = handshake_propose_wire(&initiator, &peer);
        bound.initiator_fingerprint = "c".repeat(64);
        bound.signature = initiator.sign_propose(&bound).unwrap();
        let mut repo = FakeRepo::default();
        assert!(propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &bound,
            HANDSHAKE_NOW,
        )
        .await
        .is_err());
        assert!(repo.pair.is_none());

        let mut header_repo = FakeRepo::default();
        let bad_header = PairSenderIdentity {
            installation_id: "install-z".to_owned(),
            ..sender.clone()
        };
        let wire = handshake_propose_wire(&initiator, &peer);
        assert!(propose_pair_handshake_destination(
            &mut header_repo,
            &peer,
            &bad_header,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .is_err());
        assert!(header_repo.pair.is_none());

        let mut cross = handshake_propose_wire(&initiator, &peer);
        cross.company_id = "company-2".to_owned();
        cross.signature = initiator.sign_propose(&cross).unwrap();
        let mut repo = FakeRepo::default();
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &cross,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "CROSS_COMPANY_PAIRING_FORBIDDEN"
        ));
        assert!(repo.pair.is_none());

        let mut expired = handshake_propose_wire(&initiator, &peer);
        expired.proposed_at = HANDSHAKE_NOW - 3_000;
        expired.signed_at_ms = HANDSHAKE_NOW - 2_000;
        expired.expires_at = HANDSHAKE_NOW - 1;
        expired.signature = initiator.sign_propose(&expired).unwrap();
        let mut repo = FakeRepo::default();
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &expired,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_EXPIRED"
        ));
        assert!(repo.pair.is_none());
        assert_eq!(repo.pair_saves, 0);

        let mut stale = handshake_propose_wire(&initiator, &peer);
        stale.signed_at_ms = HANDSHAKE_NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS - 1;
        stale.signature = initiator.sign_propose(&stale).unwrap();
        let mut repo = FakeRepo::default();
        assert!(propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &stale,
            HANDSHAKE_NOW,
        )
        .await
        .is_err());
        assert!(repo.pair.is_none());
        assert_eq!(repo.pair_saves, 0);
    }

    #[tokio::test]
    async fn handshake_propose_replay_returns_existing_and_conflict_refused() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let sender = handshake_sender(&initiator);
        let wire = handshake_propose_wire(&initiator, &peer);
        let mut repo = FakeRepo::default();
        let first = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap();
        let replay = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap();
        assert_eq!(replay.version, first.version);
        assert_eq!(repo.pair_saves, 1);

        let mut conflict = wire.clone();
        conflict.agreement_ref = "agreement-2".to_owned();
        conflict.signature = initiator.sign_propose(&conflict).unwrap();
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &conflict,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_HANDSHAKE_CONFLICT"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().agreement_ref, "agreement-1");
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_propose_replay_rejects_detached_resurrected_and_stale() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let sender = handshake_sender(&initiator);
        let wire = handshake_propose_wire(&initiator, &peer);
        let mut repo = FakeRepo::default();
        propose_pair_handshake_destination(&mut repo, &peer, &sender, &wire, HANDSHAKE_NOW)
            .await
            .unwrap();
        let row = repo.pair.as_mut().unwrap();
        row.state = PairState::Detached;
        row.version = 3;
        row.terminal_at = Some(HANDSHAKE_NOW - 500);
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        let row = repo.pair.as_mut().unwrap();
        row.state = PairState::Proposed;
        row.version = 1;
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        repo.pair.as_mut().unwrap().terminal_at = None;
        let mut stale = wire.clone();
        stale.proposed_at = HANDSHAKE_NOW - 500;
        stale.signature = initiator.sign_propose(&stale).unwrap();
        let error = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &stale,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        assert_eq!(repo.pair_saves, 1);
        let row = repo.pair.as_mut().unwrap();
        row.state = PairState::Active;
        row.version = 2;
        row.peer_approver_person_id = Some("person-peer".to_owned());
        row.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        row.effective_at = Some(HANDSHAKE_NOW - 500);
        row.decided_at = Some(HANDSHAKE_NOW - 500);
        let active = propose_pair_handshake_destination(
            &mut repo,
            &peer,
            &sender,
            &wire,
            HANDSHAKE_NOW,
        )
        .await
        .unwrap();
        assert_eq!(active.state, PairState::Active);
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_propose_future_proposed_at_denied_insert_and_replay() {
        let initiator = handshake_initiator_signer();
        let peer = handshake_peer_signer();
        let sender = handshake_sender(&initiator);
        let mut future = handshake_propose_wire(&initiator, &peer);
        future.proposed_at = HANDSHAKE_NOW + 60_000;
        future.signed_at_ms = HANDSHAKE_NOW + 60_000;
        future.signature = initiator.sign_propose(&future).unwrap();
        let mut repo = FakeRepo::default();
        for _ in 0..2 {
            let error = propose_pair_handshake_destination(
                &mut repo,
                &peer,
                &sender,
                &future,
                HANDSHAKE_NOW,
            )
            .await
            .unwrap_err();
            assert!(matches!(
                error,
                PgTransactionError::Business(ref e) if e.code == "PAIR_SENDER_UNAUTHENTICATED"
            ));
        }
        assert!(repo.pair.is_none());
        assert_eq!(repo.pair_saves, 0);
    }

    #[tokio::test]
    async fn handshake_confirm_activates_initiator_row() {
        let peer = handshake_peer_signer();
        let wire = handshake_confirm_wire(&peer);
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        let active =
            confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
                .await
                .unwrap();
        assert_eq!(active.state, PairState::Active);
        assert_eq!(active.version, 2);
        assert_eq!(
            active.peer_approver_person_id.as_deref(),
            Some("person-peer")
        );
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_confirm_rejects_other_approver_on_assigned_proposed_pair() {
        let peer = handshake_peer_signer();
        let mut assigned_pair = handshake_initiator_pair(peer.fingerprint());
        assigned_pair.peer_approver_person_id = Some("person-peer".to_owned());
        assigned_pair.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        let mut other_person = handshake_confirm_wire(&peer);
        other_person.approver_person_id = "person-other".to_owned();
        other_person.signature = peer.sign_confirm(&other_person).unwrap();
        let mut other_user = handshake_confirm_wire(&peer);
        other_user.approver_user_id = "user-other".to_owned();
        other_user.signature = peer.sign_confirm(&other_user).unwrap();
        for wire in [other_person, other_user] {
            let mut repo = FakeRepo {
                pair: Some(assigned_pair.clone()),
                ..FakeRepo::default()
            };
            let error = confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
                .await
                .unwrap_err();
            assert!(matches!(
                error,
                PgTransactionError::Business(ref e) if e.code == "PAIR_SENDER_UNAUTHENTICATED"
            ));
            assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
            assert_eq!(
                repo.pair.as_ref().unwrap().peer_approver_person_id.as_deref(),
                Some("person-peer")
            );
            assert_eq!(repo.pair_saves, 0);
        }
        let mut partial_pair = handshake_initiator_pair(peer.fingerprint());
        partial_pair.peer_approver_person_id = Some("person-peer".to_owned());
        let mut repo = FakeRepo {
            pair: Some(partial_pair),
            ..FakeRepo::default()
        };
        let error =
            confirm_pair_handshake_destination(&mut repo, &handshake_confirm_wire(&peer), HANDSHAKE_NOW)
                .await
                .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "PAIR_SENDER_UNAUTHENTICATED"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        assert_eq!(repo.pair_saves, 0);
        let mut repo = FakeRepo {
            pair: Some(assigned_pair),
            ..FakeRepo::default()
        };
        let active =
            confirm_pair_handshake_destination(&mut repo, &handshake_confirm_wire(&peer), HANDSHAKE_NOW)
                .await
                .unwrap();
        assert_eq!(active.state, PairState::Active);
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_confirm_bad_signature_denied_state_unchanged() {
        let peer = handshake_peer_signer();
        let mut wire = handshake_confirm_wire(&peer);
        wire.approver_person_id = "person-other".to_owned();
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        assert!(confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
            .await
            .is_err());
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        assert_eq!(repo.pair_saves, 0);
    }

    #[tokio::test]
    async fn handshake_confirm_replay_idempotent_and_mismatch_refused() {
        let peer = handshake_peer_signer();
        let wire = handshake_confirm_wire(&peer);
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        let active =
            confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
                .await
                .unwrap();
        let replay =
            confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
                .await
                .unwrap();
        assert_eq!(replay.state, PairState::Active);
        assert_eq!(replay.version, active.version);
        assert_eq!(repo.pair_saves, 1);

        let mut mismatch = wire.clone();
        mismatch.approver_person_id = "person-other".to_owned();
        mismatch.approver_user_id = "user-other".to_owned();
        mismatch.signature = peer.sign_confirm(&mismatch).unwrap();
        let error =
            confirm_pair_handshake_destination(&mut repo, &mismatch, HANDSHAKE_NOW)
                .await
                .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
        assert_eq!(repo.pair_saves, 1);
    }

    #[tokio::test]
    async fn handshake_confirm_stale_and_future_pair_version_refused() {
        let peer = handshake_peer_signer();

        let mut stale = handshake_confirm_wire(&peer);
        stale.pair_version = 1;
        stale.signature = peer.sign_confirm(&stale).unwrap();
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        let error = confirm_pair_handshake_destination(&mut repo, &stale, HANDSHAKE_NOW)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_REVISION_STALE"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        assert_eq!(repo.pair_saves, 0);

        let mut future = handshake_confirm_wire(&peer);
        future.pair_version = 99;
        future.signature = peer.sign_confirm(&future).unwrap();
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        let error = confirm_pair_handshake_destination(&mut repo, &future, HANDSHAKE_NOW)
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        assert_eq!(repo.pair_saves, 0);

        let wire = handshake_confirm_wire(&peer);
        let mut repo = FakeRepo {
            pair: Some(handshake_initiator_pair(peer.fingerprint())),
            ..FakeRepo::default()
        };
        confirm_pair_handshake_destination(&mut repo, &wire, HANDSHAKE_NOW)
            .await
            .unwrap();
        assert_eq!(repo.pair_saves, 1);

        let mut stale_replay = wire.clone();
        stale_replay.pair_version = 1;
        stale_replay.signature = peer.sign_confirm(&stale_replay).unwrap();
        let error =
            confirm_pair_handshake_destination(&mut repo, &stale_replay, HANDSHAKE_NOW)
                .await
                .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_REVISION_STALE"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
        assert_eq!(repo.pair.as_ref().unwrap().version, 2);
        assert_eq!(repo.pair_saves, 1);

        let mut future_replay = wire;
        future_replay.pair_version = 99;
        future_replay.signature = peer.sign_confirm(&future_replay).unwrap();
        let error =
            confirm_pair_handshake_destination(&mut repo, &future_replay, HANDSHAKE_NOW)
                .await
                .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "INSTALLATION_PAIR_STATE_INVALID"
        ));
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Active);
        assert_eq!(repo.pair.as_ref().unwrap().version, 2);
        assert_eq!(repo.pair_saves, 1);
    }
}
