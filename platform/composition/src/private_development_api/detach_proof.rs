use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_identity_access_server::public::field_sharing::{
    ApproverAttestation, ApproverPins, ApproverRole, DetachSuccessorProof, FieldSharingError,
    InstallationPair, InstallationPairRepository, PairState, PgFieldSharing,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

const APPROVER_PIN_CONFIG_ENV: &str = "ERPX_PAIR_DETACH_SUCCESSOR_APPROVER_CONFIG";

pub(super) const DETACH_PROOF_PIN_CONFIGURATION_INVALID: &str =
    "PRIVATE_API_PAIR_DETACH_SUCCESSOR_APPROVER_CONFIGURATION_INVALID";

pub(super) fn approver_pins_from_env() -> Result<ApproverPins, &'static str> {
    approver_pins_from_var(std::env::var(APPROVER_PIN_CONFIG_ENV))
}

pub(super) fn approver_pins_from_var(
    value: Result<String, std::env::VarError>,
) -> Result<ApproverPins, &'static str> {
    match value {
        Ok(raw) => ApproverPins::parse_operator_config(&raw)
            .map_err(|_| DETACH_PROOF_PIN_CONFIGURATION_INVALID),
        Err(std::env::VarError::NotPresent) => Ok(ApproverPins::empty()),
        Err(_) => Err(DETACH_PROOF_PIN_CONFIGURATION_INVALID),
    }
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

fn pair_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INSTALLATION_PAIR_REVISION_STALE",
        "This installation pair changed. Reload before retrying.",
    )
}

fn proof_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "DETACH_SUCCESSOR_PROOF_INVALID",
        "The successor permission proof does not match this detachment approval.",
    )
}

fn detach_revision_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DETACH_APPROVAL_STALE",
        "This detachment approval is not at the current grant revision.",
    )
}

fn require_version(actual: i64, expected: i64) -> Result<(), BusinessError> {
    if actual != expected {
        return Err(pair_revision_stale());
    }
    Ok(())
}

fn require_proof_binding(
    pair: &InstallationPair,
    proof: &DetachSuccessorProof,
    branch_person_id: &str,
    branch_user_id: &str,
    centre_person_id: &str,
    centre_user_id: &str,
    manifest_ref: &str,
    rollback_plan_ref: &str,
) -> Result<(), BusinessError> {
    if proof.pair_id != pair.id {
        return Err(proof_invalid());
    }
    require_version(proof.pair_version, pair.version)?;
    if proof.grant_revision != pair.grant_revision {
        return Err(detach_revision_stale());
    }
    if proof.agreement_ref != pair.agreement_ref
        || pair.initiator_company_id != pair.company_id
        || pair.peer_company_id != pair.company_id
        || !matches!(pair.state, PairState::Active | PairState::Suspended)
        || proof.manifest_ref == proof.rollback_plan_ref
        || proof.verified_at <= 0
        || proof.verified_at < pair.proposed_at
        || !proof.replacement_sign_in_approved
        || proof.branch_approver_person_id != branch_person_id
        || proof.branch_approver_user_id.as_str() != branch_user_id
        || proof.centre_approver_person_id != centre_person_id
        || proof.centre_approver_user_id.as_str() != centre_user_id
        || proof.manifest_ref != manifest_ref
        || proof.rollback_plan_ref != rollback_plan_ref
        || proof.branch_approver_person_id == proof.centre_approver_person_id
        || proof.branch_approver_user_id == proof.centre_approver_user_id
        || proof.branch_approver_person_id == pair.initiator_person_id
        || proof.centre_approver_person_id == pair.initiator_person_id
        || proof.branch_approver_user_id == pair.initiator_user_id
        || proof.centre_approver_user_id == pair.initiator_user_id
        || pair.peer_approver_person_id.as_deref()
            != Some(proof.centre_approver_person_id.as_str())
        || pair.peer_approver_user_id.as_ref() != Some(&proof.centre_approver_user_id)
    {
        return Err(proof_invalid());
    }
    Ok(())
}

fn business(error: FieldSharingError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => destination_unavailable(),
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        StatusCode::from_u16(match error.kind {
            FailureKind::InvalidInput => 422,
            FailureKind::Unauthenticated => 401,
            FailureKind::Forbidden => 403,
            FailureKind::NotFound => 404,
            FailureKind::Conflict => 409,
            FailureKind::Unavailable => 503,
        })
        .unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DetachSuccessorProofRequestWire {
    pub expected_version: i64,
    pub manifest_ref: String,
    pub rollback_plan_ref: String,
    pub branch: ApproverAttestationWire,
    pub centre: ApproverAttestationWire,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ApproverAttestationWire {
    pub person_id: String,
    pub user_id: String,
    pub signature_hex: String,
    pub signed_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DetachSuccessorProofReceiptWire {
    pub pair_id: String,
    pub pair_version: i64,
    pub verified_at: i64,
}

fn attestation(
    role: ApproverRole,
    wire: &ApproverAttestationWire,
) -> Result<ApproverAttestation, BusinessError> {
    ApproverAttestation::new(
        role,
        wire.person_id.clone(),
        &wire.user_id,
        &wire.signature_hex,
        wire.signed_at_ms,
    )
    .map_err(business)
}

fn authenticate_sender(
    pair: &InstallationPair,
    sender: &crate::pair_command_transport::PairSenderIdentity,
    local: Option<&crate::pair_command_transport::PairInstallationIdentity>,
) -> Result<(), BusinessError> {
    crate::pair_command_transport::authenticate_sender(pair, sender, local, None)
}

pub struct DetachProofBackend {
    holdings: BTreeMap<String, DatabasePool>,
    pins: ApproverPins,
    local: Option<crate::pair_command_transport::PairInstallationIdentity>,
}

impl DetachProofBackend {
    pub fn new(
        holdings: BTreeMap<String, DatabasePool>,
        pins: ApproverPins,
        local: Option<crate::pair_command_transport::PairInstallationIdentity>,
    ) -> Self {
        Self {
            holdings,
            pins,
            local,
        }
    }

    pub async fn record(
        &self,
        pair_id: &str,
        sender: &crate::pair_command_transport::PairSenderIdentity,
        expected_version: i64,
        branch: &ApproverAttestation,
        centre: &ApproverAttestation,
        branch_person_id: &str,
        branch_user_id: &str,
        centre_person_id: &str,
        centre_user_id: &str,
        manifest_ref: &str,
        rollback_plan_ref: &str,
    ) -> Result<DetachSuccessorProof, BusinessError> {
        if self.pins.is_empty() {
            return Err(proof_invalid());
        }
        let pool = self.pool_for_pair(pair_id).await?;
        let local = self.local.clone();
        let sender = sender.clone();
        let pins = self.pins.clone();
        let branch = branch.clone();
        let centre = centre.clone();
        let branch_person_id = branch_person_id.to_owned();
        let branch_user_id = branch_user_id.to_owned();
        let centre_person_id = centre_person_id.to_owned();
        let centre_user_id = centre_user_id.to_owned();
        let manifest_ref = manifest_ref.to_owned();
        let rollback_plan_ref = rollback_plan_ref.to_owned();
        let pair_id = pair_id.to_owned();
        PgUnitOfWork::new(pool)
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let local = local.clone();
                let sender = sender.clone();
                let pins = pins.clone();
                let branch = branch.clone();
                let centre = centre.clone();
                let branch_person_id = branch_person_id.clone();
                let branch_user_id = branch_user_id.clone();
                let centre_person_id = centre_person_id.clone();
                let centre_user_id = centre_user_id.clone();
                let manifest_ref = manifest_ref.clone();
                let rollback_plan_ref = rollback_plan_ref.clone();
                let pair_id = pair_id.clone();
                Box::pin(async move {
                    let mut repo = PgFieldSharing::new(&mut *connection);
                    let pair = InstallationPairRepository::load_pair(&mut repo, &pair_id)
                        .await?
                        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
                    authenticate_sender(&pair, &sender, local.as_ref())
                        .map_err(FieldSharingError::from)?;
                    require_version(pair.version, expected_version)
                        .map_err(FieldSharingError::from)?;
                    let proof = repo
                        .record_detach_successor_proof_authenticated(
                            &pair_id,
                            &pins,
                            &branch,
                            &centre,
                            &manifest_ref,
                            &rollback_plan_ref,
                        )
                        .await?;
                    let current = InstallationPairRepository::load_pair(&mut repo, &pair_id)
                        .await?
                        .ok_or_else(|| -> FieldSharingError { pair_not_found().into() })?;
                    require_version(current.version, expected_version)
                        .map_err(FieldSharingError::from)?;
                    require_proof_binding(
                        &current,
                        &proof,
                        &branch_person_id,
                        &branch_user_id,
                        &centre_person_id,
                        &centre_user_id,
                        &manifest_ref,
                        &rollback_plan_ref,
                    )
                    .map_err(FieldSharingError::from)?;
                    Ok(proof)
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

async fn record_detach_successor_proof_handler(
    State(backend): State<Arc<DetachProofBackend>>,
    Path(pair_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<DetachSuccessorProofRequestWire>,
) -> Response {
    let sender = match crate::pair_command_transport::PairSenderIdentity::from_headers(&headers) {
        Ok(sender) => sender,
        Err(error) => return error_response(error),
    };
    let branch = match attestation(ApproverRole::Branch, &body.branch) {
        Ok(attestation) => attestation,
        Err(error) => return error_response(error),
    };
    let centre = match attestation(ApproverRole::Centre, &body.centre) {
        Ok(attestation) => attestation,
        Err(error) => return error_response(error),
    };
    match backend
        .record(
            &pair_id,
            &sender,
            body.expected_version,
            &branch,
            &centre,
            &body.branch.person_id,
            &body.branch.user_id,
            &body.centre.person_id,
            &body.centre.user_id,
            &body.manifest_ref,
            &body.rollback_plan_ref,
        )
        .await
    {
        Ok(proof) => Json(DetachSuccessorProofReceiptWire {
            pair_id: proof.pair_id.as_str().to_owned(),
            pair_version: proof.pair_version,
            verified_at: proof.verified_at,
        })
        .into_response(),
        Err(error) => error_response(error),
    }
}

pub fn detach_proof_router(backend: Arc<DetachProofBackend>) -> Router {
    Router::new()
        .route(
            "/internal/installation-pairs/{pair_id}/detach/successor-proof",
            post(record_detach_successor_proof_handler),
        )
        .with_state(backend)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(person_id: &str, user_id: &str) -> ApproverAttestationWire {
        ApproverAttestationWire {
            person_id: person_id.to_owned(),
            user_id: user_id.to_owned(),
            signature_hex: "ab".repeat(64),
            signed_at_ms: 1_700_000_000_000,
        }
    }

    #[test]
    fn attestation_slots_bind_roles() {
        assert!(attestation(ApproverRole::Branch, &wire("person-branch", "user-branch")).is_ok());
        assert!(attestation(ApproverRole::Centre, &wire("person-centre", "user-centre")).is_ok());
    }

    #[test]
    fn attestation_rejects_bad_signature_and_time() {
        let mut bad = wire("person-branch", "user-branch");
        bad.signature_hex = "ab".repeat(32);
        assert_eq!(
            attestation(ApproverRole::Branch, &bad).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut stale = wire("person-branch", "user-branch");
        stale.signed_at_ms = 0;
        assert!(attestation(ApproverRole::Branch, &stale).is_err());
    }

    #[test]
    fn detach_approver_pins_absent_and_invalid_default_closed() {
        assert!(approver_pins_from_var(Err(std::env::VarError::NotPresent))
            .unwrap()
            .is_empty());
        assert_eq!(
            approver_pins_from_var(Ok("not-a-config".to_owned())).err(),
            Some(DETACH_PROOF_PIN_CONFIGURATION_INVALID)
        );
        assert_eq!(
            approver_pins_from_var(Err(std::env::VarError::NotUnicode(
                std::ffi::OsString::from("not-a-config")
            )))
            .err(),
            Some(DETACH_PROOF_PIN_CONFIGURATION_INVALID)
        );
        let key = "ab".repeat(32);
        let valid = format!(
            "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={key}"
        );
        assert!(!approver_pins_from_var(Ok(valid)).unwrap().is_empty());
    }

    fn pair(peer_fingerprint: String) -> InstallationPair {
        use erpx_identity_access_server::public::field_sharing::{InstallationId, PairState};
        use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};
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
            grant_revision: "grant-1".to_owned(),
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

    fn proof() -> DetachSuccessorProof {
        use erpx_platform_shared_server::public::{RecordId, UserId};
        DetachSuccessorProof {
            pair_id: RecordId::new("pair-1").unwrap(),
            pair_version: 2,
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: "grant-1".to_owned(),
            branch_approver_person_id: "person-branch".to_owned(),
            branch_approver_user_id: UserId::new("user-branch").unwrap(),
            centre_approver_person_id: "person-peer".to_owned(),
            centre_approver_user_id: UserId::new("user-peer").unwrap(),
            manifest_ref: "manifest-1".to_owned(),
            rollback_plan_ref: "rollback-1".to_owned(),
            replacement_sign_in_approved: true,
            verified_at: 300,
        }
    }

    fn binding(
        pair: &InstallationPair,
        proof: &DetachSuccessorProof,
    ) -> Result<(), BusinessError> {
        require_proof_binding(
            pair,
            proof,
            "person-branch",
            "user-branch",
            "person-peer",
            "user-peer",
            "manifest-1",
            "rollback-1",
        )
    }

    fn sender(
        id: &str,
        fingerprint: String,
        public_key: Option<String>,
    ) -> crate::pair_command_transport::PairSenderIdentity {
        crate::pair_command_transport::PairSenderIdentity {
            installation_id: id.to_owned(),
            fingerprint,
            public_key,
        }
    }

    fn local(
        id: &str,
        public_key: &str,
    ) -> crate::pair_command_transport::PairInstallationIdentity {
        use crate::pair_command_transport::{sha256_hex, unhex};
        crate::pair_command_transport::PairInstallationIdentity {
            installation_id: id.to_owned(),
            fingerprint: sha256_hex(&unhex(public_key).unwrap()),
            public_key: public_key.to_owned(),
        }
    }

    fn bound() -> (String, String) {
        use crate::pair_command_transport::{sha256_hex, unhex};
        let key = "ab".repeat(32);
        let fingerprint = sha256_hex(&unhex(&key).unwrap());
        (key, fingerprint)
    }

    #[test]
    fn detach_sender_initiator_self_asserted_denied() {
        let pair = pair("b".repeat(64));
        let denied = sender("install-a", "c".repeat(64), None);
        assert_eq!(
            authenticate_sender(&pair, &denied, None).unwrap_err().code,
            "PAIR_SENDER_UNAUTHENTICATED"
        );
    }

    #[test]
    fn detach_sender_initiator_bound_to_stored_admitted() {
        let (key, fingerprint) = bound();
        let pair = pair(fingerprint.clone());
        let trusted = sender("install-a", fingerprint, Some(key));
        assert!(authenticate_sender(&pair, &trusted, None).is_ok());
    }

    #[test]
    fn detach_sender_peer_at_initiator_local_admitted() {
        let pair = pair("b".repeat(64));
        let peer = sender("install-b", "b".repeat(64), None);
        let local = local("install-a", &"aa".repeat(32));
        assert_ne!(local.fingerprint, peer.fingerprint);
        assert!(authenticate_sender(&pair, &peer, Some(&local)).is_ok());
    }

    #[test]
    fn detach_sender_initiator_at_peer_local_mirrored_admitted() {
        let (key, fingerprint) = bound();
        let pair = pair(fingerprint.clone());
        let trusted = sender("install-a", fingerprint.clone(), Some(key));
        let local = local("install-b", &"ee".repeat(32));
        assert_ne!(local.fingerprint, pair.peer_fingerprint);
        assert_ne!(local.fingerprint, trusted.fingerprint);
        assert!(authenticate_sender(&pair, &trusted, Some(&local)).is_ok());
    }

    #[test]
    fn detach_sender_wrong_stored_fingerprint_mismatch() {
        let pair = pair("b".repeat(64));
        let wrong = sender("install-b", "c".repeat(64), None);
        assert_eq!(
            authenticate_sender(&pair, &wrong, None).unwrap_err().code,
            "INSTALLATION_FINGERPRINT_MISMATCH"
        );
    }

    #[test]
    fn proof_binding_exact_branch_and_agreement_admitted() {
        let pair = pair("b".repeat(64));
        assert!(binding(&pair, &proof()).is_ok());
    }

    #[test]
    fn proof_binding_branch_separation_and_current_exit_denied() {
        use erpx_platform_shared_server::public::{RecordId, UserId};
        let pair = pair("b".repeat(64));
        let mut wrong_branch = proof();
        wrong_branch.branch_approver_person_id = "person-other".to_owned();
        assert_eq!(
            binding(&pair, &wrong_branch).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut merged = proof();
        merged.branch_approver_person_id = merged.centre_approver_person_id.clone();
        merged.branch_approver_user_id = merged.centre_approver_user_id.clone();
        assert_eq!(
            binding(&pair, &merged).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut self_approved = proof();
        self_approved.branch_approver_person_id = pair.initiator_person_id.clone();
        self_approved.branch_approver_user_id = pair.initiator_user_id.clone();
        assert_eq!(
            binding(&pair, &self_approved).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut stale_agreement = proof();
        stale_agreement.agreement_ref = "agreement-old".to_owned();
        assert_eq!(
            binding(&pair, &stale_agreement).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut stale_grant = proof();
        stale_grant.grant_revision = "grant-old".to_owned();
        assert_eq!(
            binding(&pair, &stale_grant).unwrap_err().code,
            "DETACH_APPROVAL_STALE"
        );
        let mut unapproved = proof();
        unapproved.replacement_sign_in_approved = false;
        assert_eq!(
            binding(&pair, &unapproved).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut wrong_pair = proof();
        wrong_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            binding(&pair, &wrong_pair).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut stale_version = proof();
        stale_version.pair_version = 1;
        assert_eq!(
            binding(&pair, &stale_version).unwrap_err().code,
            "INSTALLATION_PAIR_REVISION_STALE"
        );
        let mut wrong_centre = proof();
        wrong_centre.centre_approver_user_id = UserId::new("user-other").unwrap();
        assert_eq!(
            binding(&pair, &wrong_centre).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut wrong_manifest = proof();
        wrong_manifest.manifest_ref = "manifest-other".to_owned();
        assert_eq!(
            binding(&pair, &wrong_manifest).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
    }

    #[test]
    fn proof_binding_company_state_and_operation_denied() {
        use erpx_identity_access_server::public::field_sharing::PairState;
        use erpx_platform_shared_server::public::CompanyId;
        let mut cross_company = pair("b".repeat(64));
        cross_company.peer_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            binding(&cross_company, &proof()).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut cross_initiator = pair("b".repeat(64));
        cross_initiator.initiator_company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            binding(&cross_initiator, &proof()).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut detached = pair("b".repeat(64));
        detached.state = PairState::Detached;
        assert_eq!(
            binding(&detached, &proof()).unwrap_err().code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut merged_refs = proof();
        merged_refs.rollback_plan_ref = "manifest-1".to_owned();
        assert_eq!(
            require_proof_binding(
                &pair("b".repeat(64)),
                &merged_refs,
                "person-branch",
                "user-branch",
                "person-peer",
                "user-peer",
                "manifest-1",
                "manifest-1",
            )
            .unwrap_err()
            .code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
        let mut pre_proposal = proof();
        pre_proposal.verified_at = 99;
        assert_eq!(
            binding(&pair("b".repeat(64)), &pre_proposal)
                .unwrap_err()
                .code,
            "DETACH_SUCCESSOR_PROOF_INVALID"
        );
    }

    #[test]
    fn version_agreement() {
        assert!(require_version(3, 3).is_ok());
        assert_eq!(
            require_version(4, 3).unwrap_err().code,
            "INSTALLATION_PAIR_REVISION_STALE"
        );
    }
}
