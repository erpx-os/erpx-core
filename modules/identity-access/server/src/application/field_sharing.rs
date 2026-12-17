use crate::domain::field_sharing::{
    AppGrantBatch, AppGrantBatchOutcome, CommandEnvelope, CommandInput, CommandIntent,
    CommandReceipt, CommandStatus, DecidePair, FieldAccessGrant, FieldSharingKey,
    FieldSharingPolicy, InstallationPair, PairAppGrant, PairDirection, ProposePair,
    PublicationRegistry, SharingDecision, TransportReply, admit_field_write, admits,
    app_grant_batch_digest, app_grant_idempotency_conflict, apply_app_grant_batch,
    command_payload_hash, decide_field_sharing, field_not_registered, field_write_denied,
    project_publication, propose_pair, transport_command_not_found,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandTransportOutcome {
    pub command_id: String,
    pub status: CommandStatus,
    pub payload_hash: String,
    pub receipt: Option<CommandReceipt>,
}

pub trait PairCommandRepository {
    type Error: From<BusinessError>;

    fn load_pair<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<InstallationPair>, Self::Error>;

    fn load_app_grants<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<PairAppGrant>, Self::Error>;

    fn load_policies<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error>;

    fn load_publication_registry<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error>;

    fn load_field_access<'a>(
        &'a mut self,
        pair_id: &'a str,
    ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error>;

    fn load_command_intent<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandIntent>, Self::Error>;

    fn save_command_intent<'a>(
        &'a mut self,
        intent: &'a CommandIntent,
    ) -> PairFuture<'a, (), Self::Error>;

    fn load_command_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error>;

    fn save_command_receipt<'a>(
        &'a mut self,
        receipt: &'a CommandReceipt,
    ) -> PairFuture<'a, (), Self::Error>;
}

pub trait PairCommandTransport {
    type Error: From<BusinessError>;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error>;

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error>;
}

fn receipt_outcome(intent: &CommandIntent, receipt: CommandReceipt) -> CommandTransportOutcome {
    let status =
        if receipt.command_id == intent.command_id && receipt.payload_hash == intent.payload_hash {
            receipt.status()
        } else {
            CommandStatus::Conflicted
        };
    CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status,
        payload_hash: intent.payload_hash.clone(),
        receipt: Some(receipt),
    }
}

fn conflicted_outcome(
    intent: &CommandIntent,
    receipt: Option<CommandReceipt>,
) -> CommandTransportOutcome {
    CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status: CommandStatus::Conflicted,
        payload_hash: intent.payload_hash.clone(),
        receipt,
    }
}

pub async fn prepare_and_send_pair_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    input: &CommandInput,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    input.validate()?;
    let pair = repository
        .load_pair(input.pair_id.as_str())
        .await?
        .ok_or_else(pair_not_found)?;
    let grants = repository.load_app_grants(pair.id.as_str()).await?;
    admits(&pair, &grants, &input.package_id, PairDirection::Transact)?;
    let registry = repository
        .load_publication_registry(pair.id.as_str())
        .await?
        .ok_or_else(field_not_registered)?;
    let projected = project_publication(&pair, &registry, &input.purpose, now, &input.fields)?;
    if projected.is_empty() {
        return Err(field_not_registered().into());
    }
    let policies = repository.load_policies(pair.id.as_str()).await?;
    let access_grants = repository.load_field_access(pair.id.as_str()).await?;
    for field in &projected {
        decide_field_sharing(
            &pair,
            &policies,
            &field.key,
            &input.purpose,
            &pair.grant_revision,
            now,
        )?;
        let policy = policies
            .iter()
            .find(|row| row.pair_id == pair.id && row.key() == field.key)
            .ok_or_else(field_not_registered)?;
        let access = access_grants
            .iter()
            .find(|grant| grant.key == field.key)
            .map(|grant| &grant.access)
            .ok_or_else(field_write_denied)?;
        admit_field_write(
            &pair,
            policy,
            access,
            field.value,
            &pair.grant_revision,
            now,
        )?;
    }
    let payload_hash = command_payload_hash(
        &pair.id,
        &input.package_id,
        &input.kind,
        &input.purpose,
        &projected,
    )?;
    let existing = repository.load_command_intent(&input.command_id).await?;
    let same_command = existing.as_ref().is_some_and(|intent| {
        intent.pair_id == pair.id
            && intent.company_id == pair.company_id
            && intent.package_id == input.package_id
            && intent.kind == input.kind
            && intent.payload_hash == payload_hash
    });
    if existing.is_some() && !same_command {
        let receipt = repository.load_command_receipt(&input.command_id).await?;
        return Ok(conflicted_outcome(existing.as_ref().unwrap(), receipt));
    }
    if let Some(receipt) = repository.load_command_receipt(&input.command_id).await? {
        return Ok(match &existing {
            Some(intent) => receipt_outcome(intent, receipt),
            None => CommandTransportOutcome {
                command_id: input.command_id.clone(),
                status: if receipt.command_id == input.command_id
                    && receipt.payload_hash == payload_hash
                {
                    receipt.status()
                } else {
                    CommandStatus::Conflicted
                },
                payload_hash: payload_hash.clone(),
                receipt: Some(receipt),
            },
        });
    }
    let is_new = existing.is_none();
    let mut intent = existing.unwrap_or(CommandIntent {
        command_id: input.command_id.clone(),
        pair_id: pair.id.clone(),
        company_id: pair.company_id.clone(),
        package_id: input.package_id.clone(),
        kind: input.kind.clone(),
        purpose: input.purpose.clone(),
        payload_hash: payload_hash.clone(),
        grant_revision: pair.grant_revision.clone(),
        prepared_at: now,
        sent_at: None,
        fields: projected,
    });
    if is_new {
        repository.save_command_intent(&intent).await?;
    }
    let envelope = intent.envelope();
    envelope.validate()?;
    let reply = transport.send(&envelope).await;
    if intent.sent_at.is_none() {
        intent.sent_at = Some(now);
    }
    repository.save_command_intent(&intent).await?;
    match reply {
        Err(_) | Ok(TransportReply::Unknown) => Ok(CommandTransportOutcome {
            command_id: intent.command_id.clone(),
            status: intent.status_without_receipt(),
            payload_hash: intent.payload_hash.clone(),
            receipt: None,
        }),
        Ok(TransportReply::Receipt(receipt)) => {
            if receipt.command_id != intent.command_id
                || receipt.payload_hash != intent.payload_hash
            {
                Ok(conflicted_outcome(&intent, Some(receipt)))
            } else {
                repository.save_command_receipt(&receipt).await?;
                Ok(receipt_outcome(&intent, receipt))
            }
        }
    }
}

pub async fn verify_pair_command<R, T>(
    repository: &mut R,
    transport: &mut T,
    command_id: &str,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    let intent = repository
        .load_command_intent(command_id)
        .await?
        .ok_or_else(transport_command_not_found)?;
    if let Some(receipt) = repository.load_command_receipt(command_id).await? {
        return Ok(receipt_outcome(&intent, receipt));
    }
    match transport.lookup_receipt(command_id).await {
        Ok(Some(mut receipt)) => {
            if receipt.command_id != intent.command_id
                || receipt.payload_hash != intent.payload_hash
            {
                Ok(conflicted_outcome(&intent, Some(receipt)))
            } else {
                if receipt.checked_at < now {
                    receipt.checked_at = now;
                }
                repository.save_command_receipt(&receipt).await?;
                Ok(receipt_outcome(&intent, receipt))
            }
        }
        Ok(None) | Err(_) => Ok(CommandTransportOutcome {
            command_id: intent.command_id.clone(),
            status: intent.status_without_receipt(),
            payload_hash: intent.payload_hash.clone(),
            receipt: None,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{
        AppGrantChange, CommandEnvelope, CommandInput, CommandIntent, CommandReceipt,
        CommandStatus, FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition,
        FieldSharingPolicy, InstallationId, PairAppGrant, PairDirection, PairState, ProjectedField,
        PublicationRegistry, PublishedField, ReceiptOutcome, SharingDisposition, SnapshotFreshness,
        TransportReply, command_payload_hash, pair_app_grant_revision, propose_pair,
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

    fn cmd_key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn cmd_grant(direction: PairDirection) -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![direction],
            permission_ids: vec!["pos.charge".to_owned()],
            grant_revision: revision(),
            state: crate::domain::field_sharing::PairAppGrantState::Active,
            version: 1,
        }
    }

    fn cmd_registry() -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: revision(),
            freshness: SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 100,
                fresh_until: 1_000_000,
                digest: "e".repeat(64),
            },
            fields: vec![PublishedField {
                key: cmd_key("room_charge.amount"),
                sharing: SharingDisposition::Shareable,
                purpose: "charge".to_owned(),
                kind: FieldClass::Normal,
                effective_at: 150,
            }],
        }
    }

    fn cmd_policy() -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: RecordId::new("pair-1").unwrap(),
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            approver_person_id: "person-peer".to_owned(),
            effective_at: 150,
            grant_revision: revision(),
            version: 1,
            field_class: None,
            fresh_until: Some(2_000_000),
        }
    }

    fn cmd_access() -> FieldAccessGrant {
        FieldAccessGrant {
            key: cmd_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 0,
                    max: 100_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }
    }

    fn cmd_input(amount: i64) -> CommandInput {
        CommandInput {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            fields: vec![(cmd_key("room_charge.amount"), amount)],
        }
    }

    fn cmd_fields(amount: i64) -> Vec<ProjectedField<i64>> {
        vec![ProjectedField {
            key: cmd_key("room_charge.amount"),
            value: amount,
            masked: false,
        }]
    }

    fn cmd_intent(amount: i64, sent_at: Option<i64>) -> CommandIntent {
        let fields = cmd_fields(amount);
        CommandIntent {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "pos".to_owned(),
            kind: "charge_to_room".to_owned(),
            purpose: "charge".to_owned(),
            payload_hash: command_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                "pos",
                "charge_to_room",
                "charge",
                &fields,
            )
            .unwrap(),
            grant_revision: revision(),
            prepared_at: 200,
            sent_at,
            fields,
        }
    }

    fn cmd_receipt(intent: &CommandIntent, outcome: ReceiptOutcome) -> CommandReceipt {
        CommandReceipt {
            command_id: intent.command_id.clone(),
            pair_id: intent.pair_id.clone(),
            package_id: intent.package_id.clone(),
            kind: intent.kind.clone(),
            payload_hash: intent.payload_hash.clone(),
            outcome,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        }
    }

    #[derive(Default)]
    struct FakeCommands {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        policies: Vec<FieldSharingPolicy>,
        registry: Option<PublicationRegistry>,
        access: Vec<FieldAccessGrant>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
    }

    fn cmd_repo() -> FakeCommands {
        FakeCommands {
            pair: Some(active_pair()),
            grants: vec![cmd_grant(PairDirection::Transact)],
            policies: vec![cmd_policy()],
            registry: Some(cmd_registry()),
            access: vec![cmd_access()],
            ..FakeCommands::default()
        }
    }

    impl PairCommandRepository for FakeCommands {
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

        fn load_policies<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldSharingPolicy>, Self::Error> {
            Box::pin(async move { Ok(self.policies.clone()) })
        }

        fn load_publication_registry<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Option<PublicationRegistry>, Self::Error> {
            Box::pin(async move { Ok(self.registry.clone()) })
        }

        fn load_field_access<'a>(
            &'a mut self,
            _pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldAccessGrant>, Self::Error> {
            Box::pin(async move { Ok(self.access.clone()) })
        }

        fn load_command_intent<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandIntent>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .intents
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_intent<'a>(
            &'a mut self,
            intent: &'a CommandIntent,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                match self
                    .intents
                    .iter_mut()
                    .find(|row| row.command_id == intent.command_id)
                {
                    Some(row) if row.payload_hash == intent.payload_hash => *row = intent.clone(),
                    Some(_) => {}
                    None => self.intents.push(intent.clone()),
                }
                Ok(())
            })
        }

        fn load_command_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .receipts
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_receipt<'a>(
            &'a mut self,
            receipt: &'a CommandReceipt,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                if !self
                    .receipts
                    .iter()
                    .any(|row| row.command_id == receipt.command_id)
                {
                    self.receipts.push(receipt.clone());
                }
                Ok(())
            })
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum FakeMode {
        Confirm,
        Deny,
        Partial,
        LoseReceipt,
        Fail,
    }

    struct FakeTransport {
        mode: FakeMode,
        dest: Vec<CommandReceipt>,
        sent: Vec<CommandEnvelope>,
        lookups: usize,
        lookup_miss: bool,
        dest_company: CompanyId,
    }

    impl FakeTransport {
        fn new(mode: FakeMode) -> Self {
            Self {
                mode,
                dest: Vec::new(),
                sent: Vec::new(),
                lookups: 0,
                lookup_miss: false,
                dest_company: CompanyId::new("company-1").unwrap(),
            }
        }

        fn record(
            &mut self,
            envelope: &CommandEnvelope,
            outcome: ReceiptOutcome,
            reason: Option<&str>,
        ) -> CommandReceipt {
            let receipt = CommandReceipt {
                command_id: envelope.command_id.clone(),
                pair_id: envelope.pair_id.clone(),
                package_id: envelope.package_id.clone(),
                kind: envelope.kind.clone(),
                payload_hash: envelope.payload_hash.clone(),
                outcome,
                reason: reason.map(str::to_owned),
                recorded_at: 250,
                checked_at: 250,
            };
            self.dest.push(receipt.clone());
            receipt
        }
    }

    impl PairCommandTransport for FakeTransport {
        type Error = BusinessError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sent.push(envelope.clone());
                if self.mode == FakeMode::Fail {
                    return Err(BusinessError::invalid(
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    ));
                }
                if let Some(existing) = self
                    .dest
                    .iter()
                    .find(|row| row.command_id == envelope.command_id)
                {
                    return Ok(TransportReply::Receipt(existing.clone()));
                }
                let (outcome, reason) = if envelope.company_id != self.dest_company {
                    (ReceiptOutcome::Denied, Some("foreign-company"))
                } else {
                    match self.mode {
                        FakeMode::Confirm | FakeMode::LoseReceipt => {
                            (ReceiptOutcome::Confirmed, None)
                        }
                        FakeMode::Deny => (ReceiptOutcome::Denied, Some("no-such-stay")),
                        FakeMode::Partial => (ReceiptOutcome::Partial, Some("pms-only")),
                        FakeMode::Fail => (ReceiptOutcome::Denied, Some("unreachable")),
                    }
                };
                let receipt = self.record(envelope, outcome, reason);
                if self.mode == FakeMode::LoseReceipt {
                    Ok(TransportReply::Unknown)
                } else {
                    Ok(TransportReply::Receipt(receipt))
                }
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                self.lookups += 1;
                if self.lookup_miss {
                    return Ok(None);
                }
                Ok(self
                    .dest
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }
    }

    #[tokio::test]
    async fn prepare_stores_intent_and_confirms_exactly_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Confirmed
        );
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
        assert_eq!(repo.intents[0].payload_hash, outcome.payload_hash);
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].fields, cmd_fields(1500));
        assert_eq!(transport.sent[0].payload_hash, outcome.payload_hash);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].payload_hash, outcome.payload_hash);
    }

    #[tokio::test]
    async fn cross_company_pair_is_denied_before_any_send() {
        let mut repo = cmd_repo();
        let mut pair = repo.pair.take().unwrap();
        pair.peer_company_id = CompanyId::new("company-2").unwrap();
        repo.pair = Some(pair);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn missing_and_reporting_only_grants_deny_transact_before_send() {
        let mut repo = cmd_repo();
        repo.grants = Vec::new();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_GRANT_NOT_FOUND");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        repo.grants = vec![cmd_grant(PairDirection::ReceiveReport)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_APP_DIRECTION_DENIED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn unregistered_field_is_dropped_and_send_proceeds_without_it() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut input = cmd_input(1500);
        input.fields.push((cmd_key("room_charge.secret"), 999));
        let outcome = prepare_and_send_pair_command(&mut repo, &mut transport, &input, 200)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.sent[0].fields, cmd_fields(1500));
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(outcome.payload_hash, cmd_intent(1500, None).payload_hash);

        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut input = cmd_input(1500);
        input.fields = vec![(cmd_key("room_charge.secret"), 999)];
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &input, 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn locked_and_out_of_range_writes_are_denied_before_send() {
        let mut repo = cmd_repo();
        repo.access = vec![FieldAccessGrant {
            key: cmd_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        }];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_LOCKED");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());

        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(200_000), 200)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn stale_grant_revision_is_denied_before_send() {
        let mut repo = cmd_repo();
        repo.registry.as_mut().unwrap().grant_revision = "d".repeat(64);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn lost_receipt_stays_awaiting_until_lookup_confirms_it() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::LoseReceipt);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));

        transport.lookup_miss = true;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 1);

        transport.lookup_miss = false;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 400)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, 400);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(transport.sent.len(), 1);
    }

    #[tokio::test]
    async fn duplicate_prepare_after_confirmation_sends_nothing_more() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap();
        let second =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.payload_hash, first.payload_hash);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents.len(), 1);
    }

    #[tokio::test]
    async fn restart_with_stored_receipt_resumes_without_resending() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.receipts = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        repo.intents = vec![intent];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.dest.len(), 0);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn crash_after_prepare_resumes_with_one_send_and_one_receipt() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn crash_after_send_resends_idempotently_to_one_receipt() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest = vec![cmd_receipt(&intent, ReceiptOutcome::Confirmed)];
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(210));
    }

    #[tokio::test]
    async fn same_id_with_different_payload_is_conflicted_and_never_forwarded() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
            .await
            .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let conflicted =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1400), 300)
                .await
                .unwrap();
        assert_eq!(conflicted.status, CommandStatus::Conflicted);
        assert_eq!(conflicted.payload_hash, first.payload_hash);
        assert_eq!(
            conflicted.receipt.as_ref().unwrap().payload_hash,
            first.payload_hash
        );
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.intents[0].fields, cmd_fields(1500));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn destination_denial_is_denied_distinct_from_awaiting() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Deny);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Denied);
        assert_ne!(outcome.status, CommandStatus::AwaitingOutcome);
        let receipt = outcome.receipt.as_ref().unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Denied);
        assert_eq!(receipt.reason.as_deref(), Some("no-such-stay"));
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Denied);
        assert_eq!(transport.dest.len(), 1);
    }

    #[tokio::test]
    async fn foreign_company_destination_denial_maps_to_denied() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.dest_company = CompanyId::new("company-2").unwrap();
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Denied);
        assert_ne!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().reason.as_deref(),
            Some("foreign-company")
        );
        assert_eq!(transport.sent.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn partial_outcome_stays_partial() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Partial);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::Partial);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().outcome,
            ReceiptOutcome::Partial
        );
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::Partial);
    }

    #[tokio::test]
    async fn unreachable_peer_is_awaiting_and_retry_resends_same_id_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        let outcome =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 200)
                .await
                .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert!(outcome.receipt.is_none());
        assert_eq!(repo.intents[0].sent_at, Some(200));
        assert!(repo.receipts.is_empty());
        assert!(transport.dest.is_empty());

        transport.mode = FakeMode::Confirm;
        transport.lookup_miss = true;
        let verified = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(verified.status, CommandStatus::AwaitingOutcome);

        let retried =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 400)
                .await
                .unwrap();
        assert_eq!(retried.status, CommandStatus::Confirmed);
        assert_eq!(retried.payload_hash, outcome.payload_hash);
        assert_eq!(transport.sent.len(), 2);
        assert_eq!(transport.dest.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn verify_unknown_id_never_creates_a_command() {
        let mut repo = cmd_repo();
        repo.intents = Vec::new();
        repo.receipts = Vec::new();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = verify_pair_command(&mut repo, &mut transport, "cmd-unknown", 300)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_NOT_FOUND");
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
        assert_eq!(transport.lookups, 0);
    }

    #[tokio::test]
    async fn verify_before_any_send_is_not_yet_sent() {
        let mut repo = cmd_repo();
        repo.intents = vec![cmd_intent(1500, None)];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup_miss = true;
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::NotYetSent);
        assert!(outcome.receipt.is_none());
        assert_eq!(transport.sent.len(), 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn verify_destination_receipt_with_different_hash_is_conflicted() {
        let mut repo = cmd_repo();
        let intent = cmd_intent(1500, Some(210));
        repo.intents = vec![intent.clone()];
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut foreign = cmd_receipt(&intent, ReceiptOutcome::Confirmed);
        foreign.payload_hash = "f".repeat(64);
        transport.dest = vec![foreign.clone()];
        let outcome = verify_pair_command(&mut repo, &mut transport, "cmd-0001", 300)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_ne!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.payload_hash, intent.payload_hash);
        assert_eq!(
            outcome.receipt.as_ref().unwrap().payload_hash,
            foreign.payload_hash
        );
        assert!(repo.receipts.is_empty());
        assert_eq!(transport.sent.len(), 0);
    }

    #[tokio::test]
    async fn expired_field_policy_never_shares_through_repository() {
        let mut repo = Fake {
            pair: Some(active_pair()),
            policies: vec![policy()],
            ..Fake::default()
        };
        repo.policies[0].fresh_until = Some(500);
        let decision = field_sharing_decision(
            &mut repo,
            "pair-1",
            &key(),
            "contact",
            &revision(),
            499,
        )
        .await
        .unwrap();
        assert_eq!(decision, SharingDecision::Share);
        for now in [500, 501] {
            let error = field_sharing_decision(
                &mut repo,
                "pair-1",
                &key(),
                "contact",
                &revision(),
                now,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
        }
    }

    #[tokio::test]
    async fn expired_field_policy_blocks_queued_command_before_send() {
        let mut repo = cmd_repo();
        repo.policies[0].fresh_until = Some(300);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error =
            prepare_and_send_pair_command(&mut repo, &mut transport, &cmd_input(1500), 300)
                .await
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_EXPIRED");
        assert_eq!(transport.sent.len(), 0);
        assert!(transport.dest.is_empty());
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }
}
