use crate::pair_command_transport::{
    PairHandshakeConfirmWire, PairHandshakeDenyWire, PairHandshakeProposeWire,
    PairHandshakeReceiptWire, PairInstallationIdentity, PairPeerDestination, handshake_auth,
    handshake_peer_url, hex64, peer_post_json, sender_unauthenticated,
};
use erpx_identity_access_server::public::field_sharing::{
    FieldSharingError, InstallationPair, InstallationPairRepository, PairState,
    cross_company_forbidden, pair_state_invalid, revoke_installation_pair, transport_invalid,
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

pub async fn send_signed_propose(
    destination: &PairPeerDestination,
    signer: &handshake_auth::HandshakeSigner,
    wire: &PairHandshakeProposeWire,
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
    if status == 200 {
        let receipt: PairHandshakeReceiptWire =
            serde_json::from_slice(&bytes).map_err(|_| destination_unavailable())?;
        return Ok(HandshakeProposeOutcome::Proposed(receipt));
    }
    match serde_json::from_slice::<PairHandshakeDenyWire>(&bytes) {
        Ok(deny) => Ok(HandshakeProposeOutcome::Denied(deny)),
        Err(_) => Err(destination_unavailable()),
    }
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
    if status != 200 {
        return Err(destination_unavailable());
    }
    serde_json::from_slice(&bytes).map_err(|_| destination_unavailable())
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
    if pair.state != PairState::Proposed {
        return Err(pair_state_invalid().into());
    }
    revoke_installation_pair(repository, deny.pair_id.as_str(), pair.version, now).await
}

pub fn require_confirm_matches_pair(
    wire: &PairHandshakeConfirmWire,
    pair: &InstallationPair,
) -> Result<(), BusinessError> {
    if wire.peer_installation_id != pair.peer_installation_id.as_str()
        || wire.peer_fingerprint != pair.peer_fingerprint
    {
        return Err(sender_unauthenticated());
    }
    if wire.holding_id != pair.holding_id.as_str()
        || wire.company_id != pair.company_id.as_str()
    {
        return Err(cross_company_forbidden());
    }
    if wire.agreement_ref != pair.agreement_ref {
        return Err(pair_state_invalid());
    }
    match pair.state {
        PairState::Proposed
            if wire.pair_version == pair.version.saturating_add(1)
                && wire.grant_revision == pair.grant_revision =>
        {
            Ok(())
        }
        PairState::Active
            if wire.pair_version == pair.version
                && wire.grant_revision == pair.grant_revision
                && pair.peer_approver_person_id.as_deref()
                    == Some(wire.approver_person_id.as_str())
                && pair.peer_approver_user_id.as_ref().is_some_and(|user| {
                    user.as_str() == wire.approver_user_id.as_str()
                }) =>
        {
            Ok(())
        }
        _ => Err(pair_state_invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        FieldSharingPolicy, InstallationId, PairFuture, PairState,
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
        require_confirm_matches_pair(&wire, &proposed_pair(peer.fingerprint())).unwrap();
        require_confirm_matches_pair(&wire, &active_pair(peer.fingerprint())).unwrap();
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
            require_confirm_matches_pair(&holding, &proposed)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut company = wire.clone();
        company.company_id = "company-2".to_owned();
        resign(&mut company);
        assert_eq!(
            require_confirm_matches_pair(&company, &proposed)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut fingerprint = wire.clone();
        fingerprint.peer_fingerprint = "b".repeat(64);
        resign(&mut fingerprint);
        assert_eq!(
            require_confirm_matches_pair(&fingerprint, &proposed)
                .unwrap_err()
                .code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
        for version in [1, 99] {
            let mut stale = wire.clone();
            stale.pair_version = version;
            resign(&mut stale);
            assert!(require_confirm_matches_pair(&stale, &proposed).is_err());
            assert!(require_confirm_matches_pair(&stale, &active).is_err());
        }
        let mut grant = wire.clone();
        grant.grant_revision = "b".repeat(64);
        resign(&mut grant);
        assert!(require_confirm_matches_pair(&grant, &proposed).is_err());
        assert!(require_confirm_matches_pair(&grant, &active).is_err());
        let mut approver = wire.clone();
        approver.approver_person_id = "person-other".to_owned();
        resign(&mut approver);
        assert!(require_confirm_matches_pair(&approver, &active).is_err());
        let mut revoked = proposed.clone();
        revoked.state = PairState::Revoked;
        revoked.version = 2;
        assert!(require_confirm_matches_pair(&wire, &revoked).is_err());
        assert_eq!(proposed.version, 1);
        assert_eq!(active.version, 2);
    }
}
