use crate::domain::field_sharing::{
    DecidePair, FieldSharingKey, FieldSharingPolicy, InstallationPair, ProposePair,
    SharingDecision, decide_field_sharing, propose_pair,
};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{InstallationId, PairState, SharingDisposition};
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
}
