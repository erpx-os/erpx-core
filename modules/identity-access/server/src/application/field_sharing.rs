use crate::domain::field_sharing::{
    AppGrantBatch, AppGrantBatchOutcome, DecidePair, FieldSharingKey, FieldSharingPolicy,
    InstallationPair, PairAppGrant, PairDirection, ProposePair, SharingDecision, admits,
    app_grant_batch_digest, app_grant_idempotency_conflict, apply_app_grant_batch,
    decide_field_sharing, propose_pair,
};
use crate::domain::permission_catalog::PermissionCatalog;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type PairFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait InstallationPairRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error>;

    fn save_pair<'a>(
        &'a mut self,
        pair: &'a InstallationPair,
    ) -> PairFuture<'a, InstallationPair, Self::Error>;
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

pub async fn propose_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    input: ProposePair,
) -> Result<InstallationPair, R::Error> {
    let pair = propose_pair(input)?;
    repository.save_pair(&pair).await
}

pub async fn decide_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    decide: &DecidePair,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.activate(decide, now)?;
    repository.save_pair(&pair).await
}

pub async fn suspend_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.suspend(expected_version)?;
    repository.save_pair(&pair).await
}

pub async fn resume_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.resume(expected_version)?;
    repository.save_pair(&pair).await
}

pub async fn revoke_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.revoke(expected_version, now)?;
    repository.save_pair(&pair).await
}

pub async fn detach_installation_pair<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<InstallationPair, R::Error> {
    let mut pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    pair.detach(expected_version, now)?;
    repository.save_pair(&pair).await
}

pub async fn field_sharing_decision<R: InstallationPairRepository>(
    repository: &mut R,
    pair_id: &str,
    key: &FieldSharingKey,
    purpose: &str,
    grant_revision: &str,
    now: i64,
) -> Result<SharingDecision, R::Error> {
    let pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    let policies = repository.load_policies(pair_id).await?;
    Ok(decide_field_sharing(
        &pair,
        &policies,
        key,
        purpose,
        grant_revision,
        now,
    )?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppGrantBatchReceipt {
    pub key: String,
    pub digest: String,
    pub outcome: AppGrantBatchOutcome,
}

pub trait PairAppGrantRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error>;

    fn save_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
        grants: &'a [PairAppGrant],
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_app_grant_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PairFuture<'a, Option<AppGrantBatchReceipt>, Self::Error>;

    fn save_app_grant_receipt<'a>(
        &'a mut self,
        receipt: &'a AppGrantBatchReceipt,
    ) -> PairFuture<'a, (), Self::Error>;
}

pub async fn apply_pair_app_grant_batch<R: PairAppGrantRepository>(
    repository: &mut R,
    catalog: &PermissionCatalog,
    batch: &AppGrantBatch,
) -> Result<AppGrantBatchOutcome, R::Error> {
    let digest = app_grant_batch_digest(batch)?;
    let pair = repository
        .load_pair(batch.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    if let Some(receipt) = repository
        .load_app_grant_receipt(&batch.idempotency_key)
        .await?
    {
        if receipt.digest != digest {
            return Err(app_grant_idempotency_conflict().into());
        }
        return Ok(receipt.outcome);
    }
    let current = repository.load_app_grants(pair.id.as_str()).await?;
    let outcome = apply_app_grant_batch(&pair, &current, batch, catalog)?;
    repository
        .save_app_grants(pair.id.as_str(), &outcome.grants)
        .await?;
    repository
        .save_app_grant_receipt(&AppGrantBatchReceipt {
            key: batch.idempotency_key.clone(),
            digest,
            outcome: outcome.clone(),
        })
        .await?;
    Ok(outcome)
}

pub async fn admit_pair_app_traffic<R: PairAppGrantRepository>(
    repository: &mut R,
    pair_id: &str,
    package_id: &str,
    direction: PairDirection,
) -> Result<(), R::Error> {
    let pair = repository
        .load_pair(pair_id)
        .await?
        .ok_or_else(pair_not_found)?;
    let grants = repository.load_app_grants(pair_id).await?;
    Ok(admits(&pair, &grants, package_id, direction)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{
        AppGrantChange, InstallationId, PairAppGrant, PairDirection, PairState, SharingDisposition,
        pair_app_grant_revision, propose_pair,
    };
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionMetadata, PermissionNamespace,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId, UserId};

    fn revision() -> String {
        "a".repeat(64)
    }

    fn fingerprint() -> String {
        "b".repeat(64)
    }

    fn propose() -> ProposePair {
        ProposePair {
            id: RecordId::new("pair-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            initiator_company_id: CompanyId::new("company-1").unwrap(),
            peer_company_id: CompanyId::new("company-1").unwrap(),
            initiator_installation_id: InstallationId::new("install-a").unwrap(),
            peer_installation_id: InstallationId::new("install-b").unwrap(),
            peer_fingerprint: fingerprint(),
            confirmed_fingerprint: fingerprint(),
            agreement_ref: "agreement-1".to_owned(),
            grant_revision: revision(),
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            proposed_at: 100,
            effective_at: None,
            expires_at: Some(1_000),
        }
    }

    fn decide() -> DecidePair {
        DecidePair {
            approver_person_id: "person-peer".to_owned(),
            approver_user_id: UserId::new("user-peer").unwrap(),
            peer_fingerprint: fingerprint(),
            peer_grant_revision: revision(),
            expected_version: 1,
        }
    }

    fn key() -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: "customer.phone".to_owned(),
        }
    }

    fn policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: "customer.phone".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: None,
            fresh_until: None,
        }
    }

    #[derive(Default)]
    struct Fake {
        pair: Option<InstallationPair>,
        policies: Vec<FieldSharingPolicy>,
        saves: usize,
    }

    impl InstallationPairRepository for Fake {
        type Error = BusinessError;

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
                self.saves += 1;
                self.pair = Some(pair.clone());
                Ok(pair.clone())
            })
        }
    }

    #[tokio::test]
    async fn propose_decide_and_share_round_trip() {
        let mut repo = Fake::default();
        let pair = propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        assert_eq!(pair.state, PairState::Proposed);
        let pair = decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        assert_eq!(pair.state, PairState::Active);
        repo.policies = vec![policy()];
        let decision =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 200)
                .await
                .unwrap();
        assert_eq!(decision, SharingDecision::Share);
        assert_eq!(repo.saves, 2);
    }

    #[tokio::test]
    async fn cross_company_proposal_never_saves() {
        let mut repo = Fake::default();
        let mut input = propose();
        input.peer_company_id = CompanyId::new("company-2").unwrap();
        let error = propose_installation_pair(&mut repo, input)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(repo.saves, 0);
        assert!(repo.pair.is_none());
    }

    #[tokio::test]
    async fn detach_through_repository_is_terminal() {
        let mut repo = Fake::default();
        propose_installation_pair(&mut repo, propose())
            .await
            .unwrap();
        decide_installation_pair(&mut repo, "pair-1", &decide(), 200)
            .await
            .unwrap();
        let pair = detach_installation_pair(&mut repo, "pair-1", 2, 500)
            .await
            .unwrap();
        assert_eq!(pair.state, PairState::Detached);
        let error = resume_installation_pair(&mut repo, "pair-1", 3)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_TERMINAL");
        let error =
            field_sharing_decision(&mut repo, "pair-1", &key(), "contact", &revision(), 600)
                .await
                .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_DETACHED");
    }

    #[tokio::test]
    async fn missing_pair_is_not_found() {
        let mut repo = Fake::default();
        let error = decide_installation_pair(&mut repo, "pair-9", &decide(), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
    }

    fn active_pair() -> InstallationPair {
        let mut pair = propose_pair(propose()).unwrap();
        pair.activate(&decide(), 200).unwrap();
        pair
    }

    fn catalog() -> PermissionCatalog {
        PermissionCatalog::new(vec![PermissionMetadata {
            id: "crm.read".to_owned(),
            label: "crm.read".to_owned(),
            module: "crm".to_owned(),
            roles: Vec::new(),
            conditions: Vec::new(),
            risk: "normal".to_owned(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
        }])
        .unwrap()
    }

    fn grant_batch(expected_revision: String, direction: PairDirection) -> AppGrantBatch {
        AppGrantBatch {
            pair_id: RecordId::new("pair-1").unwrap(),
            expected_revision,
            changes: vec![AppGrantChange::Upsert {
                package_id: "crm".to_owned(),
                directions: vec![direction],
                permission_ids: vec!["crm.read".to_owned()],
                expected_version: 0,
            }],
            idempotency_key: "app-grant-key-0001".to_owned(),
        }
    }

    #[derive(Default)]
    struct FakeGrants {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        receipts: Vec<AppGrantBatchReceipt>,
        grant_saves: usize,
        receipt_saves: usize,
    }

    impl PairAppGrantRepository for FakeGrants {
        type Error = BusinessError;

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

        fn save_app_grants<'a>(
            &'a mut self,
            _pair_id: &'a str,
            grants: &'a [PairAppGrant],
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.grant_saves += 1;
                self.grants = grants.to_vec();
                Ok(())
            })
        }

        fn load_app_grant_receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> PairFuture<'a, Option<AppGrantBatchReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|receipt| receipt.key == key)
                    .cloned())
            })
        }

        fn save_app_grant_receipt<'a>(
            &'a mut self,
            receipt: &'a AppGrantBatchReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.receipt_saves += 1;
                self.receipts.push(receipt.clone());
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn app_grant_batch_applies_once_and_replays_without_reapplying() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        let input = grant_batch(empty, PairDirection::Send);
        let outcome = apply_pair_app_grant_batch(&mut repo, &catalog(), &input)
            .await
            .unwrap();
        assert_eq!(outcome.grants.len(), 1);
        assert_eq!(outcome.grants[0].version, 1);
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        let replayed = apply_pair_app_grant_batch(&mut repo, &catalog(), &input)
            .await
            .unwrap();
        assert_eq!(replayed, outcome);
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        assert_eq!(repo.grants[0].version, 1);
        admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Send)
            .await
            .unwrap();
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "crm", PairDirection::Transact)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_DIRECTION_DENIED");
        let error = admit_pair_app_traffic(&mut repo, "pair-1", "pos", PairDirection::Send)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_NOT_FOUND");
    }

    #[tokio::test]
    async fn same_key_with_different_payload_conflicts_without_saving() {
        let pair = active_pair();
        let empty = pair_app_grant_revision(&pair.id, &[]).unwrap();
        let mut repo = FakeGrants {
            pair: Some(pair),
            ..FakeGrants::default()
        };
        apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty.clone(), PairDirection::Send),
        )
        .await
        .unwrap();
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch(empty, PairDirection::Transact),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_IDEMPOTENCY_CONFLICT");
        assert_eq!(repo.grant_saves, 1);
        assert_eq!(repo.receipt_saves, 1);
        assert_eq!(repo.grants[0].directions, [PairDirection::Send]);
    }

    #[tokio::test]
    async fn stale_app_grant_revision_never_saves() {
        let mut repo = FakeGrants {
            pair: Some(active_pair()),
            ..FakeGrants::default()
        };
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch("d".repeat(64), PairDirection::Send),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_REVISION_STALE");
        assert_eq!(repo.grant_saves, 0);
        assert_eq!(repo.receipt_saves, 0);
    }

    #[tokio::test]
    async fn app_grants_for_missing_pair_are_not_found() {
        let mut repo = FakeGrants::default();
        let error = apply_pair_app_grant_batch(
            &mut repo,
            &catalog(),
            &grant_batch("d".repeat(64), PairDirection::Send),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(repo.grant_saves, 0);
        assert_eq!(repo.receipt_saves, 0);
    }
}
