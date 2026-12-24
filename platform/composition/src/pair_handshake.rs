use crate::pair_command_transport::{
    PairHandshakeConfirmWire, PairHandshakeDenyWire, PairHandshakeProposeWire,
    PairHandshakeReceiptWire, PairInstallationIdentity, PairPeerDestination, handshake_auth,
    handshake_peer_url, hex64, peer_post_json, sender_unauthenticated,
};
use erpx_identity_access_server::public::field_sharing::{
    InstallationPair, InstallationPairRepository, PairState,
    cross_company_forbidden, pair_expired, pair_state_invalid, revoke_installation_pair,
    self_approval_forbidden, transport_invalid,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, UserId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandshakeProposeRequest {
    pub pair_id: String,
    pub peer_installation_id: String,
    pub peer_fingerprint: String,
    pub agreement_ref: String,
    pub grant_revision: String,
    pub proposed_at: i64,
    pub expires_at: i64,
}

pub enum HandshakeProposeOutcome {
    Proposed(PairHandshakeReceiptWire),
    Denied(PairHandshakeDenyWire),
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

fn destination_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_DESTINATION_UNAVAILABLE",
        "The destination installation is unavailable.",
    )
}

fn grant_revision_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH",
        "Both installations must record the same grant revision before activation.",
    )
}

fn pair_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_REVISION_STALE",
        "This installation pair changed. Reload before retrying.",
    )
}

pub fn handshake_identity(signer: &handshake_auth::HandshakeSigner) -> PairInstallationIdentity {
    PairInstallationIdentity {
        installation_id: signer.installation_id().to_owned(),
        fingerprint: signer.fingerprint(),
        public_key: signer.public_key_hex(),
    }
}

fn propose_timing_ok(proposed_at: i64, signed_at_ms: i64, expires_at: i64) -> bool {
    proposed_at > 0 && proposed_at <= signed_at_ms && expires_at > signed_at_ms
}

pub fn require_propose_timing(wire: &PairHandshakeProposeWire) -> Result<(), BusinessError> {
    if propose_timing_ok(wire.proposed_at, wire.signed_at_ms, wire.expires_at) {
        Ok(())
    } else {
        Err(sender_unauthenticated())
    }
}

pub fn require_propose_timing_at(
    wire: &PairHandshakeProposeWire,
    now: i64,
) -> Result<(), BusinessError> {
    if !propose_timing_ok(wire.proposed_at, wire.signed_at_ms, wire.expires_at) {
        return Err(sender_unauthenticated());
    }
    handshake_auth::require_fresh(wire.signed_at_ms, now)?;
    if wire.proposed_at > now {
        return Err(sender_unauthenticated());
    }
    if wire.expires_at <= now {
        return Err(pair_expired());
    }
    Ok(())
}

pub fn build_signed_propose(
    signer: &handshake_auth::HandshakeSigner,
    initiator_person_id: &str,
    initiator_user_id: &UserId,
    request: &HandshakeProposeRequest,
    signed_at_ms: i64,
) -> Result<PairHandshakeProposeWire, BusinessError> {
    if !propose_timing_ok(request.proposed_at, signed_at_ms, request.expires_at)
        || request.pair_id.is_empty()
        || request.peer_installation_id.is_empty()
        || request.peer_installation_id == signer.installation_id()
        || !hex64(&request.peer_fingerprint)
        || request.peer_fingerprint == signer.fingerprint()
        || request.agreement_ref.is_empty()
        || !hex64(&request.grant_revision)
        || initiator_person_id.is_empty()
    {
        return Err(transport_invalid());
    }
    let mut wire = PairHandshakeProposeWire {
        pair_id: request.pair_id.clone(),
        initiator_installation_id: signer.installation_id().to_owned(),
        initiator_public_key: signer.public_key_hex(),
        initiator_fingerprint: signer.fingerprint(),
        initiator_person_id: initiator_person_id.to_owned(),
        initiator_user_id: initiator_user_id.as_str().to_owned(),
        peer_installation_id: request.peer_installation_id.clone(),
        peer_fingerprint: request.peer_fingerprint.clone(),
        holding_id: signer.holding_id().as_str().to_owned(),
        company_id: signer.company_id().as_str().to_owned(),
        agreement_ref: request.agreement_ref.clone(),
        grant_revision: request.grant_revision.clone(),
        proposed_at: request.proposed_at,
        expires_at: request.expires_at,
        signed_at_ms,
        signature: String::new(),
    };
    wire.signature = signer.sign_propose(&wire)?;
    Ok(wire)
}

fn propose_outcome(
    wire: &PairHandshakeProposeWire,
    status: u16,
    bytes: &[u8],
    now: i64,
) -> Result<HandshakeProposeOutcome, BusinessError> {
    if status == 200 {
        let receipt: PairHandshakeReceiptWire =
            serde_json::from_slice(bytes).map_err(|_| destination_unavailable())?;
        let accepted = (receipt.state == PairState::Proposed.as_str() && receipt.version == 1)
            || (receipt.state == PairState::Active.as_str() && receipt.version >= 2);
        if receipt.pair_id != wire.pair_id || !accepted {
            return Err(destination_unavailable());
        }
        return Ok(HandshakeProposeOutcome::Proposed(receipt));
    }
    let deny: PairHandshakeDenyWire =
        serde_json::from_slice(bytes).map_err(|_| destination_unavailable())?;
    if deny.pair_id != wire.pair_id
        || deny.peer_installation_id != wire.peer_installation_id
        || deny.peer_fingerprint != wire.peer_fingerprint
        || deny.signed_at_ms < wire.proposed_at
        || deny.signed_at_ms >= wire.expires_at
        || handshake_auth::require_fresh(deny.signed_at_ms, now).is_err()
        || handshake_auth::verify_deny(&deny).is_err()
    {
        return Err(destination_unavailable());
    }
    Ok(HandshakeProposeOutcome::Denied(deny))
}

pub async fn send_signed_propose(
    destination: &PairPeerDestination,
    signer: &handshake_auth::HandshakeSigner,
    wire: &PairHandshakeProposeWire,
    now: i64,
) -> Result<HandshakeProposeOutcome, BusinessError> {
    destination.validate()?;
    let url = handshake_peer_url(&destination.base_url, "propose")?;
    let identity = handshake_identity(signer);
    let (status, bytes) = peer_post_json(
        &url,
        Some(&identity),
        wire,
        destination.tls_fingerprint.as_deref(),
    )
    .await?;
    propose_outcome(wire, status, &bytes, now)
}

pub async fn send_signed_confirmation(
    destination: &PairPeerDestination,
    signer: &handshake_auth::HandshakeSigner,
    wire: &PairHandshakeConfirmWire,
) -> Result<PairHandshakeReceiptWire, BusinessError> {
    destination.validate()?;
    let url = handshake_peer_url(&destination.base_url, "confirm")?;
    let identity = handshake_identity(signer);
    let (status, bytes) = peer_post_json(
        &url,
        Some(&identity),
        wire,
        destination.tls_fingerprint.as_deref(),
    )
    .await?;
    confirm_outcome(wire, status, &bytes)
}

fn confirm_outcome(
    wire: &PairHandshakeConfirmWire,
    status: u16,
    bytes: &[u8],
) -> Result<PairHandshakeReceiptWire, BusinessError> {
    if status != 200 {
        return Err(destination_unavailable());
    }
    let receipt: PairHandshakeReceiptWire =
        serde_json::from_slice(bytes).map_err(|_| destination_unavailable())?;
    if receipt.pair_id != wire.pair_id
        || receipt.state != PairState::Active.as_str()
        || receipt.version != wire.pair_version
    {
        return Err(destination_unavailable());
    }
    Ok(receipt)
}

pub async fn apply_signed_deny<R>(
    repository: &mut R,
    deny: &PairHandshakeDenyWire,
    now: i64,
) -> Result<InstallationPair, R::Error>
where
    R: InstallationPairRepository,
{
    if let Err(error) = handshake_auth::require_fresh(deny.signed_at_ms, now) {
        return Err(error.into());
    }
    let pair = match repository.load_pair(deny.pair_id.as_str()).await? {
        Some(pair) => pair,
        None => return Err(pair_not_found().into()),
    };
    if deny.peer_installation_id != pair.peer_installation_id.as_str()
        || deny.peer_fingerprint != pair.peer_fingerprint
    {
        return Err(sender_unauthenticated().into());
    }
    if let Err(error) = handshake_auth::verify_deny(deny) {
        return Err(error.into());
    }
    if pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
    {
        return Err(cross_company_forbidden().into());
    }
    if pair.proposed_at <= 0
        || pair.proposed_at > now
        || deny.signed_at_ms < pair.proposed_at
    {
        return Err(sender_unauthenticated().into());
    }
    if pair
        .expires_at
        .is_some_and(|expiry| expiry <= now || expiry <= deny.signed_at_ms)
    {
        return Err(pair_expired().into());
    }
    if pair.state != PairState::Proposed {
        return Err(pair_state_invalid().into());
    }
    if pair.version != 1 || pair.terminal_at.is_some() {
        return Err(pair_state_invalid().into());
    }
    revoke_installation_pair(repository, deny.pair_id.as_str(), pair.version, now).await
}

pub fn require_confirm_matches_pair_at(
    wire: &PairHandshakeConfirmWire,
    pair: &InstallationPair,
    now: i64,
) -> Result<(), BusinessError> {
    if wire.pair_id != pair.id.as_str() {
        return Err(sender_unauthenticated());
    }
    if wire.peer_installation_id != pair.peer_installation_id.as_str()
        || wire.peer_fingerprint != pair.peer_fingerprint
    {
        return Err(sender_unauthenticated());
    }
    if wire.signed_at_ms <= 0
        || wire.signed_at_ms < pair.proposed_at
        || wire.approver_person_id.is_empty()
        || wire.approver_user_id.is_empty()
    {
        return Err(sender_unauthenticated());
    }
    if pair.proposed_at <= 0 || pair.proposed_at > now {
        return Err(sender_unauthenticated());
    }
    handshake_auth::require_fresh(wire.signed_at_ms, now)?;
    if wire.holding_id != pair.holding_id.as_str()
        || wire.company_id != pair.company_id.as_str()
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
    {
        return Err(cross_company_forbidden());
    }
    if wire.agreement_ref != pair.agreement_ref {
        return Err(pair_state_invalid());
    }
    if pair
        .expires_at
        .is_some_and(|expiry| expiry <= now || expiry <= wire.signed_at_ms)
    {
        return Err(pair_expired());
    }
    if wire.approver_person_id == pair.initiator_person_id
        || wire.approver_user_id == pair.initiator_user_id.as_str()
    {
        return Err(self_approval_forbidden());
    }
    if wire.grant_revision != pair.grant_revision {
        return Err(grant_revision_mismatch());
    }
    if pair.version < 1 {
        return Err(pair_state_invalid());
    }
    if pair.terminal_at.is_some() {
        return Err(pair_state_invalid());
    }
    if pair.state == PairState::Proposed && pair.version != 1 {
        return Err(pair_state_invalid());
    }
    if pair.state == PairState::Active && pair.version < 2 {
        return Err(pair_state_invalid());
    }
    let expected_version = match pair.state {
        PairState::Proposed => pair.version.saturating_add(1),
        PairState::Active => pair.version,
        _ => return Err(pair_state_invalid()),
    };
    if wire.pair_version != expected_version {
        return Err(if wire.pair_version < expected_version {
            pair_revision_stale()
        } else {
            pair_state_invalid()
        });
    }
    if pair.state == PairState::Active
        || pair.peer_approver_person_id.is_some()
        || pair.peer_approver_user_id.is_some()
    {
        let assigned = pair.peer_approver_person_id.as_deref()
            == Some(wire.approver_person_id.as_str())
            && pair
                .peer_approver_user_id
                .as_ref()
                .is_some_and(|user| user.as_str() == wire.approver_user_id.as_str());
        if !assigned {
            return Err(
                if pair.peer_approver_person_id.is_some() || pair.peer_approver_user_id.is_some() {
                    sender_unauthenticated()
                } else {
                    pair_state_invalid()
                },
            );
        }
    }
    Ok(())
}

pub fn require_propose_matches_pair_at(
    wire: &PairHandshakeProposeWire,
    pair: &InstallationPair,
    now: i64,
) -> Result<(), BusinessError> {
    if wire.pair_id != pair.id.as_str() {
        return Err(sender_unauthenticated());
    }
    if wire.peer_installation_id != pair.peer_installation_id.as_str()
        || wire.initiator_installation_id != pair.initiator_installation_id.as_str()
        || wire.initiator_fingerprint != pair.peer_fingerprint
        || wire.peer_fingerprint == wire.initiator_fingerprint
        || wire.peer_installation_id == wire.initiator_installation_id
        || !hex64(&wire.peer_fingerprint)
    {
        return Err(sender_unauthenticated());
    }
    require_propose_timing_at(wire, now)?;
    if wire.holding_id != pair.holding_id.as_str()
        || wire.company_id != pair.company_id.as_str()
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
    {
        return Err(cross_company_forbidden());
    }
    if pair.terminal_at.is_some() {
        return Err(pair_state_invalid());
    }
    match pair.state {
        PairState::Proposed => {
            if pair.version != 1 {
                return Err(pair_state_invalid());
            }
        }
        PairState::Active => {
            if pair.version < 2 {
                return Err(pair_state_invalid());
            }
            let approved = pair
                .peer_approver_person_id
                .as_deref()
                .is_some_and(|person| {
                    !person.is_empty() && person != pair.initiator_person_id
                })
                && pair.peer_approver_user_id.as_ref().is_some_and(|user| {
                    user.as_str() != pair.initiator_user_id.as_str()
                })
                && pair.effective_at.is_some_and(|at| at > 0)
                && pair.decided_at.is_some_and(|at| at > 0);
            if !approved {
                return Err(pair_state_invalid());
            }
        }
        _ => return Err(pair_state_invalid()),
    }
    if wire.agreement_ref != pair.agreement_ref {
        return Err(pair_state_invalid());
    }
    if wire.grant_revision != pair.grant_revision {
        return Err(grant_revision_mismatch());
    }
    if wire.initiator_person_id != pair.initiator_person_id
        || wire.initiator_user_id != pair.initiator_user_id.as_str()
    {
        return Err(pair_state_invalid());
    }
    if wire.proposed_at != pair.proposed_at || pair.expires_at != Some(wire.expires_at) {
        return Err(pair_state_invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        FieldSharingError, FieldSharingPolicy, InstallationId, PairFuture, PairState,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId};

    const NOW: i64 = 2_000_000;

    fn initiator_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [3u8; 32],
            "install-a",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn peer_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn proposed_pair(peer_fingerprint: String) -> InstallationPair {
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
        }
    }

    fn active_pair(peer_fingerprint: String) -> InstallationPair {
        let mut pair = proposed_pair(peer_fingerprint);
        pair.state = PairState::Active;
        pair.version = 2;
        pair.peer_approver_person_id = Some("person-peer".to_owned());
        pair.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        pair
    }

    #[derive(Default)]
    struct FakeRepo {
        pair: Option<InstallationPair>,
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
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn save_pair<'a>(
            &'a mut self,
            pair: &'a InstallationPair,
        ) -> PairFuture<'a, InstallationPair, Self::Error> {
            Box::pin(async move {
                self.pair = Some(pair.clone());
                Ok(pair.clone())
            })
        }
    }

    fn propose_request(peer: &handshake_auth::HandshakeSigner) -> HandshakeProposeRequest {
        HandshakeProposeRequest {
            pair_id: "pair-1".to_owned(),
            peer_installation_id: peer.installation_id().to_owned(),
            peer_fingerprint: peer.fingerprint(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: "a".repeat(64),
            proposed_at: NOW - 1000,
            expires_at: NOW + 100_000,
        }
    }

    #[test]
    fn built_propose_verifies_and_tampering_is_denied() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        handshake_auth::verify_propose(&wire).unwrap();
        let mut tampered = wire.clone();
        tampered.agreement_ref = "agreement-2".to_owned();
        assert!(handshake_auth::verify_propose(&tampered).is_err());
    }

    #[tokio::test]
    async fn signed_deny_revokes_initiator_proposal() {
        let peer = peer_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        let revoked = apply_signed_deny(&mut repo, &deny, NOW).await.unwrap();
        assert_eq!(revoked.state, PairState::Revoked);
        assert_eq!(revoked.version, 2);
    }

    #[tokio::test]
    async fn unverifiable_deny_leaves_proposal_proposed() {
        let peer = peer_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let mut deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        deny.reason_code = "INSTALLATION_PAIR_EXPIRED".to_owned();
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        assert_eq!(
            repo.pair.as_ref().unwrap().state,
            PairState::Proposed
        );
    }

    #[tokio::test]
    async fn signed_deny_cannot_revoke_active_pair() {
        let peer = peer_signer();
        let mut repo = FakeRepo {
            pair: Some(active_pair(peer.fingerprint())),
        };
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Active);
        assert_eq!(stored.version, 2);
    }

    #[tokio::test]
    async fn signed_deny_replay_after_revoke_refused() {
        let peer = peer_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        apply_signed_deny(&mut repo, &deny, NOW).await.unwrap();
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Revoked);
        assert_eq!(stored.version, 2);
    }

    #[tokio::test]
    async fn signed_deny_same_key_wrong_installation_refused() {
        let peer = peer_signer();
        let impostor = handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-z",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let deny = impostor
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        handshake_auth::verify_deny(&deny).unwrap();
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
    }

    #[tokio::test]
    async fn stale_signed_deny_refused() {
        let peer = peer_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let deny = peer
            .deny_wire(
                "pair-1",
                "PAIR_SENDER_UNAUTHENTICATED",
                NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS - 1,
            )
            .unwrap();
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
    }

    #[tokio::test]
    async fn signed_deny_replay_after_expiry_refused() {
        let peer = peer_signer();
        let mut pair = proposed_pair(peer.fingerprint());
        pair.expires_at = Some(NOW + 1_000);
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        let mut before_expiry = FakeRepo {
            pair: Some(pair.clone()),
        };
        let revoked = apply_signed_deny(&mut before_expiry, &deny, NOW + 999)
            .await
            .unwrap();
        assert_eq!(revoked.state, PairState::Revoked);
        let mut at_expiry = FakeRepo { pair: Some(pair) };
        assert!(apply_signed_deny(&mut at_expiry, &deny, NOW + 1_000)
            .await
            .is_err());
        let stored = at_expiry.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 1);
    }

    #[tokio::test]
    async fn signed_deny_before_proposal_and_cross_company_pair_refused() {
        let peer = peer_signer();
        let pair = proposed_pair(peer.fingerprint());
        let pre_proposal = peer
            .deny_wire(
                "pair-1",
                "PAIR_SENDER_UNAUTHENTICATED",
                pair.proposed_at - 1,
            )
            .unwrap();
        let mut repo = FakeRepo {
            pair: Some(pair.clone()),
        };
        assert!(apply_signed_deny(&mut repo, &pre_proposal, NOW).await.is_err());
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        let mut corrupt = pair;
        corrupt.peer_company_id = CompanyId::new("company-2").unwrap();
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        let mut repo = FakeRepo { pair: Some(corrupt) };
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 1);
    }

    #[test]
    fn build_signed_propose_rejects_self_peer_expired_at_signing_and_bad_peer_fingerprint() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let user = UserId::new("user-initiator").unwrap();
        let mut self_peer = propose_request(&peer);
        self_peer.peer_installation_id = initiator.installation_id().to_owned();
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &self_peer, NOW).is_err()
        );
        let mut expired = propose_request(&peer);
        expired.expires_at = NOW;
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &expired, NOW).is_err()
        );
        let mut bad_fingerprint = propose_request(&peer);
        bad_fingerprint.peer_fingerprint = "not-hex".to_owned();
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &bad_fingerprint, NOW)
                .is_err()
        );
    }

    #[test]
    fn verify_propose_rejects_resigned_nonsense_window_self_peer_and_bad_peer_fingerprint() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let mut window = wire.clone();
        window.expires_at = window.proposed_at;
        window.signature = initiator.sign_propose(&window).unwrap();
        assert!(handshake_auth::verify_propose(&window).is_err());
        let mut self_peer = wire.clone();
        self_peer.peer_installation_id = self_peer.initiator_installation_id.clone();
        self_peer.signature = initiator.sign_propose(&self_peer).unwrap();
        assert!(handshake_auth::verify_propose(&self_peer).is_err());
        let mut bad_fingerprint = wire.clone();
        bad_fingerprint.peer_fingerprint = "not-hex".to_owned();
        bad_fingerprint.signature = initiator.sign_propose(&bad_fingerprint).unwrap();
        assert!(handshake_auth::verify_propose(&bad_fingerprint).is_err());
    }

    #[test]
    fn verify_rejects_noncanonical_uppercase_signature() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let upper = wire.signature.to_uppercase();
        assert_ne!(upper, wire.signature);
        let mut mutated = wire;
        mutated.signature = upper;
        assert!(handshake_auth::verify_propose(&mutated).is_err());
    }

    #[test]
    fn confirm_wire_requires_active_pair_for_this_peer_and_verify_rejects_zero_version() {
        let peer = peer_signer();
        let approver = UserId::new("user-peer").unwrap();
        assert!(
            peer.confirm_wire(&proposed_pair(peer.fingerprint()), "person-peer", &approver, NOW)
                .is_err()
        );
        let mut wrong_peer = active_pair(peer.fingerprint());
        wrong_peer.peer_installation_id = InstallationId::new("install-z").unwrap();
        assert!(peer.confirm_wire(&wrong_peer, "person-peer", &approver, NOW).is_err());
        let wire = peer
            .confirm_wire(&active_pair(peer.fingerprint()), "person-peer", &approver, NOW)
            .unwrap();
        handshake_auth::verify_confirm(&wire).unwrap();
        let mut zero_version = wire.clone();
        zero_version.pair_version = 0;
        zero_version.signature = peer.sign_confirm(&zero_version).unwrap();
        assert!(handshake_auth::verify_confirm(&zero_version).is_err());
        let mut no_approver = wire;
        no_approver.approver_person_id = String::new();
        no_approver.signature = peer.sign_confirm(&no_approver).unwrap();
        assert!(handshake_auth::verify_confirm(&no_approver).is_err());
    }

    #[test]
    fn verify_deny_rejects_signed_empty_reason() {
        let peer = peer_signer();
        let mut deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        deny.reason_code = String::new();
        deny.signature = peer.sign_deny(&deny).unwrap();
        assert!(handshake_auth::verify_deny(&deny).is_err());
    }

    #[test]
    fn build_signed_propose_timing_bounds_are_deterministic() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let user = UserId::new("user-initiator").unwrap();
        let mut at_signing = propose_request(&peer);
        at_signing.proposed_at = NOW;
        at_signing.expires_at = NOW + 1;
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &at_signing, NOW).is_ok()
        );
        let mut future = propose_request(&peer);
        future.proposed_at = NOW + 1;
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &future, NOW).is_err()
        );
        let mut expired_at_signing = propose_request(&peer);
        expired_at_signing.expires_at = NOW - 500;
        assert!(
            build_signed_propose(&initiator, "person-initiator", &user, &expired_at_signing, NOW)
                .is_err()
        );
    }

    #[test]
    fn propose_timing_rejects_resigned_future_proposal_and_expiry_at_signing() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        require_propose_timing(&wire).unwrap();
        let mut future = wire.clone();
        future.proposed_at = NOW + 1;
        future.signature = initiator.sign_propose(&future).unwrap();
        assert!(handshake_auth::verify_propose(&future).is_err());
        assert!(require_propose_timing(&future).is_err());
        let mut expired = wire.clone();
        expired.expires_at = NOW - 500;
        expired.signature = initiator.sign_propose(&expired).unwrap();
        assert!(handshake_auth::verify_propose(&expired).is_err());
        assert!(require_propose_timing(&expired).is_err());
        let mut at_signing = wire;
        at_signing.proposed_at = NOW;
        at_signing.expires_at = NOW + 1;
        at_signing.signature = initiator.sign_propose(&at_signing).unwrap();
        handshake_auth::verify_propose(&at_signing).unwrap();
        require_propose_timing(&at_signing).unwrap();
    }

    #[test]
    fn confirm_wire_rejects_signer_outside_pair_scope_and_bad_version() {
        let peer = peer_signer();
        let approver = UserId::new("user-peer").unwrap();
        let active = active_pair(peer.fingerprint());
        let wrong_holding = handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-2").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        assert!(
            wrong_holding
                .confirm_wire(&active, "person-peer", &approver, NOW)
                .is_err()
        );
        let wrong_company = handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-2").unwrap(),
        )
        .unwrap();
        assert!(
            wrong_company
                .confirm_wire(&active, "person-peer", &approver, NOW)
                .is_err()
        );
        let mut corrupt_peer_company = active.clone();
        corrupt_peer_company.peer_company_id = CompanyId::new("company-2").unwrap();
        assert!(
            peer.confirm_wire(&corrupt_peer_company, "person-peer", &approver, NOW)
                .is_err()
        );
        let mut zero_version = active;
        zero_version.version = 0;
        assert!(
            peer.confirm_wire(&zero_version, "person-peer", &approver, NOW)
                .is_err()
        );
    }

    #[test]
    fn confirm_wire_replay_on_same_active_pair_is_idempotent() {
        let peer = peer_signer();
        let approver = UserId::new("user-peer").unwrap();
        let first = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &approver,
                NOW,
            )
            .unwrap();
        let replay = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &approver,
                NOW,
            )
            .unwrap();
        assert_eq!(first, replay);
        assert_eq!(first.pair_version, 2);
        assert_eq!(first.holding_id, "holding-1");
        assert_eq!(first.company_id, "company-1");
    }

    #[test]
    fn confirm_matches_pair_accepts_activation_and_valid_replay() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        require_confirm_matches_pair_at(&wire, &proposed_pair(peer.fingerprint()), NOW).unwrap();
        require_confirm_matches_pair_at(&wire, &active_pair(peer.fingerprint()), NOW).unwrap();
    }

    #[test]
    fn confirm_matches_pair_rechecks_stored_assignment_on_proposed_pair() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        handshake_auth::verify_confirm(&wire).unwrap();
        let mut assigned = proposed_pair(peer.fingerprint());
        assigned.peer_approver_person_id = Some("person-peer".to_owned());
        assigned.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        require_confirm_matches_pair_at(&wire, &assigned, NOW).unwrap();
        let mut other_person = wire.clone();
        other_person.approver_person_id = "person-other".to_owned();
        other_person.signature = peer.sign_confirm(&other_person).unwrap();
        handshake_auth::verify_confirm(&other_person).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&other_person, &assigned, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut other_user = wire.clone();
        other_user.approver_user_id = "user-other".to_owned();
        other_user.signature = peer.sign_confirm(&other_user).unwrap();
        handshake_auth::verify_confirm(&other_user).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&other_user, &assigned, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut partial_person = proposed_pair(peer.fingerprint());
        partial_person.peer_approver_person_id = Some("person-peer".to_owned());
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &partial_person, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut partial_user = proposed_pair(peer.fingerprint());
        partial_user.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &partial_user, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut active_unassigned = active_pair(peer.fingerprint());
        active_unassigned.peer_approver_person_id = None;
        active_unassigned.peer_approver_user_id = None;
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &active_unassigned, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        require_confirm_matches_pair_at(&wire, &proposed_pair(peer.fingerprint()), NOW).unwrap();
    }

    #[test]
    fn confirm_matches_pair_rejects_resigned_scope_version_and_replay_mismatch() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let active = active_pair(peer.fingerprint());
        let resign = |wire: &mut PairHandshakeConfirmWire| {
            wire.signature = peer.sign_confirm(wire).unwrap();
        };
        let mut holding = wire.clone();
        holding.holding_id = "holding-2".to_owned();
        resign(&mut holding);
        assert_eq!(
            require_confirm_matches_pair_at(&holding, &proposed, NOW)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut company = wire.clone();
        company.company_id = "company-2".to_owned();
        resign(&mut company);
        assert_eq!(
            require_confirm_matches_pair_at(&company, &proposed, NOW)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut fingerprint = wire.clone();
        fingerprint.peer_fingerprint = "b".repeat(64);
        resign(&mut fingerprint);
        assert_eq!(
            require_confirm_matches_pair_at(&fingerprint, &proposed, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        for version in [1, 99] {
            let mut stale = wire.clone();
            stale.pair_version = version;
            resign(&mut stale);
            assert!(require_confirm_matches_pair_at(&stale, &proposed, NOW).is_err());
            assert!(require_confirm_matches_pair_at(&stale, &active, NOW).is_err());
        }
        let mut grant = wire.clone();
        grant.grant_revision = "b".repeat(64);
        resign(&mut grant);
        assert!(require_confirm_matches_pair_at(&grant, &proposed, NOW).is_err());
        assert!(require_confirm_matches_pair_at(&grant, &active, NOW).is_err());
        let mut approver = wire.clone();
        approver.approver_person_id = "person-other".to_owned();
        resign(&mut approver);
        assert!(require_confirm_matches_pair_at(&approver, &active, NOW).is_err());
        let mut revoked = proposed.clone();
        revoked.state = PairState::Revoked;
        revoked.version = 2;
        assert!(require_confirm_matches_pair_at(&wire, &revoked, NOW).is_err());
        assert_eq!(proposed.version, 1);
        assert_eq!(active.version, 2);
    }

    #[test]
    fn build_signed_propose_rejects_self_fingerprint_as_peer() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let user = UserId::new("user-initiator").unwrap();
        let mut alias = propose_request(&peer);
        alias.peer_fingerprint = initiator.fingerprint();
        assert!(build_signed_propose(&initiator, "person-initiator", &user, &alias, NOW).is_err());
    }

    #[test]
    fn confirm_matches_pair_rejects_wrong_pair_and_incoherent_company_pair() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let active = active_pair(peer.fingerprint());
        let mut wrong_pair = wire.clone();
        wrong_pair.pair_id = "pair-2".to_owned();
        wrong_pair.signature = peer.sign_confirm(&wrong_pair).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&wrong_pair, &proposed, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        assert_eq!(
            require_confirm_matches_pair_at(&wrong_pair, &active, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut corrupt_peer = active.clone();
        corrupt_peer.peer_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &corrupt_peer, NOW)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut corrupt_initiator = proposed.clone();
        corrupt_initiator.initiator_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &corrupt_initiator, NOW)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
    }

    #[test]
    fn confirm_matches_pair_rejects_replay_of_changed_agreement() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let mut changed_wire = wire.clone();
        changed_wire.agreement_ref = "agreement-2".to_owned();
        changed_wire.signature = peer.sign_confirm(&changed_wire).unwrap();
        for pair in [
            proposed_pair(peer.fingerprint()),
            active_pair(peer.fingerprint()),
        ] {
            assert_eq!(
                require_confirm_matches_pair_at(&changed_wire, &pair, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_STATE_INVALID"
            );
        }
        let mut changed_pair = active_pair(peer.fingerprint());
        changed_pair.agreement_ref = "agreement-2".to_owned();
        assert!(require_confirm_matches_pair_at(&wire, &changed_pair, NOW).is_err());
    }

    #[test]
    fn confirm_matches_pair_rejects_expired_at_signing() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        for expiry in [NOW - 1, NOW] {
            let mut proposed = proposed_pair(peer.fingerprint());
            proposed.expires_at = Some(expiry);
            assert_eq!(
                require_confirm_matches_pair_at(&wire, &proposed, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_EXPIRED"
            );
            let mut active = active_pair(peer.fingerprint());
            active.expires_at = Some(expiry);
            assert!(require_confirm_matches_pair_at(&wire, &active, NOW).is_err());
        }
        let mut proposed = proposed_pair(peer.fingerprint());
        proposed.expires_at = Some(NOW + 1);
        require_confirm_matches_pair_at(&wire, &proposed, NOW).unwrap();
        let mut active = active_pair(peer.fingerprint());
        active.expires_at = Some(NOW + 1);
        require_confirm_matches_pair_at(&wire, &active, NOW).unwrap();
    }

    #[test]
    fn confirm_matches_pair_rejects_signed_after_expiry() {
        let peer = peer_signer();
        let mut wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        wire.signed_at_ms = NOW + 1_000;
        wire.signature = peer.sign_confirm(&wire).unwrap();
        for expiry in [NOW + 999, NOW + 1_000] {
            let mut proposed = proposed_pair(peer.fingerprint());
            proposed.expires_at = Some(expiry);
            assert_eq!(
                require_confirm_matches_pair_at(&wire, &proposed, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_EXPIRED"
            );
            let mut active = active_pair(peer.fingerprint());
            active.expires_at = Some(expiry);
            assert_eq!(
                require_confirm_matches_pair_at(&wire, &active, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_EXPIRED"
            );
        }
        let mut proposed = proposed_pair(peer.fingerprint());
        proposed.expires_at = Some(NOW + 1_001);
        require_confirm_matches_pair_at(&wire, &proposed, NOW).unwrap();
        let mut active = active_pair(peer.fingerprint());
        active.expires_at = Some(NOW + 1_001);
        require_confirm_matches_pair_at(&wire, &active, NOW).unwrap();
    }

    #[test]
    fn confirm_matches_pair_rejects_stale_grant_revision_and_version_with_typed_codes() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let active = active_pair(peer.fingerprint());
        let mut grant = wire.clone();
        grant.grant_revision = "b".repeat(64);
        grant.signature = peer.sign_confirm(&grant).unwrap();
        for pair in [&proposed, &active] {
            assert_eq!(
                require_confirm_matches_pair_at(&grant, pair, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH"
            );
        }
        let mut stale = wire.clone();
        stale.pair_version = 1;
        stale.signature = peer.sign_confirm(&stale).unwrap();
        for pair in [&proposed, &active] {
            assert_eq!(
                require_confirm_matches_pair_at(&stale, pair, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_REVISION_STALE"
            );
        }
        let mut future = wire;
        future.pair_version = 99;
        future.signature = peer.sign_confirm(&future).unwrap();
        for pair in [&proposed, &active] {
            assert_eq!(
                require_confirm_matches_pair_at(&future, pair, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_STATE_INVALID"
            );
        }
    }

    #[test]
    fn confirm_matches_pair_rejects_self_approval() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let mut person = wire.clone();
        person.approver_person_id = proposed.initiator_person_id.clone();
        person.signature = peer.sign_confirm(&person).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&person, &proposed, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN"
        );
        let mut user = wire.clone();
        user.approver_user_id = proposed.initiator_user_id.as_str().to_owned();
        user.signature = peer.sign_confirm(&user).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&user, &proposed, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_SELF_APPROVAL_FORBIDDEN"
        );
    }

    #[test]
    fn confirm_matches_pair_rejects_pre_proposal_and_empty_approver_approval() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let active = active_pair(peer.fingerprint());
        let mut pre_proposal = wire.clone();
        pre_proposal.signed_at_ms = proposed.proposed_at - 1;
        pre_proposal.signature = peer.sign_confirm(&pre_proposal).unwrap();
        for pair in [&proposed, &active] {
            assert_eq!(
                require_confirm_matches_pair_at(&pre_proposal, pair, NOW)
                    .unwrap_err()
                    .code,
                "PAIR_SENDER_UNAUTHENTICATED"
            );
        }
        let mut boundary = wire.clone();
        boundary.signed_at_ms = proposed.proposed_at;
        boundary.signature = peer.sign_confirm(&boundary).unwrap();
        require_confirm_matches_pair_at(&boundary, &proposed, NOW).unwrap();
        require_confirm_matches_pair_at(&boundary, &active, NOW).unwrap();
        let mut no_person = wire.clone();
        no_person.approver_person_id = String::new();
        no_person.signature = peer.sign_confirm(&no_person).unwrap();
        let mut no_user = wire.clone();
        no_user.approver_user_id = String::new();
        no_user.signature = peer.sign_confirm(&no_user).unwrap();
        for empty in [&no_person, &no_user] {
            assert_eq!(
                require_confirm_matches_pair_at(empty, &proposed, NOW)
                    .unwrap_err()
                    .code,
                "PAIR_SENDER_UNAUTHENTICATED"
            );
            assert!(require_confirm_matches_pair_at(empty, &active, NOW).is_err());
        }
    }

    #[test]
    fn confirm_matches_pair_rejects_replay_of_prior_success_across_org_and_expiry() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        handshake_auth::verify_confirm(&wire).unwrap();
        require_confirm_matches_pair_at(&wire, &proposed_pair(peer.fingerprint()), NOW).unwrap();
        require_confirm_matches_pair_at(&wire, &active_pair(peer.fingerprint()), NOW).unwrap();
        let fingerprint = peer.fingerprint();
        let mut other_org = [
            proposed_pair(fingerprint.clone()),
            active_pair(fingerprint.clone()),
        ];
        for pair in &mut other_org {
            pair.holding_id = HoldingId::new("holding-2").unwrap();
            pair.company_id = CompanyId::new("company-2").unwrap();
            pair.initiator_company_id = CompanyId::new("company-2").unwrap();
            pair.peer_company_id = CompanyId::new("company-2").unwrap();
        }
        let mut other_holding = [
            proposed_pair(fingerprint.clone()),
            active_pair(fingerprint.clone()),
        ];
        let mut other_company = [proposed_pair(fingerprint.clone()), active_pair(fingerprint)];
        for pair in &mut other_holding {
            pair.holding_id = HoldingId::new("holding-2").unwrap();
        }
        for pair in &mut other_company {
            pair.company_id = CompanyId::new("company-2").unwrap();
            pair.initiator_company_id = CompanyId::new("company-2").unwrap();
            pair.peer_company_id = CompanyId::new("company-2").unwrap();
        }
        for pair in other_org
            .iter()
            .chain(other_holding.iter())
            .chain(other_company.iter())
        {
            assert_eq!(
                require_confirm_matches_pair_at(&wire, pair, NOW).unwrap_err().code,
                "CROSS_COMPANY_PAIRING_FORBIDDEN"
            );
        }
        for expiry in [NOW - 1, NOW] {
            let mut proposed = proposed_pair(peer.fingerprint());
            proposed.expires_at = Some(expiry);
            let mut active = active_pair(peer.fingerprint());
            active.expires_at = Some(expiry);
            for pair in [&proposed, &active] {
                assert_eq!(
                    require_confirm_matches_pair_at(&wire, pair, NOW).unwrap_err().code,
                    "INSTALLATION_PAIR_EXPIRED"
                );
            }
        }
    }

    #[test]
    fn confirm_matches_pair_rejects_expired_replay_at_acceptance() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let mut proposed = proposed_pair(peer.fingerprint());
        proposed.expires_at = Some(NOW + 1_000);
        let mut active = active_pair(peer.fingerprint());
        active.expires_at = Some(NOW + 1_000);
        require_confirm_matches_pair_at(&wire, &proposed, NOW + 999).unwrap();
        require_confirm_matches_pair_at(&wire, &active, NOW + 999).unwrap();
        for pair in [&proposed, &active] {
            for now in [NOW + 1_000, NOW + 1_001] {
                assert_eq!(
                    require_confirm_matches_pair_at(&wire, pair, now)
                        .unwrap_err()
                        .code,
                    "INSTALLATION_PAIR_EXPIRED"
                );
            }
        }
    }

    #[test]
    fn confirm_matches_pair_rejects_future_dated_proposal_at_acceptance() {
        let peer = peer_signer();
        let mut wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        wire.signed_at_ms = NOW + 1_000;
        wire.signature = peer.sign_confirm(&wire).unwrap();
        let mut proposed = proposed_pair(peer.fingerprint());
        proposed.proposed_at = NOW + 1_000;
        let mut active = active_pair(peer.fingerprint());
        active.proposed_at = NOW + 1_000;
        for pair in [&proposed, &active] {
            assert_eq!(
                require_confirm_matches_pair_at(&wire, pair, NOW)
                    .unwrap_err()
                    .code,
                "PAIR_SENDER_UNAUTHENTICATED"
            );
        }
        require_confirm_matches_pair_at(&wire, &proposed, NOW + 1_000).unwrap();
        require_confirm_matches_pair_at(&wire, &active, NOW + 1_000).unwrap();
    }

    #[test]
    fn confirm_matches_pair_rejects_stale_and_future_signed_at_acceptance() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        assert_eq!(
            require_confirm_matches_pair_at(
                &wire,
                &proposed,
                NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1,
            )
            .unwrap_err()
            .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut future = wire.clone();
        future.signed_at_ms = NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1;
        future.signature = peer.sign_confirm(&future).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&future, &proposed, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut boundary = wire;
        boundary.signed_at_ms = NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS;
        boundary.signature = peer.sign_confirm(&boundary).unwrap();
        let mut extended = proposed.clone();
        extended.expires_at = Some(NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1);
        require_confirm_matches_pair_at(&boundary, &extended, NOW).unwrap();
    }

    #[test]
    fn propose_timing_at_rejects_future_proposal_and_expiry_at_acceptance() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        require_propose_timing_at(&wire, NOW).unwrap();
        let mut future = wire.clone();
        future.proposed_at = NOW + 1_000;
        future.signed_at_ms = NOW + 1_000;
        future.signature = initiator.sign_propose(&future).unwrap();
        assert_eq!(
            require_propose_timing_at(&future, NOW).unwrap_err().code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        require_propose_timing_at(&future, NOW + 1_000).unwrap();
        let mut expired_at_acceptance = wire.clone();
        expired_at_acceptance.proposed_at = NOW - 2_000;
        expired_at_acceptance.signed_at_ms = NOW - 1_000;
        expired_at_acceptance.expires_at = NOW - 500;
        expired_at_acceptance.signature = initiator.sign_propose(&expired_at_acceptance).unwrap();
        require_propose_timing(&expired_at_acceptance).unwrap();
        assert_eq!(
            require_propose_timing_at(&expired_at_acceptance, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_EXPIRED"
        );
        assert_eq!(
            require_propose_timing_at(&wire, NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    fn trusted_now() -> i64 {
        let duration = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap();
        i64::try_from(duration.as_millis()).unwrap()
    }

    #[test]
    fn confirm_matches_pair_at_rejects_expired_replay_at_injected_acceptance() {
        let now = trusted_now();
        let peer = peer_signer();
        let mut active = active_pair(peer.fingerprint());
        active.proposed_at = now - 2_000;
        active.expires_at = Some(now + 100_000);
        let wire = peer
            .confirm_wire(
                &active,
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                now - 1_000,
            )
            .unwrap();
        require_confirm_matches_pair_at(&wire, &active, now).unwrap();
        let mut expired = active.clone();
        expired.expires_at = Some(now - 500);
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &expired, now)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_EXPIRED"
        );
    }

    #[test]
    fn confirm_matches_pair_at_rejects_future_dated_proposal_at_injected_acceptance() {
        let now = trusted_now();
        let peer = peer_signer();
        let mut future_active = active_pair(peer.fingerprint());
        future_active.proposed_at = now + 100_000;
        future_active.expires_at = Some(now + 200_000);
        let future_wire = peer
            .confirm_wire(
                &future_active,
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                now + 100_000,
            )
            .unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&future_wire, &future_active, now)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut active = active_pair(peer.fingerprint());
        active.proposed_at = now - 2_000;
        active.expires_at = Some(now + 500_000);
        let mut future_signed = peer
            .confirm_wire(
                &active,
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                now,
            )
            .unwrap();
        future_signed.signed_at_ms = now + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1;
        future_signed.signature = peer.sign_confirm(&future_signed).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&future_signed, &active, now)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    #[test]
    fn confirm_matches_pair_at_typed_version_errors_use_injected_timebase() {
        let peer = peer_signer();
        let approver = UserId::new("user-peer").unwrap();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &approver,
                NOW,
            )
            .unwrap();
        let proposed = proposed_pair(peer.fingerprint());
        let mut stale = wire.clone();
        stale.pair_version = 1;
        stale.signature = peer.sign_confirm(&stale).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&stale, &proposed, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_REVISION_STALE"
        );
        let mut future = wire;
        future.pair_version = 99;
        future.signature = peer.sign_confirm(&future).unwrap();
        assert_eq!(
            require_confirm_matches_pair_at(&future, &proposed, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
    }

    #[test]
    fn propose_timing_at_accepts_wire_valid_only_at_injected_future_now() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let signed_at = trusted_now() + 10_000_000;
        let mut wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        wire.proposed_at = signed_at - 1_000;
        wire.signed_at_ms = signed_at;
        wire.expires_at = signed_at + 100_000;
        wire.signature = initiator.sign_propose(&wire).unwrap();
        require_propose_timing_at(&wire, signed_at).unwrap();
        assert_eq!(
            require_propose_timing_at(
                &wire,
                signed_at + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1,
            )
            .unwrap_err()
            .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    #[test]
    fn propose_outcome_rejects_deny_and_receipt_for_other_pair() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let foreign_deny = peer
            .deny_wire("pair-2", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&foreign_deny).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let own_deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        match propose_outcome(&wire, 400, &serde_json::to_vec(&own_deny).unwrap(), NOW).unwrap() {
            HandshakeProposeOutcome::Denied(deny) => assert_eq!(deny.pair_id, "pair-1"),
            HandshakeProposeOutcome::Proposed(_) => panic!("expected denied outcome"),
        }
        let foreign_receipt = PairHandshakeReceiptWire {
            pair_id: "pair-2".to_owned(),
            state: "PROPOSED".to_owned(),
            version: 2,
        };
        assert!(matches!(
            propose_outcome(&wire, 200, &serde_json::to_vec(&foreign_receipt).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
    }

    #[test]
    fn propose_outcome_rejects_forged_wrong_peer_and_pre_proposal_deny() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let mut forged = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        forged.reason_code = "INSTALLATION_PAIR_EXPIRED".to_owned();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&forged).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let wrong_peer = handshake_auth::HandshakeSigner::from_seed(
            [11u8; 32],
            "install-z",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        let wrong_deny = wrong_peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        handshake_auth::verify_deny(&wrong_deny).unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&wrong_deny).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let pre_proposal = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW - 2_000)
            .unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&pre_proposal).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
    }

    #[test]
    fn propose_outcome_rejects_stale_and_future_deny_signed_after_proposal() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let mut request = propose_request(&peer);
        request.proposed_at = NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS - 100_000;
        request.expires_at = NOW + 100_000;
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &request,
            request.proposed_at,
        )
        .unwrap();
        let stale = peer
            .deny_wire(
                "pair-1",
                "PAIR_SENDER_UNAUTHENTICATED",
                NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS - 1,
            )
            .unwrap();
        handshake_auth::verify_deny(&stale).unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&stale).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let future = peer
            .deny_wire(
                "pair-1",
                "PAIR_SENDER_UNAUTHENTICATED",
                NOW + handshake_auth::HANDSHAKE_MAX_SKEW_MS + 1,
            )
            .unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&future).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let boundary = peer
            .deny_wire(
                "pair-1",
                "PAIR_SENDER_UNAUTHENTICATED",
                NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS,
            )
            .unwrap();
        match propose_outcome(&wire, 400, &serde_json::to_vec(&boundary).unwrap(), NOW).unwrap() {
            HandshakeProposeOutcome::Denied(deny) => {
                assert_eq!(deny.signed_at_ms, NOW - handshake_auth::HANDSHAKE_MAX_SKEW_MS)
            }
            HandshakeProposeOutcome::Proposed(_) => panic!("expected denied outcome"),
        }
    }

    #[test]
    fn propose_outcome_rejects_receipt_with_non_proposed_state() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        for state in ["revoked", "suspended", "detached", "ACTIVE"] {
            let receipt = PairHandshakeReceiptWire {
                pair_id: "pair-1".to_owned(),
                state: state.to_owned(),
                version: 2,
            };
            assert!(matches!(
                propose_outcome(&wire, 200, &serde_json::to_vec(&receipt).unwrap(), NOW),
                Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
            ));
        }
        for version in [0, 1] {
            let receipt = PairHandshakeReceiptWire {
                pair_id: "pair-1".to_owned(),
                state: PairState::Active.as_str().to_owned(),
                version,
            };
            assert!(matches!(
                propose_outcome(&wire, 200, &serde_json::to_vec(&receipt).unwrap(), NOW),
                Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
            ));
        }
        let foreign_active = PairHandshakeReceiptWire {
            pair_id: "pair-2".to_owned(),
            state: PairState::Active.as_str().to_owned(),
            version: 2,
        };
        assert!(matches!(
            propose_outcome(
                &wire,
                200,
                &serde_json::to_vec(&foreign_active).unwrap(),
                NOW
            ),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        for (state, version) in [
            (PairState::Proposed.as_str(), 1),
            (PairState::Active.as_str(), 2),
            (PairState::Active.as_str(), 3),
        ] {
            let receipt = PairHandshakeReceiptWire {
                pair_id: "pair-1".to_owned(),
                state: state.to_owned(),
                version,
            };
            match propose_outcome(&wire, 200, &serde_json::to_vec(&receipt).unwrap(), NOW).unwrap()
            {
                HandshakeProposeOutcome::Proposed(receipt) => assert_eq!(receipt.pair_id, "pair-1"),
                HandshakeProposeOutcome::Denied(_) => panic!("expected proposed outcome"),
            }
        }
    }

    #[test]
    fn propose_outcome_rejects_receipt_with_wrong_version() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        for version in [0, 2, 99] {
            let receipt = PairHandshakeReceiptWire {
                pair_id: "pair-1".to_owned(),
                state: PairState::Proposed.as_str().to_owned(),
                version,
            };
            assert!(matches!(
                propose_outcome(&wire, 200, &serde_json::to_vec(&receipt).unwrap(), NOW),
                Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
            ));
        }
    }

    #[test]
    fn confirm_outcome_rejects_receipt_not_bound_to_wire() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        assert_eq!(wire.pair_version, 2);
        let receipt = |pair_id: &str, state: &str, version: i64| {
            serde_json::to_vec(&PairHandshakeReceiptWire {
                pair_id: pair_id.to_owned(),
                state: state.to_owned(),
                version,
            })
            .unwrap()
        };
        for bytes in [
            receipt("pair-1", PairState::Active.as_str(), 1),
            receipt("pair-1", PairState::Active.as_str(), 3),
            receipt("pair-1", PairState::Proposed.as_str(), 2),
            receipt("pair-2", PairState::Active.as_str(), 2),
        ] {
            assert_eq!(
                confirm_outcome(&wire, 200, &bytes).err().unwrap().code,
                "PAIR_DESTINATION_UNAVAILABLE"
            );
        }
        assert_eq!(
            confirm_outcome(
                &wire,
                400,
                &receipt("pair-1", PairState::Active.as_str(), 2)
            )
            .err()
            .unwrap()
            .code,
            "PAIR_DESTINATION_UNAVAILABLE"
        );
        let accepted =
            confirm_outcome(&wire, 200, &receipt("pair-1", PairState::Active.as_str(), 2))
                .unwrap();
        assert_eq!(accepted.pair_id, "pair-1");
        assert_eq!(accepted.version, 2);
    }

    #[test]
    fn verify_propose_future_wire_passes_intrinsic_and_timing_at_gates_acceptance() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let signed_at = trusted_now() + 10_000_000;
        let mut wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        wire.proposed_at = signed_at - 1_000;
        wire.signed_at_ms = signed_at;
        wire.expires_at = signed_at + 100_000;
        wire.signature = initiator.sign_propose(&wire).unwrap();
        require_propose_timing(&wire).unwrap();
        handshake_auth::verify_propose(&wire).unwrap();
        require_propose_timing_at(&wire, signed_at).unwrap();
        assert_eq!(
            require_propose_timing_at(&wire, trusted_now())
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        assert_eq!(
            require_propose_timing_at(&wire, signed_at + 100_000)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_EXPIRED"
        );
    }

    #[test]
    fn propose_matches_pair_rejects_stale_invitation_after_detach_and_repair_new_peer() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let destination_row = proposed_pair(initiator.fingerprint());
        require_propose_matches_pair_at(&wire, &destination_row, NOW).unwrap();
        let mut activated = destination_row.clone();
        activated.state = PairState::Active;
        activated.version = 2;
        activated.peer_approver_person_id = Some("person-peer".to_owned());
        activated.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
        activated.effective_at = Some(NOW - 500);
        activated.decided_at = Some(NOW - 500);
        require_propose_matches_pair_at(&wire, &activated, NOW).unwrap();
        let mut detached = destination_row.clone();
        detached.state = PairState::Detached;
        detached.version = 3;
        detached.terminal_at = Some(NOW - 500);
        assert_eq!(
            require_propose_matches_pair_at(&wire, &detached, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        let mut resurrected = destination_row.clone();
        resurrected.terminal_at = Some(NOW - 500);
        assert_eq!(
            require_propose_matches_pair_at(&wire, &resurrected, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        let mut repaired_new_peer = destination_row;
        repaired_new_peer.peer_installation_id = InstallationId::new("install-c").unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&wire, &repaired_new_peer, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut wrong_initiator = wire.clone();
        wrong_initiator.initiator_fingerprint = "c".repeat(64);
        wrong_initiator.signature = initiator.sign_propose(&wrong_initiator).unwrap();
        let mut exact_row = proposed_pair(initiator.fingerprint());
        exact_row.peer_installation_id = InstallationId::new("install-b").unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&wrong_initiator, &exact_row, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut wrong_grant = wire;
        wrong_grant.grant_revision = "b".repeat(64);
        wrong_grant.signature = initiator.sign_propose(&wrong_grant).unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&wrong_grant, &exact_row, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_GRANT_REVISION_MISMATCH"
        );
    }

    #[test]
    fn propose_matches_pair_rejects_self_fingerprint_peer_reuse() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let destination_row = proposed_pair(initiator.fingerprint());
        require_propose_matches_pair_at(&wire, &destination_row, NOW).unwrap();
        let mut self_peer = wire.clone();
        self_peer.peer_fingerprint = self_peer.initiator_fingerprint.clone();
        self_peer.signature = initiator.sign_propose(&self_peer).unwrap();
        handshake_auth::verify_propose(&self_peer).unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&self_peer, &destination_row, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    #[test]
    fn confirm_matches_pair_rejects_active_replay_after_detach_terminal_at() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        require_confirm_matches_pair_at(&wire, &active_pair(peer.fingerprint()), NOW).unwrap();
        let mut detached_active = active_pair(peer.fingerprint());
        detached_active.terminal_at = Some(NOW - 100);
        assert_eq!(
            require_confirm_matches_pair_at(&wire, &detached_active, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        let mut detached = detached_active;
        detached.state = PairState::Detached;
        detached.version = 3;
        assert!(require_confirm_matches_pair_at(&wire, &detached, NOW).is_err());
    }

    #[test]
    fn propose_matches_pair_rejects_active_replay_without_approved_identity() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let approved = |pair: &mut InstallationPair| {
            pair.state = PairState::Active;
            pair.version = 2;
            pair.peer_approver_person_id = Some("person-peer".to_owned());
            pair.peer_approver_user_id = Some(UserId::new("user-peer").unwrap());
            pair.effective_at = Some(NOW - 500);
            pair.decided_at = Some(NOW - 500);
        };
        let mut valid = proposed_pair(initiator.fingerprint());
        approved(&mut valid);
        require_propose_matches_pair_at(&wire, &valid, NOW).unwrap();
        let mut unapproved = proposed_pair(initiator.fingerprint());
        unapproved.state = PairState::Active;
        unapproved.version = 2;
        assert_eq!(
            require_propose_matches_pair_at(&wire, &unapproved, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
        for mutate in [
            |pair: &mut InstallationPair| pair.peer_approver_person_id = None,
            |pair: &mut InstallationPair| pair.peer_approver_user_id = None,
            |pair: &mut InstallationPair| pair.effective_at = None,
            |pair: &mut InstallationPair| pair.decided_at = None,
            |pair: &mut InstallationPair| {
                pair.peer_approver_person_id = Some(pair.initiator_person_id.clone())
            },
        ] {
            let mut broken = valid.clone();
            mutate(&mut broken);
            assert_eq!(
                require_propose_matches_pair_at(&wire, &broken, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_STATE_INVALID"
            );
        }
        let mut detached = valid;
        detached.state = PairState::Detached;
        detached.version = 3;
        detached.terminal_at = Some(NOW - 100);
        assert_eq!(
            require_propose_matches_pair_at(&wire, &detached, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
    }

    #[tokio::test]
    async fn signed_deny_rejects_terminal_and_zero_version_proposal() {
        let peer = peer_signer();
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        let mut terminal = proposed_pair(peer.fingerprint());
        terminal.terminal_at = Some(NOW - 100);
        let mut repo = FakeRepo {
            pair: Some(terminal),
        };
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 1);
        assert_eq!(stored.terminal_at, Some(NOW - 100));
        let mut zero_version = proposed_pair(peer.fingerprint());
        zero_version.version = 0;
        let mut repo = FakeRepo {
            pair: Some(zero_version),
        };
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 0);
    }

    #[test]
    fn confirm_matches_pair_rejects_noninitial_proposed_generation() {
        let peer = peer_signer();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &UserId::new("user-peer").unwrap(),
                NOW,
            )
            .unwrap();
        require_confirm_matches_pair_at(&wire, &proposed_pair(peer.fingerprint()), NOW).unwrap();
        let mut rotated = proposed_pair(peer.fingerprint());
        rotated.version = 2;
        let mut next_generation = wire.clone();
        next_generation.pair_version = 3;
        next_generation.signature = peer.sign_confirm(&next_generation).unwrap();
        for candidate in [&wire, &next_generation] {
            assert_eq!(
                require_confirm_matches_pair_at(candidate, &rotated, NOW)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_STATE_INVALID"
            );
        }
    }

    #[test]
    fn propose_matches_pair_rejects_resigned_self_pair_and_bad_peer_fingerprint() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &propose_request(&peer),
            NOW,
        )
        .unwrap();
        let destination_row = proposed_pair(initiator.fingerprint());
        require_propose_matches_pair_at(&wire, &destination_row, NOW).unwrap();
        let mut self_pair_row = destination_row.clone();
        self_pair_row.peer_installation_id =
            InstallationId::new(wire.initiator_installation_id.clone()).unwrap();
        let mut self_pair = wire.clone();
        self_pair.peer_installation_id = self_pair.initiator_installation_id.clone();
        self_pair.signature = initiator.sign_propose(&self_pair).unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&self_pair, &self_pair_row, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        let mut bad_fingerprint = wire;
        bad_fingerprint.peer_fingerprint = "not-hex".to_owned();
        bad_fingerprint.signature = initiator.sign_propose(&bad_fingerprint).unwrap();
        assert_eq!(
            require_propose_matches_pair_at(&bad_fingerprint, &destination_row, NOW)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    #[test]
    fn propose_outcome_rejects_deny_signed_at_expiry() {
        let initiator = initiator_signer();
        let peer = peer_signer();
        let mut request = propose_request(&peer);
        request.expires_at = NOW + 1_000;
        let wire = build_signed_propose(
            &initiator,
            "person-initiator",
            &UserId::new("user-initiator").unwrap(),
            &request,
            NOW,
        )
        .unwrap();
        let at_expiry = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW + 1_000)
            .unwrap();
        assert!(matches!(
            propose_outcome(&wire, 400, &serde_json::to_vec(&at_expiry).unwrap(), NOW),
            Err(error) if error.code == "PAIR_DESTINATION_UNAVAILABLE"
        ));
        let before_expiry = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW + 999)
            .unwrap();
        match propose_outcome(
            &wire,
            400,
            &serde_json::to_vec(&before_expiry).unwrap(),
            NOW,
        )
        .unwrap()
        {
            HandshakeProposeOutcome::Denied(deny) => {
                assert_eq!(deny.signed_at_ms, NOW + 999)
            }
            HandshakeProposeOutcome::Proposed(_) => panic!("expected denied outcome"),
        }
    }

    #[test]
    fn confirm_matches_pair_rejects_active_v1_partial_pairing() {
        let peer = peer_signer();
        let approver = UserId::new("user-peer").unwrap();
        let wire = peer
            .confirm_wire(
                &active_pair(peer.fingerprint()),
                "person-peer",
                &approver,
                NOW,
            )
            .unwrap();
        require_confirm_matches_pair_at(&wire, &active_pair(peer.fingerprint()), NOW).unwrap();
        let mut partial_wire = wire.clone();
        partial_wire.pair_version = 1;
        partial_wire.signature = peer.sign_confirm(&partial_wire).unwrap();
        handshake_auth::verify_confirm(&partial_wire).unwrap();
        let mut partial_pair = active_pair(peer.fingerprint());
        partial_pair.version = 1;
        assert_eq!(
            require_confirm_matches_pair_at(&partial_wire, &partial_pair, NOW)
                .unwrap_err()
                .code,
            "INSTALLATION_PAIR_STATE_INVALID"
        );
    }

    #[tokio::test]
    async fn signed_deny_rejects_noninitial_proposed_generation() {
        let peer = peer_signer();
        let deny = peer
            .deny_wire("pair-1", "PAIR_SENDER_UNAUTHENTICATED", NOW)
            .unwrap();
        let mut rotated = proposed_pair(peer.fingerprint());
        rotated.version = 2;
        let mut repo = FakeRepo { pair: Some(rotated) };
        assert!(apply_signed_deny(&mut repo, &deny, NOW).await.is_err());
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 2);
    }
}
