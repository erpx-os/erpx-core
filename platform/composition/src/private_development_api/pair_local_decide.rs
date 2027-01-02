use super::*;

#[cfg(feature = "existing-business")]
use crate::pair_command_transport::{
    PairHandshakeConfirmWire, PairHandshakeDenyWire, handshake_auth, handshake_receipt_wire,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    field_sharing::{
        DecidePair, InstallationPair, InstallationPairRepository, PAIR_MANAGE_PERMISSION,
        PairState, cross_company_forbidden, decide_installation_pair, pair_state_invalid,
        require_pair_manage,
    },
};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::UserId;

#[cfg(feature = "existing-business")]
#[derive(Clone)]
pub struct PairLocalDecideState {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub policy: Arc<AccountPolicy>,
    pub backend: Arc<crate::pair_command_transport::PairCommandBackend>,
    pub pool: DatabasePool,
    pub holding_id: HoldingId,
    pub signer: Arc<handshake_auth::HandshakeSigner>,
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PairLocalDecideRequest {
    pub decision: String,
    pub peer_fingerprint: String,
    pub peer_grant_revision: String,
    pub expected_version: i64,
    #[serde(default)]
    pub deny_reason_code: Option<String>,
}

#[cfg(feature = "existing-business")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairLocalApprover {
    pub person_id: String,
    pub user_id: UserId,
}

#[cfg(feature = "existing-business")]
pub enum PairLocalDecideOutcome {
    Approved(InstallationPair, PairHandshakeConfirmWire),
    Denied(PairHandshakeDenyWire),
}

#[cfg(feature = "existing-business")]
fn pair_local_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

#[cfg(feature = "existing-business")]
fn pair_local_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAIR_LOCAL_DECIDE_INVALID",
        "Review the installation pair decision and try again.",
    )
}

#[cfg(feature = "existing-business")]
fn pair_local_scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAIR_DECIDE_SCOPE_REQUIRED",
        "Select an authorized installation-pair workspace.",
    )
}

#[cfg(feature = "existing-business")]
fn pair_local_unavailable() -> BusinessError {
    pos_pair_unavailable()
}

#[cfg(feature = "existing-business")]
pub async fn decide_pair_local<R>(
    repository: &mut R,
    signer: &handshake_auth::HandshakeSigner,
    pair_id: &str,
    request: &PairLocalDecideRequest,
    approver: &PairLocalApprover,
    now: i64,
) -> Result<PairLocalDecideOutcome, R::Error>
where
    R: InstallationPairRepository,
{
    let pair = match repository.load_pair(pair_id).await? {
        Some(pair) => pair,
        None => return Err(pair_local_not_found().into()),
    };
    if pair.holding_id != *signer.holding_id() || pair.company_id != *signer.company_id() {
        return Err(cross_company_forbidden().into());
    }
    match request.decision.as_str() {
        "approve" => {
            let decide = DecidePair {
                approver_person_id: approver.person_id.clone(),
                approver_user_id: approver.user_id.clone(),
                peer_fingerprint: request.peer_fingerprint.clone(),
                peer_grant_revision: request.peer_grant_revision.clone(),
                expected_version: request.expected_version,
            };
            let pair = decide_installation_pair(repository, pair_id, &decide, now).await?;
            let confirm = signer
                .confirm_wire(&pair, &approver.person_id, &approver.user_id, now)
                .map_err(|error| error.into())?;
            Ok(PairLocalDecideOutcome::Approved(pair, confirm))
        }
        "deny" => {
            if pair.state != PairState::Proposed {
                return Err(pair_state_invalid().into());
            }
            let reason = request
                .deny_reason_code
                .as_deref()
                .filter(|code| !code.is_empty())
                .unwrap_or("INSTALLATION_PAIR_DECISION_DENIED");
            let deny = signer
                .deny_wire(pair_id, reason, now)
                .map_err(|error| error.into())?;
            Ok(PairLocalDecideOutcome::Denied(deny))
        }
        _ => Err(pair_local_invalid().into()),
    }
}

#[cfg(feature = "existing-business")]
fn pair_local_signer(
    local: &LocalInstallationIdentity,
    holding_id: &HoldingId,
    company_id: &CompanyId,
) -> Option<handshake_auth::HandshakeSigner> {
    let secret = decode_hex64(&local.secret_key)?;
    let seed: [u8; 32] = secret.as_slice().try_into().ok()?;
    handshake_auth::HandshakeSigner::from_seed(
        seed,
        local.installation_id(),
        holding_id.clone(),
        company_id.clone(),
    )
    .ok()
}

#[cfg(feature = "existing-business")]
pub(crate) fn pair_local_signer_for(
    configuration: &DevelopmentApiConfiguration,
) -> Option<handshake_auth::HandshakeSigner> {
    if configuration.holdings.len() != 1 {
        return None;
    }
    let local = configuration.installation.as_ref()?;
    let holding_id = &configuration.holdings[0].registration.holding_id;
    let companies = configuration.finance_journal_reads.get(holding_id)?;
    if companies.len() != 1 {
        return None;
    }
    let company_id = companies.iter().next()?;
    pair_local_signer(local, holding_id, company_id)
}

#[cfg(feature = "existing-business")]
fn pair_local_approver(
    current: &AuthorizedWorkContext,
    holding_id: &HoldingId,
) -> Result<PairLocalApprover, BusinessError> {
    require_pair_manage(current)?;
    if current.holding_id() != holding_id {
        return Err(pair_local_scope());
    }
    let person_id = current.person_id().ok_or_else(pair_local_scope)?;
    Ok(PairLocalApprover {
        person_id: person_id.as_str().to_owned(),
        user_id: current.user_id().clone(),
    })
}

#[cfg(feature = "existing-business")]
fn pair_local_decide_error(error: &BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

#[cfg(feature = "existing-business")]
async fn pair_local_decide(
    State(state): State<PairLocalDecideState>,
    axum::extract::Path(pair_id): axum::extract::Path<String>,
    headers: axum::http::HeaderMap,
    Json(request): Json<PairLocalDecideRequest>,
) -> Response {
    let host = match fa_header_str(&headers, "host") {
        Some(host) => host.to_owned(),
        None => return pair_local_decide_error(&fa_unauthenticated()),
    };
    let inbound = match parse_inbound_account_request(&state.policy, &headers) {
        Ok(inbound) => inbound,
        Err(error) => return pair_local_decide_error(&error),
    };
    if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
        return pair_local_decide_error(&fa_unauthenticated());
    }
    let expected_origin = inbound.expected_origin().to_owned();
    let origin = match unique_request_header(&headers, "origin") {
        Ok(origin) => origin,
        Err(error) => return pair_local_decide_error(&error),
    };
    if origin != Some(expected_origin.as_str()) {
        return pair_local_decide_error(&origin_forbidden());
    }
    let key = match unique_request_header(&headers, "idempotency-key") {
        Ok(key) => key,
        Err(error) => return pair_local_decide_error(&error),
    };
    if key.is_none_or(|key| key.is_empty()) {
        return pair_local_decide_error(&idempotency_key_required());
    }
    let branch_slug = match fa_optional_slug(&headers, "x-erpx-workspace-branch") {
        Ok(slug) => slug,
        Err(error) => return pair_local_decide_error(&error),
    };
    let department_slug = match fa_optional_slug(&headers, "x-erpx-workspace-department") {
        Ok(slug) => slug,
        Err(error) => return pair_local_decide_error(&error),
    };
    let workspace =
        match CapturedHoldingMutation::capture(&headers, branch_slug, department_slug).resolve()
        {
            Ok(workspace) => workspace,
            Err(error) => return pair_local_decide_error(&error),
        };
    let target_holding = state.holding_id.clone();
    let authority = state
        .authorizer
        .execute(
            &host,
            inbound.into_proof(),
            workspace,
            WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::Exact(PAIR_MANAGE_PERMISSION.to_owned()),
                module: Some("identity_access".to_owned()),
                destination: "installation-pairs/decide".to_owned(),
                api: true,
            },
            move |_connection, current| {
                let target_holding = target_holding.clone();
                Box::pin(async move {
                    pair_local_approver(&current, &target_holding)
                        .map_err(PgTransactionError::Business)
                })
            },
        )
        .await;
    let approver = match authority {
        Ok(approver) => approver,
        Err(PgTransactionError::Business(error)) => return pair_local_decide_error(&error),
        Err(PgTransactionError::Persistence(_)) => {
            return pair_local_decide_error(&pair_local_unavailable());
        }
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    let signer = state.signer.clone();
    let outcome = PgUnitOfWork::new(state.pool.clone())
        .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let signer = signer.clone();
            let pair_id = pair_id.clone();
            let request = request.clone();
            let approver = approver.clone();
            Box::pin(async move {
                let mut repository =
                    erpx_identity_access_server::public::field_sharing::PgFieldSharing::new(
                        &mut *connection,
                    );
                decide_pair_local(
                    &mut repository,
                    &signer,
                    &pair_id,
                    &request,
                    &approver,
                    now,
                )
                .await
            })
        })
        .await;
    match outcome {
        Ok(PairLocalDecideOutcome::Approved(pair, confirm)) => Json(serde_json::json!({
            "pair_id": pair.id.as_str(),
            "state": pair.state.as_str(),
            "version": pair.version,
            "receipt": handshake_receipt_wire(&pair),
            "confirm": confirm,
        }))
        .into_response(),
        Ok(PairLocalDecideOutcome::Denied(deny)) => Json(deny).into_response(),
        Err(PgTransactionError::Business(error)) => pair_local_decide_error(&error),
        Err(PgTransactionError::Persistence(_)) => {
            pair_local_decide_error(&pair_local_unavailable())
        }
    }
}

#[cfg(feature = "existing-business")]
pub fn pair_local_decide_router(state: PairLocalDecideState) -> Router {
    Router::new()
        .route(
            "/installation-pairs/{pair_id}/decide",
            post(pair_local_decide),
        )
        .with_state(state)
}

#[cfg(all(test, feature = "existing-business"))]
mod pair_handshake_local_tests {
    use super::*;
    use crate::pair_command_transport::confirm_pair_handshake_destination;
    use crate::pair_handshake::apply_signed_deny;
    use erpx_identity_access_server::public::field_sharing::{
        FieldSharingError, FieldSharingPolicy, InstallationId, PairFuture,
    };
    use erpx_platform_shared_server::public::RecordId;

    const NOW: i64 = 2_000_000;

    fn peer_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [7u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap()
    }

    fn initiator_signer() -> handshake_auth::HandshakeSigner {
        handshake_auth::HandshakeSigner::from_seed(
            [3u8; 32],
            "install-a",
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

    fn approver() -> PairLocalApprover {
        PairLocalApprover {
            person_id: "person-peer".to_owned(),
            user_id: UserId::new("user-peer").unwrap(),
        }
    }

    fn approve_request(pair: &InstallationPair) -> PairLocalDecideRequest {
        PairLocalDecideRequest {
            decision: "approve".to_owned(),
            peer_fingerprint: pair.peer_fingerprint.clone(),
            peer_grant_revision: pair.grant_revision.clone(),
            expected_version: pair.version,
            deny_reason_code: None,
        }
    }

    fn deny_request() -> PairLocalDecideRequest {
        PairLocalDecideRequest {
            decision: "deny".to_owned(),
            peer_fingerprint: String::new(),
            peer_grant_revision: String::new(),
            expected_version: 1,
            deny_reason_code: Some("INSTALLATION_PAIR_DECISION_DENIED".to_owned()),
        }
    }

    #[tokio::test]
    async fn local_decide_approves_and_confirm_activates_initiator_row() {
        let peer = peer_signer();
        let initiator = initiator_signer();
        let pair = proposed_pair(initiator.fingerprint());
        let request = approve_request(&pair);
        let mut repo = FakeRepo {
            pair: Some(pair),
        };
        let outcome = decide_pair_local(&mut repo, &peer, "pair-1", &request, &approver(), NOW)
            .await
            .unwrap();
        let PairLocalDecideOutcome::Approved(active, confirm) = outcome else {
            panic!("approve outcome required");
        };
        assert_eq!(active.state, PairState::Active);
        assert_eq!(active.version, 2);
        assert_eq!(
            active.peer_approver_user_id,
            Some(UserId::new("user-peer").unwrap())
        );
        handshake_auth::verify_confirm(&confirm).unwrap();
        let mut initiator_repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let activated =
            confirm_pair_handshake_destination(&mut initiator_repo, &confirm, NOW)
                .await
                .unwrap();
        assert_eq!(activated.state, PairState::Active);
        assert_eq!(activated.version, 2);
        assert_eq!(activated.grant_revision, active.grant_revision);
        assert_eq!(activated.agreement_ref, active.agreement_ref);
    }

    #[tokio::test]
    async fn local_decide_deny_dispatches_signed_deny_and_initiator_revokes() {
        let peer = peer_signer();
        let initiator = initiator_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(initiator.fingerprint())),
        };
        let outcome = decide_pair_local(&mut repo, &peer, "pair-1", &deny_request(), &approver(), NOW)
            .await
            .unwrap();
        let PairLocalDecideOutcome::Denied(deny) = outcome else {
            panic!("deny outcome required");
        };
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 1);
        handshake_auth::verify_deny(&deny).unwrap();
        let mut initiator_repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        let revoked = apply_signed_deny(&mut initiator_repo, &deny, NOW)
            .await
            .unwrap();
        assert_eq!(revoked.state, PairState::Revoked);
        assert_eq!(revoked.version, 2);
    }

    #[tokio::test]
    async fn local_decide_rejects_self_approval_wrong_fingerprint_stale_and_expired() {
        let peer = peer_signer();
        let initiator = initiator_signer();
        let pair = proposed_pair(initiator.fingerprint());
        let request = approve_request(&pair);
        let self_approver = PairLocalApprover {
            person_id: "person-initiator".to_owned(),
            user_id: UserId::new("user-initiator").unwrap(),
        };
        let mut repo = FakeRepo {
            pair: Some(pair.clone()),
        };
        assert!(
            decide_pair_local(&mut repo, &peer, "pair-1", &request, &self_approver, NOW)
                .await
                .is_err()
        );
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        let mut wrong_fingerprint = request.clone();
        wrong_fingerprint.peer_fingerprint = "b".repeat(64);
        let mut repo = FakeRepo {
            pair: Some(pair.clone()),
        };
        assert!(
            decide_pair_local(&mut repo, &peer, "pair-1", &wrong_fingerprint, &approver(), NOW)
                .await
                .is_err()
        );
        assert_eq!(repo.pair.as_ref().unwrap().version, 1);
        let mut stale = request.clone();
        stale.expected_version = 9;
        let mut repo = FakeRepo {
            pair: Some(pair.clone()),
        };
        assert!(
            decide_pair_local(&mut repo, &peer, "pair-1", &stale, &approver(), NOW)
                .await
                .is_err()
        );
        assert_eq!(repo.pair.as_ref().unwrap().state, PairState::Proposed);
        let mut expired = pair;
        expired.expires_at = Some(NOW - 1);
        let expired_request = approve_request(&expired);
        let mut repo = FakeRepo { pair: Some(expired) };
        assert!(
            decide_pair_local(
                &mut repo,
                &peer,
                "pair-1",
                &expired_request,
                &approver(),
                NOW
            )
            .await
            .is_err()
        );
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Proposed);
        assert_eq!(stored.version, 1);
    }

    #[tokio::test]
    async fn local_decide_replay_approve_is_refused() {
        let peer = peer_signer();
        let initiator = initiator_signer();
        let pair = proposed_pair(initiator.fingerprint());
        let request = approve_request(&pair);
        let mut repo = FakeRepo {
            pair: Some(pair),
        };
        decide_pair_local(&mut repo, &peer, "pair-1", &request, &approver(), NOW)
            .await
            .unwrap();
        assert!(
            decide_pair_local(&mut repo, &peer, "pair-1", &request, &approver(), NOW)
                .await
                .is_err()
        );
        let stored = repo.pair.as_ref().unwrap();
        assert_eq!(stored.state, PairState::Active);
        assert_eq!(stored.version, 2);
    }

    #[tokio::test]
    async fn tampered_and_wrong_key_deny_leave_initiator_proposed() {
        let peer = peer_signer();
        let initiator = initiator_signer();
        let mut repo = FakeRepo {
            pair: Some(proposed_pair(initiator.fingerprint())),
        };
        let outcome = decide_pair_local(&mut repo, &peer, "pair-1", &deny_request(), &approver(), NOW)
            .await
            .unwrap();
        let PairLocalDecideOutcome::Denied(deny) = outcome else {
            panic!("deny outcome required");
        };
        let mut tampered = deny.clone();
        tampered.reason_code = "TAMPERED".to_owned();
        let mut initiator_repo = FakeRepo {
            pair: Some(proposed_pair(peer.fingerprint())),
        };
        assert!(
            apply_signed_deny(&mut initiator_repo, &tampered, NOW)
                .await
                .is_err()
        );
        assert_eq!(
            initiator_repo.pair.as_ref().unwrap().state,
            PairState::Proposed
        );
        let wrong_key = handshake_auth::HandshakeSigner::from_seed(
            [11u8; 32],
            "install-b",
            HoldingId::new("holding-1").unwrap(),
            CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        let wrong_deny = wrong_key
            .deny_wire("pair-1", "INSTALLATION_PAIR_DECISION_DENIED", NOW)
            .unwrap();
        assert!(
            apply_signed_deny(&mut initiator_repo, &wrong_deny, NOW)
                .await
                .is_err()
        );
        assert_eq!(initiator_repo.pair.as_ref().unwrap().version, 1);
    }

    #[test]
    fn local_identity_seed_builds_matching_signer() {
        let identity =
            LocalInstallationIdentity::from_secret("install-x".to_owned(), "07".repeat(32));
        let signer = pair_local_signer(
            &identity,
            &HoldingId::new("holding-1").unwrap(),
            &CompanyId::new("company-1").unwrap(),
        )
        .unwrap();
        assert_eq!(signer.installation_id(), identity.installation_id());
        assert_eq!(signer.fingerprint(), identity.fingerprint());
        assert_eq!(signer.public_key_hex(), identity.public_key());
        let payload = b"pair-local-decide";
        let signature = identity.sign(payload).unwrap();
        assert!(LocalInstallationIdentity::verify(
            &signer.public_key_hex(),
            payload,
            &signature
        ));
    }
}
