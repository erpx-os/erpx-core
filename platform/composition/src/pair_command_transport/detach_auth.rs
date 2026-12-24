use axum::http::HeaderMap;
use erpx_identity_access_server::public::field_sharing::{
    DetachApproval, InstallationPair, PairState,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeSet;

use super::{sender_unauthenticated, sha256_hex, single_header};

pub const DETACH_SIGNATURE_HEADER: &str = "x-erpx-detach-signature";
pub const DETACH_SIGNED_AT_HEADER: &str = "x-erpx-detach-signed-at-ms";
pub const DETACH_MAX_SKEW_MS: i64 = 300_000;

const WRITE_DOMAIN: &[u8] = b"erpx-permanent-detach-v1";
const PREFLIGHT_DOMAIN: &[u8] = b"erpx-detach-preflight-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetachDirection {
    InitiatorToPeer,
    PeerToInitiator,
}

impl DetachDirection {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InitiatorToPeer => "initiator-to-peer",
            Self::PeerToInitiator => "peer-to-initiator",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachPin {
    pub local_installation_id: String,
    pub peer_installation_id: String,
    pub pair_id: String,
    pub direction: DetachDirection,
    pub public_key: [u8; 32],
}

impl DetachPin {
    pub fn new(
        local_installation_id: impl Into<String>,
        peer_installation_id: impl Into<String>,
        pair_id: impl Into<String>,
        direction: DetachDirection,
        public_key_hex: &str,
    ) -> Result<Self, BusinessError> {
        let local_installation_id = local_installation_id.into();
        let peer_installation_id = peer_installation_id.into();
        let pair_id = pair_id.into();
        if local_installation_id.is_empty()
            || peer_installation_id.is_empty()
            || local_installation_id == peer_installation_id
        {
            return Err(sender_unauthenticated());
        }
        RecordId::new(&pair_id).map_err(|_| sender_unauthenticated())?;
        let bytes = hex::decode(public_key_hex).map_err(|_| sender_unauthenticated())?;
        let public_key: [u8; 32] = bytes.try_into().map_err(|_| sender_unauthenticated())?;
        if public_key.iter().all(|byte| *byte == 0) {
            return Err(sender_unauthenticated());
        }
        Ok(Self {
            local_installation_id,
            peer_installation_id,
            pair_id,
            direction,
            public_key,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetachPins {
    pins: Vec<DetachPin>,
}

impl DetachPins {
    pub fn new(pins: Vec<DetachPin>) -> Result<Self, BusinessError> {
        let mut seen = BTreeSet::new();
        for pin in &pins {
            let binding = (
                pin.local_installation_id.as_str(),
                pin.peer_installation_id.as_str(),
                pin.pair_id.as_str(),
                pin.direction.as_str(),
                pin.public_key,
            );
            if !seen.insert(binding) {
                return Err(sender_unauthenticated());
            }
        }
        Ok(Self { pins })
    }

    pub fn empty() -> Self {
        Self { pins: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }

    fn scoped_keys(
        &self,
        pair: &InstallationPair,
        local_installation_id: &str,
        peer_installation_id: &str,
        direction: DetachDirection,
    ) -> Vec<[u8; 32]> {
        let mut keys: Vec<[u8; 32]> = self
            .pins
            .iter()
            .filter(|pin| {
                pin.local_installation_id == local_installation_id
                    && pin.peer_installation_id == peer_installation_id
                    && pin.pair_id == pair.id.as_str()
                    && pin.direction == direction
            })
            .map(|pin| pin.public_key)
            .collect();
        if direction == DetachDirection::PeerToInitiator {
            keys.retain(|key| sha256_hex(key) == pair.peer_fingerprint);
        }
        keys
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetachProof {
    signature: Vec<u8>,
    signed_at_ms: i64,
}

impl DetachProof {
    pub fn new(signature_hex: &str, signed_at_ms: i64) -> Result<Self, BusinessError> {
        if signed_at_ms <= 0 {
            return Err(sender_unauthenticated());
        }
        let signature = hex::decode(signature_hex).map_err(|_| sender_unauthenticated())?;
        if signature.len() != 64 {
            return Err(sender_unauthenticated());
        }
        Ok(Self {
            signature,
            signed_at_ms,
        })
    }

    pub fn from_headers(headers: &HeaderMap) -> Result<Self, BusinessError> {
        let signature =
            single_header(headers, DETACH_SIGNATURE_HEADER).ok_or_else(sender_unauthenticated)?;
        let signed_at =
            single_header(headers, DETACH_SIGNED_AT_HEADER).ok_or_else(sender_unauthenticated)?;
        let signed_at_ms: i64 = signed_at
            .trim()
            .parse()
            .map_err(|_| sender_unauthenticated())?;
        Self::new(&signature, signed_at_ms)
    }

    pub fn signed_at_ms(&self) -> i64 {
        self.signed_at_ms
    }

    pub fn signature_hex(&self) -> String {
        hex::encode(&self.signature)
    }

    pub fn headers(&self) -> Vec<(String, String)> {
        vec![
            (DETACH_SIGNATURE_HEADER.to_owned(), self.signature_hex()),
            (
                DETACH_SIGNED_AT_HEADER.to_owned(),
                self.signed_at_ms.to_string(),
            ),
        ]
    }
}

pub(crate) fn direction_for(
    pair: &InstallationPair,
    local_installation_id: &str,
    sender_installation_id: &str,
) -> Result<DetachDirection, BusinessError> {
    let sender_is_initiator = sender_installation_id == pair.initiator_installation_id.as_str();
    let sender_is_peer = sender_installation_id == pair.peer_installation_id.as_str();
    let local_is_initiator = local_installation_id == pair.initiator_installation_id.as_str();
    let local_is_peer = local_installation_id == pair.peer_installation_id.as_str();
    if sender_is_initiator && local_is_peer && !sender_is_peer && !local_is_initiator {
        Ok(DetachDirection::InitiatorToPeer)
    } else if sender_is_peer && local_is_initiator && !sender_is_initiator && !local_is_peer {
        Ok(DetachDirection::PeerToInitiator)
    } else {
        Err(sender_unauthenticated())
    }
}

fn agreement_current(pair: &InstallationPair) -> Result<(), BusinessError> {
    let value = &pair.agreement_ref;
    if value.is_empty()
        || value.chars().count() > 200
        || value.chars().any(char::is_control)
        || value.chars().any(char::is_whitespace)
    {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn detach_self_approval_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SELF_APPROVAL_FORBIDDEN",
        "Approvers from both sides, different from the proposer, must approve this detachment.",
    )
}

fn self_approved(pair: &InstallationPair, approval: &DetachApproval) -> bool {
    approval.branch_approver_person_id == pair.initiator_person_id
        || approval.centre_approver_person_id == pair.initiator_person_id
        || approval.branch_approver_user_id == pair.initiator_user_id
        || approval.centre_approver_user_id == pair.initiator_user_id
}

fn write_authority(
    pair: &InstallationPair,
    approval: &DetachApproval,
) -> Result<(), BusinessError> {
    if !approval.replacement_sign_in_approved || approval.grant_revision != pair.grant_revision {
        return Err(sender_unauthenticated());
    }
    approval.validate().map_err(|_| sender_unauthenticated())?;
    if pair.peer_approver_person_id.as_deref() != Some(approval.centre_approver_person_id.as_str())
        || pair.peer_approver_user_id.as_ref() != Some(&approval.centre_approver_user_id)
    {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn detachable_pair(pair: &InstallationPair) -> Result<(), BusinessError> {
    if !matches!(pair.state, PairState::Active | PairState::Suspended)
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
    {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn approval_window_current(
    pair: &InstallationPair,
    proof: &DetachProof,
    now: i64,
) -> Result<(), BusinessError> {
    if pair.proposed_at <= 0 || pair.proposed_at > now || proof.signed_at_ms < pair.proposed_at {
        return Err(sender_unauthenticated());
    }
    if pair
        .expires_at
        .is_some_and(|expiry| expiry <= now || expiry <= proof.signed_at_ms)
    {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn require_fresh(proof: &DetachProof, now: i64) -> Result<(), BusinessError> {
    if now <= 0 || proof.signed_at_ms <= 0 {
        return Err(sender_unauthenticated());
    }
    if now.saturating_sub(proof.signed_at_ms).unsigned_abs() > DETACH_MAX_SKEW_MS as u64 {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn push_field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn push_number(out: &mut Vec<u8>, value: i64) {
    push_field(out, &value.to_be_bytes());
}

pub(crate) fn write_payload(
    pair_id: &str,
    agreement_ref: &str,
    local_installation_id: &str,
    sender_installation_id: &str,
    direction: DetachDirection,
    approval: &DetachApproval,
    expected_version: i64,
    signed_at_ms: i64,
) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, WRITE_DOMAIN);
    push_field(&mut out, b"permanent-detach");
    push_field(&mut out, local_installation_id.as_bytes());
    push_field(&mut out, pair_id.as_bytes());
    push_field(&mut out, agreement_ref.as_bytes());
    push_field(&mut out, sender_installation_id.as_bytes());
    push_field(&mut out, direction.as_str().as_bytes());
    push_number(&mut out, expected_version);
    push_number(&mut out, signed_at_ms);
    push_field(&mut out, approval.branch_approver_person_id.as_bytes());
    push_field(
        &mut out,
        approval.branch_approver_user_id.as_str().as_bytes(),
    );
    push_field(&mut out, approval.centre_approver_person_id.as_bytes());
    push_field(
        &mut out,
        approval.centre_approver_user_id.as_str().as_bytes(),
    );
    push_field(&mut out, approval.grant_revision.as_bytes());
    push_field(&mut out, approval.manifest_ref.as_bytes());
    push_field(&mut out, approval.rollback_plan_ref.as_bytes());
    push_field(
        &mut out,
        if approval.replacement_sign_in_approved {
            b"1".as_slice()
        } else {
            b"0".as_slice()
        },
    );
    out
}

pub(crate) fn preflight_payload(
    pair_id: &str,
    agreement_ref: &str,
    local_installation_id: &str,
    sender_installation_id: &str,
    direction: DetachDirection,
    signed_at_ms: i64,
) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, PREFLIGHT_DOMAIN);
    push_field(&mut out, b"detach-preflight");
    push_field(&mut out, local_installation_id.as_bytes());
    push_field(&mut out, pair_id.as_bytes());
    push_field(&mut out, agreement_ref.as_bytes());
    push_field(&mut out, sender_installation_id.as_bytes());
    push_field(&mut out, direction.as_str().as_bytes());
    push_number(&mut out, signed_at_ms);
    out
}

#[cfg(feature = "existing-business")]
fn verify_any(keys: &[[u8; 32]], payload: &[u8], signature: &[u8]) -> Result<(), BusinessError> {
    if signature.len() != 64 {
        return Err(sender_unauthenticated());
    }
    for key in keys {
        let verifier = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, *key);
        if verifier.verify(payload, signature).is_ok() {
            return Ok(());
        }
    }
    Err(sender_unauthenticated())
}

#[cfg(not(feature = "existing-business"))]
fn verify_any(_keys: &[[u8; 32]], _payload: &[u8], _signature: &[u8]) -> Result<(), BusinessError> {
    Err(sender_unauthenticated())
}

pub(crate) fn verify_detach_write(
    pins: &DetachPins,
    pair: &InstallationPair,
    local_installation_id: &str,
    sender_installation_id: &str,
    direction: DetachDirection,
    approval: &DetachApproval,
    expected_version: i64,
    proof: &DetachProof,
    now: i64,
) -> Result<(), BusinessError> {
    if direction_for(pair, local_installation_id, sender_installation_id)? != direction {
        return Err(sender_unauthenticated());
    }
    require_fresh(proof, now)?;
    agreement_current(pair)?;
    detachable_pair(pair)?;
    approval_window_current(pair, proof, now)?;
    if expected_version != pair.version {
        return Err(sender_unauthenticated());
    }
    write_authority(pair, approval)?;
    let keys = pins.scoped_keys(
        pair,
        local_installation_id,
        sender_installation_id,
        direction,
    );
    if keys.is_empty() {
        return Err(sender_unauthenticated());
    }
    let payload = write_payload(
        pair.id.as_str(),
        &pair.agreement_ref,
        local_installation_id,
        sender_installation_id,
        direction,
        approval,
        expected_version,
        proof.signed_at_ms,
    );
    verify_any(&keys, &payload, &proof.signature)?;
    if self_approved(pair, approval) {
        return Err(detach_self_approval_forbidden());
    }
    Ok(())
}

pub(crate) fn verify_detach_preflight(
    pins: &DetachPins,
    pair: &InstallationPair,
    local_installation_id: &str,
    sender_installation_id: &str,
    direction: DetachDirection,
    proof: &DetachProof,
    now: i64,
) -> Result<(), BusinessError> {
    if direction_for(pair, local_installation_id, sender_installation_id)? != direction {
        return Err(sender_unauthenticated());
    }
    if pair.state.is_terminal() {
        return Err(sender_unauthenticated());
    }
    require_fresh(proof, now)?;
    agreement_current(pair)?;
    approval_window_current(pair, proof, now)?;
    let keys = pins.scoped_keys(
        pair,
        local_installation_id,
        sender_installation_id,
        direction,
    );
    if keys.is_empty() {
        return Err(sender_unauthenticated());
    }
    let payload = preflight_payload(
        pair.id.as_str(),
        &pair.agreement_ref,
        local_installation_id,
        sender_installation_id,
        direction,
        proof.signed_at_ms,
    );
    verify_any(&keys, &payload, &proof.signature)
}

pub struct DetachSigner {
    seed: [u8; 32],
    local_installation_id: String,
    sender_installation_id: String,
    pair_id: String,
    agreement_ref: String,
    direction: DetachDirection,
}

impl DetachSigner {
    pub fn new(
        local_installation_id: impl Into<String>,
        sender_installation_id: impl Into<String>,
        pair_id: impl Into<String>,
        direction: DetachDirection,
        seed_hex: &str,
    ) -> Result<Self, BusinessError> {
        let local_installation_id = local_installation_id.into();
        let sender_installation_id = sender_installation_id.into();
        let pair_id = pair_id.into();
        if local_installation_id.is_empty()
            || sender_installation_id.is_empty()
            || local_installation_id == sender_installation_id
        {
            return Err(sender_unauthenticated());
        }
        RecordId::new(&pair_id).map_err(|_| sender_unauthenticated())?;
        let bytes = hex::decode(seed_hex).map_err(|_| sender_unauthenticated())?;
        let seed: [u8; 32] = bytes.try_into().map_err(|_| sender_unauthenticated())?;
        if seed.iter().all(|byte| *byte == 0) {
            return Err(sender_unauthenticated());
        }
        Ok(Self {
            seed,
            local_installation_id,
            sender_installation_id,
            pair_id,
            agreement_ref: String::new(),
            direction,
        })
    }

    pub fn with_agreement_ref(mut self, agreement_ref: impl Into<String>) -> Self {
        self.agreement_ref = agreement_ref.into();
        self
    }

    pub fn agreement_ref(&self) -> &str {
        &self.agreement_ref
    }

    pub fn local_installation_id(&self) -> &str {
        &self.local_installation_id
    }

    pub fn sender_installation_id(&self) -> &str {
        &self.sender_installation_id
    }

    pub fn pair_id(&self) -> &str {
        &self.pair_id
    }

    pub fn direction(&self) -> DetachDirection {
        self.direction
    }

    pub fn public_key(&self) -> Result<[u8; 32], BusinessError> {
        public_key_for(&self.seed)
    }

    pub fn write_proof(
        &self,
        approval: &DetachApproval,
        expected_version: i64,
        signed_at_ms: i64,
    ) -> Result<DetachProof, BusinessError> {
        if signed_at_ms <= 0 {
            return Err(sender_unauthenticated());
        }
        approval.validate().map_err(|_| sender_unauthenticated())?;
        let payload = write_payload(
            &self.pair_id,
            &self.agreement_ref,
            &self.local_installation_id,
            &self.sender_installation_id,
            self.direction,
            approval,
            expected_version,
            signed_at_ms,
        );
        Ok(DetachProof {
            signature: sign_seed(&self.seed, &payload)?,
            signed_at_ms,
        })
    }

    pub fn preflight_proof(&self, signed_at_ms: i64) -> Result<DetachProof, BusinessError> {
        if signed_at_ms <= 0 {
            return Err(sender_unauthenticated());
        }
        let payload = preflight_payload(
            &self.pair_id,
            &self.agreement_ref,
            &self.local_installation_id,
            &self.sender_installation_id,
            self.direction,
            signed_at_ms,
        );
        Ok(DetachProof {
            signature: sign_seed(&self.seed, &payload)?,
            signed_at_ms,
        })
    }
}

impl std::fmt::Debug for DetachSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DetachSigner")
            .field("seed", &"<redacted>")
            .field("local_installation_id", &self.local_installation_id)
            .field("sender_installation_id", &self.sender_installation_id)
            .field("pair_id", &self.pair_id)
            .field("agreement_ref", &self.agreement_ref)
            .field("direction", &self.direction)
            .finish()
    }
}

#[cfg(feature = "existing-business")]
fn sign_seed(seed: &[u8; 32], payload: &[u8]) -> Result<Vec<u8>, BusinessError> {
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed)
        .map_err(|_| sender_unauthenticated())?;
    Ok(key_pair.sign(payload).as_ref().to_vec())
}

#[cfg(not(feature = "existing-business"))]
fn sign_seed(_seed: &[u8; 32], _payload: &[u8]) -> Result<Vec<u8>, BusinessError> {
    Err(sender_unauthenticated())
}

#[cfg(feature = "existing-business")]
fn public_key_for(seed: &[u8; 32]) -> Result<[u8; 32], BusinessError> {
    use ring::signature::KeyPair;
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed)
        .map_err(|_| sender_unauthenticated())?;
    let bytes = key_pair.public_key().as_ref();
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes);
    Ok(out)
}

#[cfg(not(feature = "existing-business"))]
fn public_key_for(_seed: &[u8; 32]) -> Result<[u8; 32], BusinessError> {
    Err(sender_unauthenticated())
}

#[cfg(all(test, feature = "existing-business"))]
pub(crate) fn test_public_key(seed: &[u8; 32]) -> [u8; 32] {
    use ring::signature::KeyPair;
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).unwrap();
    let bytes = key_pair.public_key().as_ref();
    let mut out = [0u8; 32];
    out.copy_from_slice(bytes);
    out
}

#[cfg(all(test, feature = "existing-business"))]
pub(crate) fn test_sign(seed: &[u8; 32], payload: &[u8]) -> Vec<u8> {
    let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).unwrap();
    key_pair.sign(payload).as_ref().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{InstallationId, PairState};
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, UserId};

    const NOW: i64 = 1_000_000;
    #[cfg(feature = "existing-business")]
    const SEED_A: [u8; 32] = [11u8; 32];
    #[cfg(feature = "existing-business")]
    const SEED_B: [u8; 32] = [12u8; 32];
    #[cfg(feature = "existing-business")]
    const SEED_C: [u8; 32] = [13u8; 32];

    fn pair(peer_fingerprint: String) -> InstallationPair {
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
            grant_revision: "a".repeat(64),
            state: PairState::Active,
            version: 2,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: Some("person-centre".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-centre").unwrap()),
            proposed_at: 100,
            effective_at: Some(200),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    fn approval() -> DetachApproval {
        DetachApproval {
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-centre".to_owned(),
            centre_approver_user_id: UserId::new("user-centre").unwrap(),
            grant_revision: "a".repeat(64),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
        }
    }

    #[test]
    fn pin_and_proof_construction_rejects_bad_material() {
        let direction = DetachDirection::InitiatorToPeer;
        assert!(
            DetachPin::new(
                "install-b",
                "install-b",
                "pair-1",
                direction,
                &"ab".repeat(32)
            )
            .is_err()
        );
        assert!(DetachPin::new("install-b", "install-a", "", direction, &"ab".repeat(32)).is_err());
        assert!(DetachPin::new("install-b", "install-a", "pair-1", direction, "aa").is_err());
        assert!(
            DetachPin::new(
                "install-b",
                "install-a",
                "pair-1",
                direction,
                &hex::encode([0u8; 32])
            )
            .is_err()
        );
        let pin = DetachPin::new(
            "install-b",
            "install-a",
            "pair-1",
            direction,
            &"ab".repeat(32),
        )
        .unwrap();
        assert!(DetachPins::new(vec![pin.clone(), pin]).is_err());
        assert!(DetachProof::new("ab", NOW).is_err());
        assert!(DetachProof::new(&"ab".repeat(64), 0).is_err());
        assert!(DetachProof::new(&"zz".repeat(64), NOW).is_err());
    }

    #[test]
    fn direction_requires_opposite_pair_sides() {
        let pair = pair("b".repeat(64));
        assert_eq!(
            direction_for(&pair, "install-b", "install-a").unwrap(),
            DetachDirection::InitiatorToPeer
        );
        assert_eq!(
            direction_for(&pair, "install-a", "install-b").unwrap(),
            DetachDirection::PeerToInitiator
        );
        assert!(direction_for(&pair, "install-b", "install-b").is_err());
        assert!(direction_for(&pair, "install-x", "install-a").is_err());
        assert!(direction_for(&pair, "install-b", "install-x").is_err());
    }

    #[test]
    fn proof_headers_round_trip_and_require_both() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::HeaderName::from_static(DETACH_SIGNATURE_HEADER),
            axum::http::HeaderValue::from_str(&"ab".repeat(64)).unwrap(),
        );
        headers.insert(
            axum::http::HeaderName::from_static(DETACH_SIGNED_AT_HEADER),
            axum::http::HeaderValue::from_str("1000000").unwrap(),
        );
        let proof = DetachProof::from_headers(&headers).unwrap();
        assert_eq!(proof.signed_at_ms(), NOW);
        let mut partial = HeaderMap::new();
        partial.insert(
            axum::http::HeaderName::from_static(DETACH_SIGNATURE_HEADER),
            axum::http::HeaderValue::from_str(&"ab".repeat(64)).unwrap(),
        );
        assert!(DetachProof::from_headers(&partial).is_err());
    }

    #[cfg(not(feature = "existing-business"))]
    #[test]
    fn verify_denies_without_ring() {
        let pair = pair("b".repeat(64));
        let pin = DetachPin::new(
            "install-b",
            "install-a",
            "pair-1",
            DetachDirection::InitiatorToPeer,
            &hex::encode([0xabu8; 32]),
        )
        .unwrap();
        let pins = DetachPins::new(vec![pin]).unwrap();
        let proof = DetachProof::new(&hex::encode([7u8; 64]), NOW).unwrap();
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    fn pins_for(
        seed: &[u8; 32],
        local: &str,
        peer: &str,
        direction: DetachDirection,
    ) -> DetachPins {
        let pin = DetachPin::new(
            local,
            peer,
            "pair-1",
            direction,
            &hex::encode(test_public_key(seed)),
        )
        .unwrap();
        DetachPins::new(vec![pin]).unwrap()
    }

    #[cfg(feature = "existing-business")]
    fn signed_write(
        seed: &[u8; 32],
        local: &str,
        sender: &str,
        direction: DetachDirection,
        approval: &DetachApproval,
        expected_version: i64,
        signed_at_ms: i64,
    ) -> DetachProof {
        let payload = write_payload(
            "pair-1",
            "agreement-1",
            local,
            sender,
            direction,
            approval,
            expected_version,
            signed_at_ms,
        );
        DetachProof::new(&hex::encode(test_sign(seed, &payload)), signed_at_ms).unwrap()
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn valid_write_proof_verifies() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn tampered_payload_and_wrong_version_fail() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let mut tampered = approval();
        tampered.manifest_ref = "manifest-2".to_owned();
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &tampered,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                3,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn stale_and_future_proofs_fail() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        for signed_at in [NOW - DETACH_MAX_SKEW_MS - 1, NOW + DETACH_MAX_SKEW_MS + 1] {
            let proof = signed_write(
                &SEED_A,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                signed_at,
            );
            assert!(
                verify_detach_write(
                    &pins,
                    &pair,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &approval(),
                    2,
                    &proof,
                    NOW,
                )
                .is_err()
            );
        }
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn unpinned_and_misscoped_keys_fail() {
        let pair = pair("b".repeat(64));
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &DetachPins::empty(),
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let wrong_key = pins_for(
            &SEED_B,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        assert!(
            verify_detach_write(
                &wrong_key,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let wrong_direction = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::PeerToInitiator,
        );
        assert!(
            verify_detach_write(
                &wrong_direction,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let wrong_audience = pins_for(
            &SEED_A,
            "install-x",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        assert!(
            verify_detach_write(
                &wrong_audience,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn misscoped_direction_and_non_member_sender_fail() {
        let bound = pair(sha256_hex(&test_public_key(&SEED_A)));
        let flipped_pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::PeerToInitiator,
        );
        let flipped = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::PeerToInitiator,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &flipped_pins,
                &bound,
                "install-b",
                "install-a",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &flipped,
                NOW,
            )
            .is_err()
        );
        let outsider_pins = pins_for(
            &SEED_A,
            "install-b",
            "install-x",
            DetachDirection::InitiatorToPeer,
        );
        let outsider = signed_write(
            &SEED_A,
            "install-b",
            "install-x",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &outsider_pins,
                &bound,
                "install-b",
                "install-x",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &outsider,
                NOW,
            )
            .is_err()
        );
        let payload = preflight_payload(
            "pair-1",
            "agreement-1",
            "install-b",
            "install-x",
            DetachDirection::InitiatorToPeer,
            NOW,
        );
        let outsider_preflight =
            DetachProof::new(&hex::encode(test_sign(&SEED_A, &payload)), NOW).unwrap();
        assert!(
            verify_detach_preflight(
                &outsider_pins,
                &bound,
                "install-b",
                "install-x",
                DetachDirection::InitiatorToPeer,
                &outsider_preflight,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn peer_direction_requires_stored_fingerprint_binding() {
        let blinded = pair(sha256_hex(&test_public_key(&SEED_B)));
        let pins = pins_for(
            &SEED_B,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
        );
        let proof = signed_write(
            &SEED_B,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
            &approval(),
            2,
            NOW,
        );
        let bound = pair(sha256_hex(&test_public_key(&SEED_B)));
        assert!(
            verify_detach_write(
                &pins,
                &bound,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
        let mismatched = pins_for(
            &SEED_A,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
        );
        assert!(
            verify_detach_write(
                &mismatched,
                &blinded,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn stale_peer_cannot_authorize_after_detach_or_slug_reuse() {
        let bound_old = pair(sha256_hex(&test_public_key(&SEED_B)));
        let old_pins = pins_for(
            &SEED_B,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
        );
        let stale_write = signed_write(
            &SEED_B,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
            &approval(),
            3,
            NOW,
        );
        let old_preflight_payload = preflight_payload(
            "pair-1",
            "agreement-1",
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
            NOW,
        );
        let stale_preflight = DetachProof::new(
            &hex::encode(test_sign(&SEED_B, &old_preflight_payload)),
            NOW,
        )
        .unwrap();
        assert!(
            verify_detach_preflight(
                &old_pins,
                &bound_old,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &stale_preflight,
                NOW,
            )
            .is_ok()
        );
        let mut detached = bound_old.clone();
        detached.state = PairState::Detached;
        detached.terminal_at = Some(NOW - 10);
        detached.version = 3;
        assert!(
            verify_detach_write(
                &old_pins,
                &detached,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                3,
                &stale_write,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_preflight(
                &old_pins,
                &detached,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &stale_preflight,
                NOW,
            )
            .is_err()
        );
        let mut replacement = pair(sha256_hex(&test_public_key(&SEED_C)));
        replacement.id = RecordId::new("pair-2").unwrap();
        let stale_rescoped = DetachPins::new(vec![
            DetachPin::new(
                "install-a",
                "install-b",
                "pair-2",
                DetachDirection::PeerToInitiator,
                &hex::encode(test_public_key(&SEED_B)),
            )
            .unwrap(),
        ])
        .unwrap();
        let replacement_payload = write_payload(
            "pair-2",
            "agreement-1",
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
            &approval(),
            2,
            NOW,
        );
        let stale_replacement_proof = DetachProof::new(
            &hex::encode(test_sign(&SEED_B, &replacement_payload)),
            NOW,
        )
        .unwrap();
        assert!(
            verify_detach_write(
                &stale_rescoped,
                &replacement,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &stale_replacement_proof,
                NOW,
            )
            .is_err()
        );
        let fresh_pins = DetachPins::new(vec![
            DetachPin::new(
                "install-a",
                "install-b",
                "pair-2",
                DetachDirection::PeerToInitiator,
                &hex::encode(test_public_key(&SEED_C)),
            )
            .unwrap(),
        ])
        .unwrap();
        let fresh_proof = DetachProof::new(
            &hex::encode(test_sign(&SEED_C, &replacement_payload)),
            NOW,
        )
        .unwrap();
        assert!(
            verify_detach_write(
                &fresh_pins,
                &replacement,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &fresh_proof,
                NOW,
            )
            .is_ok()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn preflight_proof_binds_pair_and_sender() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let payload = preflight_payload(
            "pair-1",
            "agreement-1",
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            NOW,
        );
        let proof = DetachProof::new(&hex::encode(test_sign(&SEED_A, &payload)), NOW).unwrap();
        assert!(
            verify_detach_preflight(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &proof,
                NOW,
            )
            .is_ok()
        );
        assert!(
            verify_detach_preflight(
                &pins,
                &pair,
                "install-b",
                "install-x",
                DetachDirection::InitiatorToPeer,
                &proof,
                NOW,
            )
            .is_err()
        );
        let write_proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_preflight(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &write_proof,
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn signer_construction_rejects_bad_scope_and_key() {
        let seed = hex::encode([11u8; 32]);
        assert!(
            DetachSigner::new(
                "install-b",
                "install-b",
                "pair-1",
                DetachDirection::InitiatorToPeer,
                &seed,
            )
            .is_err()
        );
        assert!(
            DetachSigner::new(
                "",
                "install-a",
                "pair-1",
                DetachDirection::InitiatorToPeer,
                &seed,
            )
            .is_err()
        );
        assert!(
            DetachSigner::new(
                "install-b",
                "install-a",
                "",
                DetachDirection::InitiatorToPeer,
                &seed,
            )
            .is_err()
        );
        assert!(
            DetachSigner::new(
                "install-b",
                "install-a",
                "pair-1",
                DetachDirection::InitiatorToPeer,
                &hex::encode([0u8; 32]),
            )
            .is_err()
        );
        assert!(
            DetachSigner::new(
                "install-b",
                "install-a",
                "pair-1",
                DetachDirection::InitiatorToPeer,
                "zz",
            )
            .is_err()
        );
        let signer = DetachSigner::new(
            "install-b",
            "install-a",
            "pair-1",
            DetachDirection::InitiatorToPeer,
            &seed,
        )
        .unwrap();
        assert_eq!(signer.local_installation_id(), "install-b");
        assert_eq!(signer.sender_installation_id(), "install-a");
        assert_eq!(signer.pair_id(), "pair-1");
        assert_eq!(signer.direction(), DetachDirection::InitiatorToPeer);
        assert!(!format!("{:?}", signer).contains(&seed));
        assert!(signer.write_proof(&approval(), 2, 0).is_err());
        assert!(signer.preflight_proof(0).is_err());
    }

    #[cfg(not(feature = "existing-business"))]
    #[test]
    fn signer_denies_without_ring() {
        let signer = DetachSigner::new(
            "install-b",
            "install-a",
            "pair-1",
            DetachDirection::InitiatorToPeer,
            &hex::encode([11u8; 32]),
        )
        .unwrap();
        assert!(signer.public_key().is_err());
        assert!(signer.write_proof(&approval(), 2, NOW).is_err());
        assert!(signer.preflight_proof(NOW).is_err());
    }

    #[cfg(feature = "existing-business")]
    fn signer() -> DetachSigner {
        DetachSigner::new(
            "install-b",
            "install-a",
            "pair-1",
            DetachDirection::InitiatorToPeer,
            &hex::encode(SEED_A),
        )
        .unwrap()
        .with_agreement_ref("agreement-1")
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn signer_write_and_preflight_proofs_verify_and_tamper_fails() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let signer = signer();
        assert_eq!(signer.public_key().unwrap(), test_public_key(&SEED_A));
        let proof = signer.write_proof(&approval(), 2, NOW).unwrap();
        assert_eq!(proof.signed_at_ms(), NOW);
        assert_eq!(proof.signature_hex().len(), 128);
        let mut headers = HeaderMap::new();
        for (name, value) in proof.headers() {
            headers.insert(
                name.parse::<axum::http::HeaderName>().unwrap(),
                axum::http::HeaderValue::from_str(&value).unwrap(),
            );
        }
        assert_eq!(DetachProof::from_headers(&headers).unwrap(), proof);
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
        let mut tampered = approval();
        tampered.manifest_ref = "manifest-2".to_owned();
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &tampered,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                3,
                &proof,
                NOW,
            )
            .is_err()
        );
        let preflight = signer.preflight_proof(NOW).unwrap();
        assert!(
            verify_detach_preflight(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &preflight,
                NOW,
            )
            .is_ok()
        );
        assert!(
            verify_detach_preflight(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &preflight,
                NOW,
            )
            .is_err()
        );
        let foreign = DetachSigner::new(
            "install-x",
            "install-a",
            "pair-1",
            DetachDirection::InitiatorToPeer,
            &hex::encode(SEED_A),
        )
        .unwrap()
        .write_proof(&approval(), 2, NOW)
        .unwrap();
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &foreign,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn unapproved_replacement_signed_proof_fails() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut unapproved = approval();
        unapproved.replacement_sign_in_approved = false;
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &unapproved,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &unapproved,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(signer().write_proof(&unapproved, 2, NOW).is_err());
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn stale_grant_signed_proof_fails() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut stale = approval();
        stale.grant_revision = "b".repeat(64);
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &stale,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &stale,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn conflicting_authority_signed_proofs_fail() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut same_person = approval();
        same_person.centre_approver_person_id = same_person.branch_approver_person_id.clone();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &same_person,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &same_person,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let mut same_ref = approval();
        same_ref.rollback_plan_ref = same_ref.manifest_ref.clone();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &same_ref,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &same_ref,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(signer().write_proof(&same_person, 2, NOW).is_err());
        assert!(signer().write_proof(&same_ref, 2, NOW).is_err());
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn invalid_current_agreement_fails_closed() {
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let payload = preflight_payload(
            "pair-1",
            "agreement-1",
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            NOW,
        );
        let preflight = DetachProof::new(&hex::encode(test_sign(&SEED_A, &payload)), NOW).unwrap();
        for agreement_ref in ["", "agreement 1", "agreement\t1"] {
            let mut current = pair("b".repeat(64));
            current.agreement_ref = agreement_ref.to_owned();
            assert!(
                verify_detach_write(
                    &pins,
                    &current,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &approval(),
                    2,
                    &proof,
                    NOW,
                )
                .is_err()
            );
            assert!(
                verify_detach_preflight(
                    &pins,
                    &current,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &preflight,
                    NOW,
                )
                .is_err()
            );
        }
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn superseded_agreement_rejects_replayed_proof() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let preflight_payload = preflight_payload(
            "pair-1",
            "agreement-1",
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            NOW,
        );
        let preflight =
            DetachProof::new(&hex::encode(test_sign(&SEED_A, &preflight_payload)), NOW).unwrap();
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
        let mut superseded = pair.clone();
        superseded.agreement_ref = "agreement-2".to_owned();
        assert!(
            verify_detach_write(
                &pins,
                &superseded,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_preflight(
                &pins,
                &superseded,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &preflight,
                NOW,
            )
            .is_err()
        );
        let fresh_payload = write_payload(
            "pair-1",
            "agreement-2",
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let fresh =
            DetachProof::new(&hex::encode(test_sign(&SEED_A, &fresh_payload)), NOW).unwrap();
        assert!(
            verify_detach_write(
                &pins,
                &superseded,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &fresh,
                NOW,
            )
            .is_ok()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn initiator_approved_signed_proofs_fail() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut by_person = approval();
        by_person.branch_approver_person_id = pair.initiator_person_id.clone();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &by_person,
            2,
            NOW,
        );
        assert_eq!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &by_person,
                2,
                &proof,
                NOW,
            )
            .unwrap_err()
            .code,
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
        let mut tampered = by_person.clone();
        tampered.manifest_ref = "manifest-2".to_owned();
        assert_eq!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &tampered,
                2,
                &proof,
                NOW,
            )
            .unwrap_err()
            .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut by_branch_user = approval();
        by_branch_user.branch_approver_user_id = pair.initiator_user_id.clone();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &by_branch_user,
            2,
            NOW,
        );
        assert_eq!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &by_branch_user,
                2,
                &proof,
                NOW,
            )
            .unwrap_err()
            .code,
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
        let mut by_centre_person = approval();
        by_centre_person.centre_approver_person_id = pair.initiator_person_id.clone();
        let mut centre_pair = pair.clone();
        centre_pair.peer_approver_person_id = Some(pair.initiator_person_id.clone());
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &by_centre_person,
            2,
            NOW,
        );
        assert_eq!(
            verify_detach_write(
                &pins,
                &centre_pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &by_centre_person,
                2,
                &proof,
                NOW,
            )
            .unwrap_err()
            .code,
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
        let mut by_user = approval();
        by_user.centre_approver_user_id = pair.initiator_user_id.clone();
        let mut centre_pair = pair.clone();
        centre_pair.peer_approver_user_id = Some(pair.initiator_user_id.clone());
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &by_user,
            2,
            NOW,
        );
        assert_eq!(
            verify_detach_write(
                &pins,
                &centre_pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &by_user,
                2,
                &proof,
                NOW,
            )
            .unwrap_err()
            .code,
            "DETACH_SELF_APPROVAL_FORBIDDEN"
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn non_detachable_pair_signed_proof_fails() {
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        for state in [PairState::Proposed, PairState::Revoked, PairState::Detached] {
            let mut current = pair("b".repeat(64));
            current.state = state;
            assert!(
                verify_detach_write(
                    &pins,
                    &current,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &approval(),
                    2,
                    &proof,
                    NOW,
                )
                .is_err()
            );
        }
        let mut suspended = pair("b".repeat(64));
        suspended.state = PairState::Suspended;
        assert!(
            verify_detach_write(
                &pins,
                &suspended,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
        let mut cross_company = pair("b".repeat(64));
        cross_company.peer_company_id = CompanyId::new("company-2").unwrap();
        assert!(
            verify_detach_write(
                &pins,
                &cross_company,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn stale_pair_revision_signed_proof_fails_on_replay() {
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let mut moved = pair("b".repeat(64));
        moved.version = 3;
        assert!(
            verify_detach_write(
                &pins,
                &moved,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn non_preagreed_centre_and_swapped_approvers_fail() {
        let pair = pair("b".repeat(64));
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut other_centre = approval();
        other_centre.centre_approver_person_id = "person-other".to_owned();
        other_centre.centre_approver_user_id = UserId::new("user-other").unwrap();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &other_centre,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &other_centre,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let mut swapped = approval();
        swapped.branch_approver_person_id = "person-centre".to_owned();
        swapped.branch_approver_user_id = UserId::new("user-centre").unwrap();
        swapped.centre_approver_person_id = "person-branch".to_owned();
        swapped.centre_approver_user_id = UserId::new("user-branch").unwrap();
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &swapped,
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &pair,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &swapped,
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn reversed_direction_replay_fails() {
        let bound = pair(sha256_hex(&test_public_key(&SEED_A)));
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        let reverse_pins = pins_for(
            &SEED_A,
            "install-a",
            "install-b",
            DetachDirection::PeerToInitiator,
        );
        assert!(
            verify_detach_write(
                &reverse_pins,
                &bound,
                "install-a",
                "install-b",
                DetachDirection::PeerToInitiator,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        assert!(
            verify_detach_write(
                &reverse_pins,
                &bound,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn predated_and_expired_approval_window_fails() {
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let mut predated = pair("b".repeat(64));
        predated.proposed_at = NOW - 500;
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW - 1000,
        );
        assert!(
            verify_detach_write(
                &pins,
                &predated,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let mut future = pair("b".repeat(64));
        future.proposed_at = NOW + 1;
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW,
        );
        assert!(
            verify_detach_write(
                &pins,
                &future,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_err()
        );
        let mut at_pairing = pair("b".repeat(64));
        at_pairing.proposed_at = NOW - 1000;
        at_pairing.expires_at = Some(NOW + 1000);
        let proof = signed_write(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
            &approval(),
            2,
            NOW - 1000,
        );
        assert!(
            verify_detach_write(
                &pins,
                &at_pairing,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                &proof,
                NOW,
            )
            .is_ok()
        );
        for (expires_at, signed_at) in [(NOW - 2000, NOW), (NOW, NOW), (NOW - 500, NOW - 1000)] {
            let mut expired = pair("b".repeat(64));
            expired.expires_at = Some(expires_at);
            let proof = signed_write(
                &SEED_A,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &approval(),
                2,
                signed_at,
            );
            assert!(
                verify_detach_write(
                    &pins,
                    &expired,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &approval(),
                    2,
                    &proof,
                    NOW,
                )
                .is_err()
            );
        }
    }

    #[cfg(feature = "existing-business")]
    #[test]
    fn preflight_predated_and_expired_window_fails() {
        let pins = pins_for(
            &SEED_A,
            "install-b",
            "install-a",
            DetachDirection::InitiatorToPeer,
        );
        let signed_preflight = |signed_at: i64| {
            let payload = preflight_payload(
                "pair-1",
                "agreement-1",
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                signed_at,
            );
            DetachProof::new(&hex::encode(test_sign(&SEED_A, &payload)), signed_at).unwrap()
        };
        let mut predated = pair("b".repeat(64));
        predated.proposed_at = NOW - 500;
        assert!(
            verify_detach_preflight(
                &pins,
                &predated,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &signed_preflight(NOW - 1000),
                NOW,
            )
            .is_err()
        );
        for expires_at in [NOW - 500, NOW] {
            let mut expired = pair("b".repeat(64));
            expired.expires_at = Some(expires_at);
            assert!(
                verify_detach_preflight(
                    &pins,
                    &expired,
                    "install-b",
                    "install-a",
                    DetachDirection::InitiatorToPeer,
                    &signed_preflight(NOW - 1000),
                    NOW,
                )
                .is_err()
            );
        }
        let mut live = pair("b".repeat(64));
        live.expires_at = Some(NOW + 1000);
        assert!(
            verify_detach_preflight(
                &pins,
                &live,
                "install-b",
                "install-a",
                DetachDirection::InitiatorToPeer,
                &signed_preflight(NOW - 1000),
                NOW,
            )
            .is_ok()
        );
    }
}
