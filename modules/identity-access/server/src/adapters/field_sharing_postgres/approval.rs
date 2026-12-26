use super::{
    DetachSuccessorProofWrite, FieldSharingError, PgFieldSharing, detach_pair_not_found,
    detach_successor_proof_invalid, successor_proof_text,
};
use crate::application::field_sharing::DetachSuccessorProof;
use crate::domain::field_sharing::InstallationPair;
use erpx_platform_shared_server::public::UserId;
use std::collections::{BTreeMap, BTreeSet};

const DOMAIN: &[u8] = b"erpx-detach-successor-approval-v1";
const REPLACEMENT_STATEMENT: &[u8] = b"replacement-sign-in-approved";
const MAX_AGE_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApproverRole {
    Branch,
    Centre,
}

impl ApproverRole {
    pub fn parse_operator(value: &str) -> Result<Self, FieldSharingError> {
        match value {
            "branch" => Ok(Self::Branch),
            "centre" => Ok(Self::Centre),
            _ => Err(detach_successor_proof_invalid()),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Centre => "centre",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApproverPin {
    pair_id: String,
    company_id: String,
    role: ApproverRole,
    person_id: String,
    user_id: UserId,
    public_key: [u8; 32],
}

impl ApproverPin {
    pub fn new(
        pair_id: impl Into<String>,
        company_id: impl Into<String>,
        role: ApproverRole,
        person_id: impl Into<String>,
        user_id: &str,
        public_key_hex: &str,
    ) -> Result<Self, FieldSharingError> {
        let pair_id = pair_id.into();
        let company_id = company_id.into();
        let person_id = person_id.into();
        if !successor_proof_text(&pair_id)
            || !successor_proof_text(&company_id)
            || !successor_proof_text(&person_id)
        {
            return Err(detach_successor_proof_invalid());
        }
        let user_id = UserId::new(user_id).map_err(|_| detach_successor_proof_invalid())?;
        let bytes = hex::decode(public_key_hex).map_err(|_| detach_successor_proof_invalid())?;
        let public_key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| detach_successor_proof_invalid())?;
        if public_key.iter().all(|byte| *byte == 0) {
            return Err(detach_successor_proof_invalid());
        }
        Ok(Self {
            pair_id,
            company_id,
            role,
            person_id,
            user_id,
            public_key,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApproverPins {
    pins: Vec<ApproverPin>,
}

impl ApproverPins {
    pub fn new(pins: Vec<ApproverPin>) -> Result<Self, FieldSharingError> {
        let mut bindings = BTreeSet::new();
        let mut keys: BTreeMap<[u8; 32], (String, String)> = BTreeMap::new();
        for pin in &pins {
            let binding = (
                pin.pair_id.clone(),
                pin.company_id.clone(),
                pin.role.as_str(),
                pin.person_id.clone(),
                pin.user_id.as_str().to_owned(),
            );
            if !bindings.insert(binding) {
                return Err(detach_successor_proof_invalid());
            }
            let identity = (pin.person_id.clone(), pin.user_id.as_str().to_owned());
            if let Some(existing) = keys.insert(pin.public_key, identity.clone()) {
                if existing != identity {
                    return Err(detach_successor_proof_invalid());
                }
            }
        }
        Ok(Self { pins })
    }

    pub fn parse_operator_config(input: &str) -> Result<Self, FieldSharingError> {
        let mut pins = Vec::new();
        for line in input.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let mut pair_id: Option<String> = None;
            let mut company_id: Option<String> = None;
            let mut role: Option<ApproverRole> = None;
            let mut person_id: Option<String> = None;
            let mut user_id: Option<String> = None;
            let mut public_key_hex: Option<String> = None;
            for token in line.split_whitespace() {
                let Some((key, value)) = token.split_once('=') else {
                    return Err(detach_successor_proof_invalid());
                };
                if value.is_empty() {
                    return Err(detach_successor_proof_invalid());
                }
                let slot = match key {
                    "pair_id" => &mut pair_id,
                    "company_id" => &mut company_id,
                    "person_id" => &mut person_id,
                    "user_id" => &mut user_id,
                    "public_key_hex" => &mut public_key_hex,
                    "role" => {
                        if role.is_some() {
                            return Err(detach_successor_proof_invalid());
                        }
                        role = Some(ApproverRole::parse_operator(value)?);
                        continue;
                    }
                    _ => return Err(detach_successor_proof_invalid()),
                };
                if slot.is_some() {
                    return Err(detach_successor_proof_invalid());
                }
                *slot = Some(value.to_owned());
            }
            pins.push(ApproverPin::new(
                pair_id.ok_or_else(detach_successor_proof_invalid)?,
                company_id.ok_or_else(detach_successor_proof_invalid)?,
                role.ok_or_else(detach_successor_proof_invalid)?,
                person_id.ok_or_else(detach_successor_proof_invalid)?,
                &user_id.ok_or_else(detach_successor_proof_invalid)?,
                &public_key_hex.ok_or_else(detach_successor_proof_invalid)?,
            )?);
        }
        Self::new(pins)
    }

    pub fn empty() -> Self {
        Self { pins: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApproverAttestation {
    role: ApproverRole,
    person_id: String,
    user_id: UserId,
    signature: [u8; 64],
    signed_at_ms: i64,
}

impl ApproverAttestation {
    pub fn new(
        role: ApproverRole,
        person_id: impl Into<String>,
        user_id: &str,
        signature_hex: &str,
        signed_at_ms: i64,
    ) -> Result<Self, FieldSharingError> {
        let person_id = person_id.into();
        if !successor_proof_text(&person_id) || signed_at_ms <= 0 {
            return Err(detach_successor_proof_invalid());
        }
        let user_id = UserId::new(user_id).map_err(|_| detach_successor_proof_invalid())?;
        let bytes = hex::decode(signature_hex).map_err(|_| detach_successor_proof_invalid())?;
        let signature: [u8; 64] = bytes
            .try_into()
            .map_err(|_| detach_successor_proof_invalid())?;
        if signature.iter().all(|byte| *byte == 0) {
            return Err(detach_successor_proof_invalid());
        }
        Ok(Self {
            role,
            person_id,
            user_id,
            signature,
            signed_at_ms,
        })
    }
}

fn push_field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn push_number(out: &mut Vec<u8>, value: i64) {
    push_field(out, &value.to_be_bytes());
}

fn payload(
    pair: &InstallationPair,
    attestation: &ApproverAttestation,
    manifest_ref: &str,
    rollback_plan_ref: &str,
) -> Vec<u8> {
    let mut out = Vec::new();
    push_field(&mut out, DOMAIN);
    push_field(&mut out, b"detach-successor-approval");
    push_field(&mut out, pair.id.as_str().as_bytes());
    push_field(&mut out, pair.holding_id.as_str().as_bytes());
    push_field(&mut out, pair.company_id.as_str().as_bytes());
    push_field(&mut out, pair.initiator_company_id.as_str().as_bytes());
    push_field(&mut out, pair.peer_company_id.as_str().as_bytes());
    push_field(&mut out, pair.initiator_installation_id.as_str().as_bytes());
    push_field(&mut out, pair.peer_installation_id.as_str().as_bytes());
    push_field(&mut out, pair.peer_fingerprint.as_bytes());
    push_number(&mut out, pair.version);
    push_field(&mut out, pair.agreement_ref.as_bytes());
    push_field(&mut out, pair.grant_revision.as_bytes());
    push_field(&mut out, attestation.role.as_str().as_bytes());
    push_field(&mut out, attestation.person_id.as_bytes());
    push_field(&mut out, attestation.user_id.as_str().as_bytes());
    push_field(&mut out, manifest_ref.as_bytes());
    push_field(&mut out, rollback_plan_ref.as_bytes());
    push_field(&mut out, REPLACEMENT_STATEMENT);
    push_number(&mut out, attestation.signed_at_ms);
    out
}

fn verify_attestation(
    pins: &ApproverPins,
    pair: &InstallationPair,
    attestation: &ApproverAttestation,
    manifest_ref: &str,
    rollback_plan_ref: &str,
    now: i64,
) -> Result<[u8; 32], FieldSharingError> {
    if now <= 0
        || attestation.signed_at_ms <= 0
        || attestation.signed_at_ms > now
        || now.saturating_sub(attestation.signed_at_ms) > MAX_AGE_MS
        || attestation.signed_at_ms < pair.proposed_at
        || pair
            .decided_at
            .is_none_or(|decided_at| attestation.signed_at_ms < decided_at)
    {
        return Err(detach_successor_proof_invalid());
    }
    if attestation.signature.iter().all(|byte| *byte == 0)
        || attestation.person_id == pair.initiator_person_id
        || attestation.user_id == pair.initiator_user_id
    {
        return Err(detach_successor_proof_invalid());
    }
    if attestation.role == ApproverRole::Centre
        && (pair.peer_approver_person_id.as_deref() != Some(attestation.person_id.as_str())
            || pair.peer_approver_user_id.as_ref() != Some(&attestation.user_id))
    {
        return Err(detach_successor_proof_invalid());
    }
    let body = payload(pair, attestation, manifest_ref, rollback_plan_ref);
    for pin in &pins.pins {
        if pin.pair_id == pair.id.as_str()
            && pin.company_id == pair.company_id.as_str()
            && pin.role == attestation.role
            && pin.person_id == attestation.person_id
            && pin.user_id == attestation.user_id
        {
            let verifier =
                ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pin.public_key);
            if verifier.verify(&body, &attestation.signature).is_ok() {
                return Ok(pin.public_key);
            }
        }
    }
    Err(detach_successor_proof_invalid())
}

fn verified_at(branch: &ApproverAttestation, centre: &ApproverAttestation) -> i64 {
    branch.signed_at_ms.max(centre.signed_at_ms)
}

impl PgFieldSharing<'_> {
    pub async fn record_detach_successor_proof_authenticated(
        &mut self,
        pair_id: &str,
        pins: &ApproverPins,
        branch: &ApproverAttestation,
        centre: &ApproverAttestation,
        manifest_ref: &str,
        rollback_plan_ref: &str,
    ) -> Result<DetachSuccessorProof, FieldSharingError> {
        self.ready().await?;
        if pins.is_empty()
            || branch.role != ApproverRole::Branch
            || centre.role != ApproverRole::Centre
            || branch.person_id == centre.person_id
            || branch.user_id == centre.user_id
            || !successor_proof_text(manifest_ref)
            || !successor_proof_text(rollback_plan_ref)
            || manifest_ref == rollback_plan_ref
        {
            return Err(detach_successor_proof_invalid());
        }
        let Some(pair) = Self::fetch_pair(&mut *self.connection, pair_id, true).await? else {
            return Err(detach_pair_not_found());
        };
        let now = sqlx::query_scalar::<_, i64>(
            "SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint",
        )
        .fetch_one(&mut *self.connection)
        .await?;
        if now <= 0 {
            return Err(detach_successor_proof_invalid());
        }
        let branch_key =
            verify_attestation(pins, &pair, branch, manifest_ref, rollback_plan_ref, now)?;
        let centre_key =
            verify_attestation(pins, &pair, centre, manifest_ref, rollback_plan_ref, now)?;
        if branch_key == centre_key {
            return Err(detach_successor_proof_invalid());
        }
        let write = DetachSuccessorProofWrite {
            branch_approver_person_id: branch.person_id.clone(),
            branch_approver_user_id: branch.user_id.clone(),
            centre_approver_person_id: centre.person_id.clone(),
            centre_approver_user_id: centre.user_id.clone(),
            manifest_ref: manifest_ref.to_owned(),
            rollback_plan_ref: rollback_plan_ref.to_owned(),
            replacement_sign_in_approved: true,
            verified_at: verified_at(branch, centre),
        };
        self.record_detach_successor_proof(pair_id, pair.version, &pair.grant_revision, now, &write)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{InstallationId, PairState};
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId};

    const NOW: i64 = 1_000_000;
    const SEED_BRANCH: [u8; 32] = [21u8; 32];
    const SEED_CENTRE: [u8; 32] = [22u8; 32];

    fn pair(version: i64) -> InstallationPair {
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
            grant_revision: "a".repeat(64),
            state: PairState::Active,
            version,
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

    fn public_key(seed: &[u8; 32]) -> [u8; 32] {
        use ring::signature::KeyPair;
        let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).unwrap();
        let bytes = key_pair.public_key().as_ref();
        let mut out = [0u8; 32];
        out.copy_from_slice(bytes);
        out
    }

    fn sign(seed: &[u8; 32], body: &[u8]) -> Vec<u8> {
        let key_pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(seed).unwrap();
        key_pair.sign(body).as_ref().to_vec()
    }

    fn attestation(
        pair: &InstallationPair,
        role: ApproverRole,
        person: &str,
        user: &str,
        seed: &[u8; 32],
        signed_at: i64,
    ) -> ApproverAttestation {
        let draft = ApproverAttestation {
            role,
            person_id: person.to_owned(),
            user_id: UserId::new(user).unwrap(),
            signature: [0u8; 64],
            signed_at_ms: signed_at,
        };
        let body = payload(pair, &draft, "manifest-1", "rollback-1");
        ApproverAttestation::new(
            role,
            person,
            user,
            &hex::encode(sign(seed, &body)),
            signed_at,
        )
        .unwrap()
    }

    fn pins() -> ApproverPins {
        ApproverPins::new(vec![
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &hex::encode(public_key(&SEED_BRANCH)),
            )
            .unwrap(),
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Centre,
                "person-centre",
                "user-centre",
                &hex::encode(public_key(&SEED_CENTRE)),
            )
            .unwrap(),
        ])
        .unwrap()
    }

    #[test]
    fn both_attestations_verify_with_distinct_keys() {
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW - 1_000,
        );
        let centre = attestation(
            &pair,
            ApproverRole::Centre,
            "person-centre",
            "user-centre",
            &SEED_CENTRE,
            NOW - 500,
        );
        let pins = pins();
        let branch_key =
            verify_attestation(&pins, &pair, &branch, "manifest-1", "rollback-1", NOW).unwrap();
        let centre_key =
            verify_attestation(&pins, &pair, &centre, "manifest-1", "rollback-1", NOW).unwrap();
        assert_eq!(branch_key, public_key(&SEED_BRANCH));
        assert_eq!(centre_key, public_key(&SEED_CENTRE));
        assert_ne!(branch_key, centre_key);
    }

    #[test]
    fn verified_at_is_later_signature_time() {
        let pair = pair(2);
        let branch_early = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW - 1_000,
        );
        let centre_late = attestation(
            &pair,
            ApproverRole::Centre,
            "person-centre",
            "user-centre",
            &SEED_CENTRE,
            NOW - 500,
        );
        assert_eq!(verified_at(&branch_early, &centre_late), NOW - 500);
        assert_eq!(verified_at(&centre_late, &branch_early), NOW - 500);
    }

    #[test]
    fn payload_binds_replacement_statement() {
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        let body = payload(&pair, &branch, "manifest-1", "rollback-1");
        assert!(
            body.windows(REPLACEMENT_STATEMENT.len())
                .any(|window| window == REPLACEMENT_STATEMENT)
        );
    }

    #[test]
    fn unpinned_and_misscoped_keys_fail() {
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(
                &ApproverPins::empty(),
                &pair,
                &branch,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
        let wrong_company = ApproverPins::new(vec![
            ApproverPin::new(
                "pair-1",
                "company-2",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &hex::encode(public_key(&SEED_BRANCH)),
            )
            .unwrap(),
        ])
        .unwrap();
        assert!(
            verify_attestation(
                &wrong_company,
                &pair,
                &branch,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
        let wrong_pair = ApproverPins::new(vec![
            ApproverPin::new(
                "pair-2",
                "company-1",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &hex::encode(public_key(&SEED_BRANCH)),
            )
            .unwrap(),
        ])
        .unwrap();
        assert!(
            verify_attestation(&wrong_pair, &pair, &branch, "manifest-1", "rollback-1", NOW,)
                .is_err()
        );
    }

    #[test]
    fn tampered_manifest_and_role_swapped_signer_fail() {
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(&pins(), &pair, &branch, "manifest-2", "rollback-1", NOW).is_err()
        );
        let centre_by_branch = attestation(
            &pair,
            ApproverRole::Centre,
            "person-centre",
            "user-centre",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(
                &pins(),
                &pair,
                &centre_by_branch,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn stale_future_and_pre_proposal_attestations_fail() {
        let pair = pair(2);
        let pins = pins();
        for signed_at in [99, NOW - MAX_AGE_MS - 1, NOW + 1] {
            let draft = ApproverAttestation {
                role: ApproverRole::Branch,
                person_id: "person-branch".to_owned(),
                user_id: UserId::new("user-branch").unwrap(),
                signature: [0u8; 64],
                signed_at_ms: signed_at,
            };
            let body = payload(&pair, &draft, "manifest-1", "rollback-1");
            let mut signature = [0u8; 64];
            signature.copy_from_slice(&sign(&SEED_BRANCH, &body));
            let branch = ApproverAttestation {
                signature,
                ..draft
            };
            assert!(
                verify_attestation(&pins, &pair, &branch, "manifest-1", "rollback-1", NOW).is_err()
            );
        }
    }

    #[test]
    fn attestation_signed_before_current_agreement_decision_fails() {
        let pair = pair(2);
        let pins = pins();
        let old_decision = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            150,
        );
        assert!(
            verify_attestation(&pins, &pair, &old_decision, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
        let current_decision = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            200,
        );
        assert!(
            verify_attestation(
                &pins,
                &pair,
                &current_decision,
                "manifest-1",
                "rollback-1",
                NOW
            )
            .is_ok()
        );
        let mut undecided = pair.clone();
        undecided.decided_at = None;
        let fresh = attestation(
            &undecided,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(&pins, &undecided, &fresh, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
    }

    #[test]
    fn signature_for_other_pair_version_fails() {
        let branch = attestation(
            &pair(2),
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(&pins(), &pair(3), &branch, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
    }

    #[test]
    fn signature_for_other_participant_pair_or_agreement_revision_fails() {
        let branch = attestation(
            &pair(2),
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        let pins = pins();
        let mut other_peer = pair(2);
        other_peer.peer_installation_id = InstallationId::new("install-c").unwrap();
        assert!(
            verify_attestation(&pins, &other_peer, &branch, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
        let mut other_fingerprint = pair(2);
        other_fingerprint.peer_fingerprint = "c".repeat(64);
        assert!(
            verify_attestation(
                &pins,
                &other_fingerprint,
                &branch,
                "manifest-1",
                "rollback-1",
                NOW
            )
            .is_err()
        );
        let mut other_agreement = pair(2);
        other_agreement.agreement_ref = "agreement-2".to_owned();
        assert!(
            verify_attestation(
                &pins,
                &other_agreement,
                &branch,
                "manifest-1",
                "rollback-1",
                NOW
            )
            .is_err()
        );
        let mut other_revision = pair(2);
        other_revision.grant_revision = "b".repeat(64);
        assert!(
            verify_attestation(&pins, &other_revision, &branch, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
    }

    #[test]
    fn signature_replayed_on_reversed_direction_pair_fails() {
        let branch = attestation(
            &pair(2),
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        let pins = pins();
        let mut reversed = pair(2);
        reversed.initiator_installation_id = InstallationId::new("install-b").unwrap();
        reversed.peer_installation_id = InstallationId::new("install-a").unwrap();
        assert!(
            verify_attestation(&pins, &reversed, &branch, "manifest-1", "rollback-1", NOW)
                .is_err()
        );
        let fresh = attestation(
            &reversed,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(&pins, &reversed, &fresh, "manifest-1", "rollback-1", NOW).is_ok()
        );
    }

    #[test]
    fn pin_set_rejects_duplicate_binding_and_shared_key_across_persons() {
        let pin = ApproverPin::new(
            "pair-1",
            "company-1",
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &hex::encode(public_key(&SEED_BRANCH)),
        )
        .unwrap();
        assert!(ApproverPins::new(vec![pin.clone(), pin]).is_err());
        let shared = ApproverPin::new(
            "pair-1",
            "company-1",
            ApproverRole::Centre,
            "person-centre",
            "user-centre",
            &hex::encode(public_key(&SEED_BRANCH)),
        )
        .unwrap();
        assert!(
            ApproverPins::new(vec![
                ApproverPin::new(
                    "pair-1",
                    "company-1",
                    ApproverRole::Branch,
                    "person-branch",
                    "user-branch",
                    &hex::encode(public_key(&SEED_BRANCH)),
                )
                .unwrap(),
                shared,
            ])
            .is_err()
        );
    }

    #[test]
    fn operator_config_parses_trusted_pins_and_denies_unknowns_and_duplicates() {
        let valid = format!(
            "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={}\npair_id=pair-1 company_id=company-1 role=centre person_id=person-centre user_id=user-centre public_key_hex={}\n",
            hex::encode(public_key(&SEED_BRANCH)),
            hex::encode(public_key(&SEED_CENTRE)),
        );
        let parsed = ApproverPins::parse_operator_config(&valid).unwrap();
        assert_eq!(parsed.pins.len(), 2);
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(&parsed, &pair, &branch, "manifest-1", "rollback-1", NOW).is_ok()
        );
        assert!(ApproverPins::parse_operator_config("").unwrap().is_empty());
        let branch_key = hex::encode(public_key(&SEED_BRANCH));
        for bad in [
            format!(
                "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={branch_key} unknown=x"
            ),
            format!(
                "pair_id=pair-1 pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={branch_key}"
            ),
            format!(
                "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch"
            ),
            format!(
                "pair_id=pair-1 company_id=company-1 role=peer person_id=person-branch user_id=user-branch public_key_hex={branch_key}"
            ),
            format!(
                "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={branch_key} stray"
            ),
            format!(
                "pair_id= company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={branch_key}"
            ),
            format!(
                "pair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={branch_key}\npair_id=pair-1 company_id=company-1 role=branch person_id=person-branch user_id=user-branch public_key_hex={}",
                hex::encode(public_key(&SEED_CENTRE))
            ),
        ] {
            assert!(ApproverPins::parse_operator_config(&bad).is_err(), "{bad}");
        }
        assert!(
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &branch_key,
            )
            .is_ok()
        );
        assert!(
            ApproverPins::new(vec![
                ApproverPin::new(
                    "pair-1",
                    "company-1",
                    ApproverRole::Branch,
                    "person-branch",
                    "user-branch",
                    &branch_key,
                )
                .unwrap(),
                ApproverPin::new(
                    "pair-1",
                    "company-1",
                    ApproverRole::Branch,
                    "person-branch",
                    "user-branch",
                    &hex::encode(public_key(&SEED_CENTRE)),
                )
                .unwrap(),
            ])
            .is_err()
        );
    }

    #[test]
    fn construction_rejects_bad_material() {
        assert!(
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &hex::encode([0u8; 32]),
            )
            .is_err()
        );
        assert!(
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                "aa",
            )
            .is_err()
        );
        assert!(
            ApproverAttestation::new(
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                "ab",
                NOW,
            )
            .is_err()
        );
        assert!(
            ApproverAttestation::new(
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &"ab".repeat(64),
                0,
            )
            .is_err()
        );
        assert!(
            ApproverAttestation::new(
                ApproverRole::Branch,
                "bad person",
                "user-branch",
                &"ab".repeat(64),
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn attestation_rejects_unsigned_zero_signature() {
        assert!(
            ApproverAttestation::new(
                ApproverRole::Branch,
                "person-branch",
                "user-branch",
                &hex::encode([0u8; 64]),
                NOW,
            )
            .is_err()
        );
        let pair = pair(2);
        let unsigned = ApproverAttestation {
            role: ApproverRole::Branch,
            person_id: "person-branch".to_owned(),
            user_id: UserId::new("user-branch").unwrap(),
            signature: [0u8; 64],
            signed_at_ms: NOW,
        };
        assert!(
            verify_attestation(&pins(), &pair, &unsigned, "manifest-1", "rollback-1", NOW).is_err()
        );
    }

    #[test]
    fn attestation_initiator_substitution_fails() {
        let pair = pair(2);
        let initiator_pins = ApproverPins::new(vec![
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Branch,
                "person-initiator",
                "user-initiator",
                &hex::encode(public_key(&SEED_BRANCH)),
            )
            .unwrap(),
        ])
        .unwrap();
        let initiator = attestation(
            &pair,
            ApproverRole::Branch,
            "person-initiator",
            "user-initiator",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(
                &initiator_pins,
                &pair,
                &initiator,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn attestation_centre_non_peer_substitution_fails() {
        let pair = pair(2);
        let other_pins = ApproverPins::new(vec![
            ApproverPin::new(
                "pair-1",
                "company-1",
                ApproverRole::Centre,
                "person-other",
                "user-other",
                &hex::encode(public_key(&SEED_CENTRE)),
            )
            .unwrap(),
        ])
        .unwrap();
        let other_centre = attestation(
            &pair,
            ApproverRole::Centre,
            "person-other",
            "user-other",
            &SEED_CENTRE,
            NOW,
        );
        assert!(
            verify_attestation(
                &other_pins,
                &pair,
                &other_centre,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
    }

    #[test]
    fn attestation_user_and_role_substitution_fail() {
        let pair = pair(2);
        let branch = attestation(
            &pair,
            ApproverRole::Branch,
            "person-branch",
            "user-branch",
            &SEED_BRANCH,
            NOW,
        );
        let user_swapped = ApproverAttestation {
            role: branch.role,
            person_id: branch.person_id.clone(),
            user_id: UserId::new("user-centre").unwrap(),
            signature: branch.signature,
            signed_at_ms: branch.signed_at_ms,
        };
        assert!(
            verify_attestation(
                &pins(),
                &pair,
                &user_swapped,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
        let centre_signed_by_branch = attestation(
            &pair,
            ApproverRole::Centre,
            "person-centre",
            "user-centre",
            &SEED_BRANCH,
            NOW,
        );
        assert!(
            verify_attestation(
                &pins(),
                &pair,
                &centre_signed_by_branch,
                "manifest-1",
                "rollback-1",
                NOW,
            )
            .is_err()
        );
    }
}
