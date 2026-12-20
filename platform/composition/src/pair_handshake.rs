use crate::pair_command_transport::{
    PairHandshakeConfirmWire, PairHandshakeDenyWire, PairHandshakeProposeWire,
    PairHandshakeReceiptWire, PairInstallationIdentity, PairPeerDestination, handshake_auth,
    handshake_peer_url, peer_post_json, sender_unauthenticated,
};
use erpx_identity_access_server::public::field_sharing::{
    FieldSharingError, InstallationPair, InstallationPairRepository, revoke_installation_pair,
    transport_invalid,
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

pub fn build_signed_propose(
    signer: &handshake_auth::HandshakeSigner,
    initiator_person_id: &str,
    initiator_user_id: &UserId,
    request: &HandshakeProposeRequest,
    signed_at_ms: i64,
) -> Result<PairHandshakeProposeWire, BusinessError> {
    if signed_at_ms <= 0
        || request.proposed_at <= 0
        || request.expires_at <= request.proposed_at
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
    revoke_installation_pair(repository, deny.pair_id.as_str(), pair.version, now).await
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
}
