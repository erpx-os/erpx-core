use erpx_identity_access_server::public::field_sharing::{
    InstallationPair, PairState, installation_fingerprint, installation_public_key,
    sign_installation_payload, verify_installation_signature,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, UserId};

use super::{
    PairHandshakeConfirmWire, PairHandshakeDenyWire, PairHandshakeProposeWire, hex64,
    sender_unauthenticated,
};

pub const HANDSHAKE_MAX_SKEW_MS: i64 = 300_000;

const PROPOSE_DOMAIN: &[u8] = b"erpx-pair-handshake-propose-v1";
const CONFIRM_DOMAIN: &[u8] = b"erpx-pair-handshake-confirm-v1";
const DENY_DOMAIN: &[u8] = b"erpx-pair-handshake-deny-v1";

pub fn require_fresh(signed_at_ms: i64, now: i64) -> Result<(), BusinessError> {
    if now <= 0 || signed_at_ms <= 0 {
        return Err(sender_unauthenticated());
    }
    if now.saturating_sub(signed_at_ms).unsigned_abs() > HANDSHAKE_MAX_SKEW_MS as u64 {
        return Err(sender_unauthenticated());
    }
    Ok(())
}

fn text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn code(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn push_field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn push_number(out: &mut Vec<u8>, value: i64) {
    push_field(out, &value.to_be_bytes());
}

pub(crate) fn propose_payload(wire: &PairHandshakeProposeWire) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, PROPOSE_DOMAIN);
    push_field(&mut out, b"pair-handshake-propose");
    push_field(&mut out, wire.pair_id.as_bytes());
    push_field(&mut out, wire.initiator_installation_id.as_bytes());
    push_field(&mut out, wire.initiator_public_key.as_bytes());
    push_field(&mut out, wire.initiator_fingerprint.as_bytes());
    push_field(&mut out, wire.initiator_person_id.as_bytes());
    push_field(&mut out, wire.initiator_user_id.as_bytes());
    push_field(&mut out, wire.peer_installation_id.as_bytes());
    push_field(&mut out, wire.peer_fingerprint.as_bytes());
    push_field(&mut out, wire.holding_id.as_bytes());
    push_field(&mut out, wire.company_id.as_bytes());
    push_field(&mut out, wire.agreement_ref.as_bytes());
    push_field(&mut out, wire.grant_revision.as_bytes());
    push_number(&mut out, wire.proposed_at);
    push_number(&mut out, wire.expires_at);
    push_number(&mut out, wire.signed_at_ms);
    out
}

pub(crate) fn confirm_payload(wire: &PairHandshakeConfirmWire) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, CONFIRM_DOMAIN);
    push_field(&mut out, b"pair-handshake-confirm");
    push_field(&mut out, wire.pair_id.as_bytes());
    push_field(&mut out, wire.approver_person_id.as_bytes());
    push_field(&mut out, wire.approver_user_id.as_bytes());
    push_field(&mut out, wire.peer_installation_id.as_bytes());
    push_field(&mut out, wire.peer_public_key.as_bytes());
    push_field(&mut out, wire.peer_fingerprint.as_bytes());
    push_field(&mut out, wire.holding_id.as_bytes());
    push_field(&mut out, wire.company_id.as_bytes());
    push_field(&mut out, wire.agreement_ref.as_bytes());
    push_field(&mut out, wire.grant_revision.as_bytes());
    push_number(&mut out, wire.pair_version);
    push_number(&mut out, wire.signed_at_ms);
    out
}

pub(crate) fn deny_payload(wire: &PairHandshakeDenyWire) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, DENY_DOMAIN);
    push_field(&mut out, b"pair-handshake-deny");
    push_field(&mut out, wire.pair_id.as_bytes());
    push_field(&mut out, wire.reason_code.as_bytes());
    push_field(&mut out, wire.peer_installation_id.as_bytes());
    push_field(&mut out, wire.peer_public_key.as_bytes());
    push_field(&mut out, wire.peer_fingerprint.as_bytes());
    push_number(&mut out, wire.signed_at_ms);
    out
}

fn verify_bound(
    public_key_hex: &str,
    fingerprint: &str,
    payload: &[u8],
    signature_hex: &str,
) -> Result<(), BusinessError> {
    let public = hex::decode(public_key_hex).map_err(|_| sender_unauthenticated())?;
    let public_key: [u8; 32] = public
        .as_slice()
        .try_into()
        .map_err(|_| sender_unauthenticated())?;
    if hex::encode(public_key) != public_key_hex {
        return Err(sender_unauthenticated());
    }
    if installation_fingerprint(&public_key) != fingerprint {
        return Err(sender_unauthenticated());
    }
    let signature = hex::decode(signature_hex).map_err(|_| sender_unauthenticated())?;
    if signature.len() != 64 || hex::encode(&signature) != signature_hex {
        return Err(sender_unauthenticated());
    }
    if verify_installation_signature(&public_key, payload, &signature) {
        Ok(())
    } else {
        Err(sender_unauthenticated())
    }
}

pub fn verify_propose(wire: &PairHandshakeProposeWire) -> Result<(), BusinessError> {
    if wire.signed_at_ms <= 0
        || wire.proposed_at <= 0
        || wire.expires_at <= wire.proposed_at
        || !text(&wire.pair_id)
        || !text(&wire.initiator_installation_id)
        || !text(&wire.peer_installation_id)
        || wire.initiator_installation_id == wire.peer_installation_id
        || !code(&wire.initiator_person_id)
        || !code(&wire.initiator_user_id)
        || !hex64(&wire.peer_fingerprint)
        || !text(&wire.holding_id)
        || !text(&wire.company_id)
        || !text(&wire.agreement_ref)
        || !hex64(&wire.grant_revision)
    {
        return Err(sender_unauthenticated());
    }
    crate::pair_handshake::require_propose_timing(wire)?;
    verify_bound(
        &wire.initiator_public_key,
        &wire.initiator_fingerprint,
        &propose_payload(wire),
        &wire.signature,
    )
}

pub fn verify_confirm(wire: &PairHandshakeConfirmWire) -> Result<(), BusinessError> {
    if wire.signed_at_ms <= 0
        || wire.pair_version < 1
        || !text(&wire.pair_id)
        || !code(&wire.approver_person_id)
        || !code(&wire.approver_user_id)
        || !text(&wire.peer_installation_id)
        || !text(&wire.holding_id)
        || !text(&wire.company_id)
        || !text(&wire.agreement_ref)
        || !hex64(&wire.grant_revision)
    {
        return Err(sender_unauthenticated());
    }
    verify_bound(
        &wire.peer_public_key,
        &wire.peer_fingerprint,
        &confirm_payload(wire),
        &wire.signature,
    )
}

pub fn verify_confirm_for_pair(
    wire: &PairHandshakeConfirmWire,
    pair: &InstallationPair,
    now: i64,
) -> Result<(), BusinessError> {
    require_fresh(wire.signed_at_ms, now)?;
    verify_confirm(wire)?;
    crate::pair_handshake::require_confirm_matches_pair_at(wire, pair, now)
}

pub fn verify_deny(wire: &PairHandshakeDenyWire) -> Result<(), BusinessError> {
    if wire.signed_at_ms <= 0
        || !text(&wire.pair_id)
        || !code(&wire.reason_code)
        || !text(&wire.peer_installation_id)
    {
        return Err(sender_unauthenticated());
    }
    verify_bound(
        &wire.peer_public_key,
        &wire.peer_fingerprint,
        &deny_payload(wire),
        &wire.signature,
    )
}

#[derive(Clone)]
pub struct HandshakeSigner {
    seed: [u8; 32],
    installation_id: String,
    public_key: [u8; 32],
    holding_id: HoldingId,
    company_id: CompanyId,
}

impl HandshakeSigner {
    pub fn new(
        installation_id: impl Into<String>,
        holding_id: HoldingId,
        company_id: CompanyId,
        seed_hex: &str,
    ) -> Result<Self, BusinessError> {
        let installation_id = installation_id.into();
        let bytes = hex::decode(seed_hex).map_err(|_| sender_unauthenticated())?;
        let seed: [u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| sender_unauthenticated())?;
        Self::from_seed(seed, installation_id, holding_id, company_id)
    }

    pub fn from_seed(
        seed: [u8; 32],
        installation_id: impl Into<String>,
        holding_id: HoldingId,
        company_id: CompanyId,
    ) -> Result<Self, BusinessError> {
        let installation_id = installation_id.into();
        if installation_id.is_empty()
            || installation_id.len() > 200
            || installation_id.chars().any(char::is_control)
        {
            return Err(sender_unauthenticated());
        }
        if seed.iter().all(|byte| *byte == 0) {
            return Err(sender_unauthenticated());
        }
        let public_key =
            installation_public_key(&seed).ok_or_else(sender_unauthenticated)?;
        Ok(Self {
            seed,
            installation_id,
            public_key,
            holding_id,
            company_id,
        })
    }

    pub fn installation_id(&self) -> &str {
        &self.installation_id
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.public_key)
    }

    pub fn fingerprint(&self) -> String {
        installation_fingerprint(&self.public_key)
    }

    pub fn holding_id(&self) -> &HoldingId {
        &self.holding_id
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company_id
    }

    fn sign(&self, payload: &[u8]) -> Result<String, BusinessError> {
        let signature =
            sign_installation_payload(&self.seed, payload).ok_or_else(sender_unauthenticated)?;
        Ok(hex::encode(signature))
    }

    pub fn sign_propose(
        &self,
        wire: &PairHandshakeProposeWire,
    ) -> Result<String, BusinessError> {
        self.sign(&propose_payload(wire))
    }

    pub fn sign_confirm(
        &self,
        wire: &PairHandshakeConfirmWire,
    ) -> Result<String, BusinessError> {
        self.sign(&confirm_payload(wire))
    }

    pub fn sign_deny(&self, wire: &PairHandshakeDenyWire) -> Result<String, BusinessError> {
        self.sign(&deny_payload(wire))
    }

    pub fn confirm_wire(
        &self,
        pair: &InstallationPair,
        approver_person_id: &str,
        approver_user_id: &UserId,
        signed_at_ms: i64,
    ) -> Result<PairHandshakeConfirmWire, BusinessError> {
        if signed_at_ms <= 0
            || !code(approver_person_id)
            || pair.state != PairState::Active
            || pair.version < 1
            || pair.proposed_at <= 0
            || signed_at_ms < pair.proposed_at
            || pair.holding_id != self.holding_id
            || pair.company_id != self.company_id
            || pair.initiator_company_id != pair.company_id
            || pair.peer_company_id != self.company_id
            || pair.peer_installation_id.as_str() != self.installation_id.as_str()
            || approver_person_id == pair.initiator_person_id
            || approver_user_id.as_str() == pair.initiator_user_id.as_str()
            || pair.peer_approver_person_id.as_deref() != Some(approver_person_id)
            || !pair
                .peer_approver_user_id
                .as_ref()
                .is_some_and(|user| user.as_str() == approver_user_id.as_str())
            || pair
                .expires_at
                .is_some_and(|expiry| expiry <= signed_at_ms)
        {
            return Err(sender_unauthenticated());
        }
        let mut wire = PairHandshakeConfirmWire {
            pair_id: pair.id.as_str().to_owned(),
            approver_person_id: approver_person_id.to_owned(),
            approver_user_id: approver_user_id.as_str().to_owned(),
            peer_installation_id: self.installation_id.clone(),
            peer_public_key: self.public_key_hex(),
            peer_fingerprint: self.fingerprint(),
            holding_id: pair.holding_id.as_str().to_owned(),
            company_id: pair.company_id.as_str().to_owned(),
            agreement_ref: pair.agreement_ref.clone(),
            grant_revision: pair.grant_revision.clone(),
            pair_version: pair.version,
            signed_at_ms,
            signature: String::new(),
        };
        wire.signature = self.sign_confirm(&wire)?;
        Ok(wire)
    }

    pub fn deny_wire(
        &self,
        pair_id: &str,
        reason_code: &str,
        signed_at_ms: i64,
    ) -> Result<PairHandshakeDenyWire, BusinessError> {
        if signed_at_ms <= 0 || !text(pair_id) || !code(reason_code) {
            return Err(sender_unauthenticated());
        }
        let mut wire = PairHandshakeDenyWire {
            pair_id: pair_id.to_owned(),
            reason_code: reason_code.to_owned(),
            peer_installation_id: self.installation_id.clone(),
            peer_public_key: self.public_key_hex(),
            peer_fingerprint: self.fingerprint(),
            signed_at_ms,
            signature: String::new(),
        };
        wire.signature = self.sign_deny(&wire)?;
        Ok(wire)
    }
}

impl std::fmt::Debug for HandshakeSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandshakeSigner")
            .field("seed", &"<redacted>")
            .field("installation_id", &self.installation_id)
            .field("holding_id", &self.holding_id)
            .field("company_id", &self.company_id)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::InstallationId;
    use erpx_platform_shared_server::public::RecordId;

    const NOW: i64 = 2_000_000;

    fn peer_signer() -> HandshakeSigner {
        HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn pair(peer_fingerprint: String, active: bool) -> InstallationPair {
        let mut pair = InstallationPair {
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
            state: PairState::Proposed,
            version: 1,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: None,
            peer_approver_user_id: None,
            proposed_at: NOW - 1000,
            effective_at: None,
            expires_at: Some(NOW + 100_000),
            decided_at: None,
            terminal_at: None,
        };
        if active {
            pair.state = PairState::Active;
            pair.version = 2;
            pair.peer_approver_person_id = Some("person-peer".to_owned());
            pair.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        }
        pair
    }

    fn approver() -> UserId {
        UserId::new("user-peer").unwrap()
    }

    #[test]
    fn confirm_wire_mints_pair_bound_wire() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(&pair(peer.fingerprint(), true), "person-peer", &approver(), NOW)
            .unwrap();
        assert_eq!(wire.pair_version, 2);
        assert_eq!(wire.peer_installation_id, "install-b");
        assert_eq!(wire.peer_fingerprint, peer.fingerprint());
        assert_eq!(wire.grant_revision, "a".repeat(64));
        verify_confirm(&wire).unwrap();
        verify_confirm_for_pair(&wire, &pair(peer.fingerprint(), false), NOW).unwrap();
    }

    #[test]
    fn confirm_wire_rejects_wrong_or_unstored_scoped_actor() {
        let peer = peer_signer();
        let active = pair(peer.fingerprint(), true);
        assert!(
            peer.confirm_wire(&active, "person-initiator", &approver(), NOW)
                .is_err()
        );
        assert!(
            peer.confirm_wire(
                &active,
                "person-peer",
                &UserId::new("user-initiator").unwrap(),
                NOW,
            )
            .is_err()
        );
        let mut unstored = active.clone();
        unstored.peer_approver_person_id = None;
        unstored.peer_approver_user_id = None;
        assert!(
            peer.confirm_wire(&unstored, "person-peer", &approver(), NOW)
                .is_err()
        );
        let mut other_actor = active;
        other_actor.peer_approver_person_id = Some("person-other".to_owned());
        assert!(
            peer.confirm_wire(&other_actor, "person-peer", &approver(), NOW)
                .is_err()
        );
    }

    #[test]
    fn confirm_wire_rejects_predated_expired_and_wrong_scope_invitation() {
        let peer = peer_signer();
        let active = pair(peer.fingerprint(), true);
        assert!(
            peer.confirm_wire(&active, "person-peer", &approver(), NOW - 2000)
                .is_err()
        );
        let mut expired = active.clone();
        expired.expires_at = Some(NOW);
        assert!(
            peer.confirm_wire(&expired, "person-peer", &approver(), NOW)
                .is_err()
        );
        let mut wrong_scope = active;
        wrong_scope.initiator_company_id = CompanyId::new("company-2").unwrap();
        assert!(
            peer.confirm_wire(&wrong_scope, "person-peer", &approver(), NOW)
                .is_err()
        );
    }

    #[test]
    fn verify_confirm_for_pair_rejects_wrong_key_self_approval_stale_and_expired() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(&pair(peer.fingerprint(), true), "person-peer", &approver(), NOW)
            .unwrap();
        let proposed = pair(peer.fingerprint(), false);
        verify_confirm_for_pair(&wire, &proposed, NOW).unwrap();

        let wrong_key = HandshakeSigner::from_seed(
            [9u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        let mut claimed = wire.clone();
        claimed.peer_public_key = wrong_key.public_key_hex();
        claimed.peer_fingerprint = wrong_key.fingerprint();
        claimed.signature = wrong_key.sign_confirm(&claimed).unwrap();
        verify_confirm(&claimed).unwrap();
        assert!(verify_confirm_for_pair(&claimed, &proposed, NOW).is_err());

        let mut self_approved = wire.clone();
        self_approved.approver_person_id = "person-initiator".to_owned();
        self_approved.approver_user_id = "user-initiator".to_owned();
        self_approved.signature = peer.sign_confirm(&self_approved).unwrap();
        verify_confirm(&self_approved).unwrap();
        assert!(verify_confirm_for_pair(&self_approved, &proposed, NOW).is_err());

        let mut rotated = proposed.clone();
        rotated.version = 5;
        assert!(verify_confirm_for_pair(&wire, &rotated, NOW).is_err());
        let mut regranted = proposed;
        regranted.grant_revision = "b".repeat(64);
        assert!(verify_confirm_for_pair(&wire, &regranted, NOW).is_err());

        let mut expired = pair(peer.fingerprint(), false);
        expired.expires_at = Some(NOW);
        assert!(verify_confirm_for_pair(&wire, &expired, NOW).is_err());
    }
}
