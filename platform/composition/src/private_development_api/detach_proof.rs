use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use erpx_identity_access_server::public::field_sharing::{
    ApproverAttestation, ApproverPins, ApproverRole, DetachSuccessorProof, FieldSharingError,
    InstallationPair, InstallationPairRepository, PgFieldSharing, fingerprint_mismatch,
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

fn require_version(actual: i64, expected: i64) -> Result<(), BusinessError> {
    if actual != expected {
        return Err(pair_revision_stale());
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
    use crate::pair_command_transport::{hex64, sender_unauthenticated, sha256_hex, unhex};
    if !hex64(&sender.fingerprint) {
        return Err(sender_unauthenticated());
    }
    if let Some(public_key) = &sender.public_key {
        let bound = unhex(public_key).is_some_and(|bytes| sha256_hex(&bytes) == sender.fingerprint);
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
    if let Some(local) = local {
        if sender.installation_id == local.installation_id {
            return Err(sender_unauthenticated());
        }
        let local_is_peer = local.installation_id == pair.peer_installation_id.as_str();
        let local_is_initiator = local.installation_id == pair.initiator_installation_id.as_str();
        if !local_is_peer && !local_is_initiator {
            return Err(sender_unauthenticated());
        }
        if local_is_peer && local.fingerprint != pair.peer_fingerprint {
            return Err(sender_unauthenticated());
        }
    }
    Ok(())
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
                    require_version(proof.pair_version, expected_version)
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

    #[test]
    fn version_agreement() {
        assert!(require_version(3, 3).is_ok());
        assert_eq!(
            require_version(4, 3).unwrap_err().code,
            "INSTALLATION_PAIR_REVISION_STALE"
        );
    }
}
