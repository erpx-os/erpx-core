use crate::pair_command_transport::{
    CHARGE_TO_ROOM_KIND, CHARGE_TO_ROOM_PACKAGE, HttpPairCommandTransport, PairChargeTargetWire,
    charge_payload_hash, charge_target_domain, charge_to_room_field_publications,
    sender_unauthenticated,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandInput, CommandCallerBinding, CommandIntent, CommandReceipt, CommandStatus, CommandTransportOutcome,
    FieldSharingKey, InstallationId, PairCommandRepository, PairCommandTransport, PgFieldSharing,
    ProjectedField, cross_company_forbidden, prepare_and_send_pair_command, require_intent_current,
    require_pair_current, transport_invalid,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

pub const POS_ROOM_CHARGE_PURPOSE: &str = "charge";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PosRoomChargeSubmitRequest {
    pub command_id: String,
    pub pair_id: String,
    pub amount_minor: i64,
    pub property_id: String,
    pub stay_id: String,
    pub account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosPairSubmitAuthority {
    pub company_id: CompanyId,
    pub branch_id: RecordId,
    pub holding_id: HoldingId,
    pub user_id: UserId,
    pub local_installation_id: InstallationId,
}

fn pair_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INSTALLATION_PAIR_NOT_FOUND",
        "Installation pair not found for this Company.",
    )
}

fn actor_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "PAIR_SENDER_UNAUTHENTICATED",
        "The sending installation is not authenticated for this pair.",
    )
}

fn destination_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAIR_DESTINATION_UNAVAILABLE",
        "The destination installation is unavailable.",
    )
}

fn requested_target(
    request: &PosRoomChargeSubmitRequest,
) -> Result<PairChargeTargetWire, BusinessError> {
    let target = PairChargeTargetWire {
        property_id: request.property_id.clone(),
        account_id: request.account_id.clone(),
        stay_id: request.stay_id.clone(),
    };
    target.validate()?;
    Ok(target)
}

fn charge_key() -> FieldSharingKey {
    charge_to_room_field_publications()[0].key.clone()
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

fn build_input(
    pair_id: &RecordId,
    request: &PosRoomChargeSubmitRequest,
) -> Result<CommandInput, BusinessError> {
    if request.amount_minor <= 0 {
        return Err(transport_invalid());
    }
    let target = requested_target(request)?;
    let input = CommandInput {
        command_id: request.command_id.clone(),
        pair_id: pair_id.clone(),
        package_id: CHARGE_TO_ROOM_PACKAGE.to_owned(),
        kind: CHARGE_TO_ROOM_KIND.to_owned(),
        purpose: POS_ROOM_CHARGE_PURPOSE.to_owned(),
        fields: vec![(charge_key(), request.amount_minor)],
        target: Some(charge_target_domain(&target)),
    };
    input.validate()?;
    Ok(input)
}

fn receipt_matches_expected(
    receipt: &CommandReceipt,
    input: &CommandInput,
    payload_hash: &str,
) -> bool {
    receipt.command_id == input.command_id
        && receipt.pair_id == input.pair_id
        && receipt.package_id == input.package_id
        && receipt.kind == input.kind
        && receipt.payload_hash == payload_hash
}

fn intent_matches_expected(
    intent: &CommandIntent,
    input: &CommandInput,
    company_id: &CompanyId,
    fields: &[ProjectedField<i64>],
    payload_hash: &str,
    target: &PairChargeTargetWire,
) -> bool {
    intent.command_id == input.command_id
        && intent.pair_id == input.pair_id
        && intent.company_id == *company_id
        && intent.package_id == input.package_id
        && intent.kind == input.kind
        && intent.purpose == input.purpose
        && intent.payload_hash == payload_hash
        && intent.target == Some(charge_target_domain(target))
        && intent.fields == fields
}

fn caller_binding_matches(
    binding: &CommandCallerBinding,
    authority: &PosPairSubmitAuthority,
    pair_id: &RecordId,
) -> bool {
    binding.pair_id == *pair_id
        && binding.company_id == authority.company_id
        && binding.holding_id == authority.holding_id
        && binding.branch_id == authority.branch_id
        && binding.user_id == authority.user_id
}

pub async fn submit_pos_room_charge_first_send<R, T>(
    repository: &mut R,
    transport: &mut T,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
    now: i64,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    if request.amount_minor <= 0 {
        return Err(transport_invalid().into());
    }
    if authority.user_id.as_str().is_empty() {
        return Err(actor_invalid().into());
    }
    if authority.branch_id.as_str().is_empty() {
        return Err(actor_invalid().into());
    }
    let pair_id = match RecordId::new(request.pair_id.clone()) {
        Ok(pair_id) => pair_id,
        Err(_) => return Err(transport_invalid().into()),
    };
    let pair = match repository.load_pair(pair_id.as_str()).await? {
        Some(pair) => pair,
        None => return Err(pair_not_found().into()),
    };
    if pair.id != pair_id {
        return Err(pair_not_found().into());
    }
    if authority.company_id != pair.company_id
        || authority.company_id != pair.initiator_company_id
        || authority.company_id != pair.peer_company_id
    {
        return Err(cross_company_forbidden().into());
    }
    if authority.holding_id != pair.holding_id {
        return Err(actor_invalid().into());
    }
    if authority.local_installation_id != pair.initiator_installation_id {
        return Err(sender_unauthenticated().into());
    }
    let target = match requested_target(request) {
        Ok(target) => target,
        Err(error) => return Err(error.into()),
    };
    let input = match build_input(&pair.id, request) {
        Ok(input) => input,
        Err(error) => return Err(error.into()),
    };
    let fields = vec![ProjectedField {
        key: charge_key(),
        value: request.amount_minor,
        masked: false,
    }];
    let payload_hash = match charge_payload_hash(
        &pair.id,
        CHARGE_TO_ROOM_PACKAGE,
        CHARGE_TO_ROOM_KIND,
        POS_ROOM_CHARGE_PURPOSE,
        &fields,
        Some(&target),
    ) {
        Ok(payload_hash) => payload_hash,
        Err(error) => return Err(error.into()),
    };
    let intent = repository.load_command_intent(&input.command_id).await?;
    let receipt = repository.load_command_receipt(&input.command_id).await?;
    let binding = repository
        .load_command_caller_binding(&input.command_id)
        .await?;
    match &binding {
        Some(binding)
            if binding.command_id == input.command_id
                && caller_binding_matches(binding, authority, &pair.id) => {}
        Some(_) => return Err(pair_not_found().into()),
        None if intent.is_some() || receipt.is_some() => {
            return Err(pair_not_found().into());
        }
        None => {}
    }
    let held_code = match &intent {
        Some(intent) => {
            let policies = repository.load_policies(pair.id.as_str()).await?;
            let tombstones = repository
                .load_revocation_tombstones(pair.id.as_str())
                .await?;
            require_intent_current(&pair, intent, &policies, &tombstones, now)
                .err()
                .map(|error| error.code.to_owned())
        }
        None if receipt.is_some() => require_pair_current(&pair, now)
            .err()
            .map(|error| error.code.to_owned()),
        None => None,
    };
    if let Some(receipt) = receipt {
        let status = if receipt_matches_expected(&receipt, &input, &payload_hash) {
            receipt.status()
        } else {
            CommandStatus::Conflicted
        };
        return Ok(CommandTransportOutcome {
            command_id: input.command_id.clone(),
            status,
            payload_hash: receipt.payload_hash.clone(),
            receipt: Some(receipt),
            held: held_code,
        });
    }
    if let Some(intent) = intent {
        if !intent_matches_expected(
            &intent,
            &input,
            &pair.company_id,
            &fields,
            &payload_hash,
            &target,
        ) {
            return Ok(CommandTransportOutcome {
                command_id: input.command_id.clone(),
                status: CommandStatus::Conflicted,
                payload_hash: intent.payload_hash.clone(),
                receipt: None,
                held: held_code,
            });
        }
        if intent.sent_at.is_some() {
            return Ok(CommandTransportOutcome {
                command_id: input.command_id.clone(),
                status: CommandStatus::AwaitingOutcome,
                payload_hash: intent.payload_hash.clone(),
                receipt: None,
                held: held_code,
            });
        }
    }
    if binding.is_none() {
        repository
            .save_command_caller_binding(&CommandCallerBinding {
                command_id: input.command_id.clone(),
                pair_id: pair.id.clone(),
                company_id: authority.company_id.clone(),
                holding_id: authority.holding_id.clone(),
                branch_id: authority.branch_id.clone(),
                user_id: authority.user_id.clone(),
                submitted_at: now,
            })
            .await?;
    }
    prepare_and_send_pair_command(repository, transport, &input, now).await
}

pub async fn submit_pos_room_charge(
    pool: &DatabasePool,
    transport: &mut HttpPairCommandTransport,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
) -> Result<CommandTransportOutcome, BusinessError> {
    transport.set_charge_target(requested_target(request)?)?;
    let authority = authority.clone();
    let request = request.clone();
    let now = now_millis();
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<CommandTransportOutcome, BusinessError, HttpPairCommandTransport, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                let authority = authority.clone();
                let request = request.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    submit_pos_room_charge_first_send(
                        &mut repository,
                        transport,
                        &authority,
                        &request,
                        now,
                    )
                    .await
                })
            },
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => destination_unavailable(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        CentralCopyRetention, CommandEnvelope, FieldAccess, FieldAccessGrant, FieldClass,
        FieldDisposition, FieldRevocationTombstone, FieldSharingPolicy, InstallationPair,
        PairAppGrant, PairAppGrantState, PairDirection, PairFuture, PairState, PublicationRegistry,
        PublishedField, ReceiptOutcome, SharingDisposition, SnapshotFreshness, TransportReply,
    };
    use erpx_platform_shared_server::public::HoldingId;

    const NOW: i64 = 300;

    fn revision() -> String {
        "a".repeat(64)
    }

    fn active_pair() -> InstallationPair {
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
            grant_revision: revision(),
            state: PairState::Active,
            version: 2,
            initiator_person_id: "person-initiator".to_owned(),
            initiator_user_id: UserId::new("user-initiator").unwrap(),
            peer_approver_person_id: Some("person-peer".to_owned()),
            peer_approver_user_id: Some(UserId::new("user-peer").unwrap()),
            proposed_at: 100,
            effective_at: Some(150),
            expires_at: None,
            decided_at: Some(200),
            terminal_at: None,
        }
    }

    fn cmd_grant() -> PairAppGrant {
        PairAppGrant {
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.sell".to_owned()],
            grant_revision: revision(),
            state: PairAppGrantState::Active,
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
                key: charge_key(),
                sharing: SharingDisposition::Shareable,
                purpose: POS_ROOM_CHARGE_PURPOSE.to_owned(),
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
            purpose: POS_ROOM_CHARGE_PURPOSE.to_owned(),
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
            key: charge_key(),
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

    fn authority() -> PosPairSubmitAuthority {
        PosPairSubmitAuthority {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: UserId::new("user-cashier").unwrap(),
            local_installation_id: InstallationId::new("install-a").unwrap(),
        }
    }

    fn request(amount_minor: i64) -> PosRoomChargeSubmitRequest {
        PosRoomChargeSubmitRequest {
            command_id: "cmd-0001".to_owned(),
            pair_id: "pair-1".to_owned(),
            amount_minor,
            property_id: "property-1".to_owned(),
            stay_id: "stay-1".to_owned(),
            account_id: "account-1".to_owned(),
        }
    }

    fn cmd_intent(amount_minor: i64, sent_at: Option<i64>) -> CommandIntent {
        let fields = vec![ProjectedField {
            key: charge_key(),
            value: amount_minor,
            masked: false,
        }];
        CommandIntent {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: CHARGE_TO_ROOM_PACKAGE.to_owned(),
            kind: CHARGE_TO_ROOM_KIND.to_owned(),
            purpose: POS_ROOM_CHARGE_PURPOSE.to_owned(),
            payload_hash: charge_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                CHARGE_TO_ROOM_PACKAGE,
                CHARGE_TO_ROOM_KIND,
                POS_ROOM_CHARGE_PURPOSE,
                &fields,
                Some(&PairChargeTargetWire {
                    property_id: "property-1".to_owned(),
                    account_id: "account-1".to_owned(),
                    stay_id: "stay-1".to_owned(),
                }),
            )
            .unwrap(),
            grant_revision: revision(),
            prepared_at: 200,
            sent_at,
            fields,
            target: Some(charge_target_domain(&PairChargeTargetWire {
                property_id: "property-1".to_owned(),
                account_id: "account-1".to_owned(),
                stay_id: "stay-1".to_owned(),
            })),
        }
    }

    fn cmd_binding() -> CommandCallerBinding {
        CommandCallerBinding {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            branch_id: RecordId::new("branch-1").unwrap(),
            user_id: UserId::new("user-cashier").unwrap(),
            submitted_at: 200,
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        pair: Option<InstallationPair>,
        grants: Vec<PairAppGrant>,
        policies: Vec<FieldSharingPolicy>,
        tombstones: Vec<FieldRevocationTombstone>,
        registry: Option<PublicationRegistry>,
        access: Vec<FieldAccessGrant>,
        intents: Vec<CommandIntent>,
        receipts: Vec<CommandReceipt>,
        bindings: Vec<CommandCallerBinding>,
    }

    fn cmd_repo() -> FakeRepo {
        FakeRepo {
            pair: Some(active_pair()),
            grants: vec![cmd_grant()],
            policies: vec![cmd_policy()],
            registry: Some(cmd_registry()),
            access: vec![cmd_access()],
            ..FakeRepo::default()
        }
    }

    impl PairCommandRepository for FakeRepo {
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

        fn load_revocation_tombstones<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<FieldRevocationTombstone>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .tombstones
                    .iter()
                    .filter(|row| row.pair_id.as_str() == pair_id)
                    .cloned()
                    .collect())
            })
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

        fn load_command_caller_binding<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandCallerBinding>, Self::Error> {
            Box::pin(async move {
                Ok(self
                    .bindings
                    .iter()
                    .find(|row| row.command_id == command_id)
                    .cloned())
            })
        }

        fn save_command_caller_binding<'a>(
            &'a mut self,
            binding: &'a CommandCallerBinding,
        ) -> PairFuture<'a, (), Self::Error> {
            Box::pin(async move {
                binding.validate()?;
                match self
                    .bindings
                    .iter()
                    .find(|row| row.command_id == binding.command_id)
                {
                    Some(row) if row == binding => {}
                    Some(_) => return Err(pair_not_found()),
                    None => self.bindings.push(binding.clone()),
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
        Unknown,
        Fail,
    }

    struct FakeTransport {
        sends: usize,
        mode: FakeMode,
    }

    impl FakeTransport {
        fn new(mode: FakeMode) -> Self {
            Self { sends: 0, mode }
        }
    }

    impl PairCommandTransport for FakeTransport {
        type Error = BusinessError;

        fn send<'a>(
            &'a mut self,
            envelope: &'a CommandEnvelope,
        ) -> PairFuture<'a, TransportReply, Self::Error> {
            Box::pin(async move {
                self.sends += 1;
                match self.mode {
                    FakeMode::Confirm => Ok(TransportReply::Receipt(CommandReceipt {
                        command_id: envelope.command_id.clone(),
                        pair_id: envelope.pair_id.clone(),
                        package_id: envelope.package_id.clone(),
                        kind: envelope.kind.clone(),
                        payload_hash: envelope.payload_hash.clone(),
                        outcome: ReceiptOutcome::Confirmed,
                        reason: None,
                        recorded_at: envelope.prepared_at,
                        checked_at: envelope.prepared_at,
                    })),
                    FakeMode::Unknown => Ok(TransportReply::Unknown),
                    FakeMode::Fail => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    )),
                }
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            _command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[tokio::test]
    async fn first_send_confirms_with_one_post_and_stored_receipt() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
    }

    #[tokio::test]
    async fn repeat_submit_returns_stored_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].recorded_at, NOW);
    }

    #[tokio::test]
    async fn revoked_session_replay_submit_stays_held() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(first.held, None);
        let pair = repo.pair.as_mut().unwrap();
        pair.state = PairState::Revoked;
        pair.terminal_at = Some(400);
        pair.version = 3;
        let replay = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            500,
        )
        .await
        .unwrap();
        assert_eq!(replay.status, CommandStatus::Confirmed);
        assert_eq!(replay.held.as_deref(), Some("INSTALLATION_PAIR_REVOKED"));
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].checked_at, NOW);
    }

    #[tokio::test]
    async fn field_tombstone_replay_submit_stays_held_at_stamp() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(first.held, None);
        repo.tombstones.push(
            FieldRevocationTombstone::for_field(
                &cmd_policy(),
                "person-peer",
                "withdrawn",
                400,
                CentralCopyRetention::RevokeCentralCopy,
                false,
            )
            .unwrap(),
        );
        let replay = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            500,
        )
        .await
        .unwrap();
        assert_eq!(replay.status, CommandStatus::Confirmed);
        assert_eq!(replay.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.tombstones[0].revoked_at, 400);
        assert_eq!(repo.tombstones[0].field_version, Some(1));
    }

    #[tokio::test]
    async fn sent_intent_without_receipt_stays_awaiting_without_resend() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn unsent_intent_sends_first_time() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, None));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn same_id_different_amount_conflicts_without_send_or_receipt() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1400, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn cross_company_authority_is_forbidden_before_send() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut authority = authority();
        authority.company_id = CompanyId::new("company-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "CROSS_COMPANY_PAIRING_FORBIDDEN");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn peer_installation_as_local_is_unauthenticated_before_send() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut authority = authority();
        authority.local_installation_id = InstallationId::new("install-b").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn foreign_holding_authority_is_unauthenticated_before_send() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut authority = authority();
        authority.holding_id = HoldingId::new("holding-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_SENDER_UNAUTHENTICATED");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn non_positive_amount_is_invalid_without_send() {
        for amount in [0, -1] {
            let mut repo = cmd_repo();
            let mut transport = FakeTransport::new(FakeMode::Confirm);
            let error = submit_pos_room_charge_first_send(
                &mut repo,
                &mut transport,
                &authority(),
                &request(amount),
                NOW,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "PAIR_COMMAND_INVALID");
            assert_eq!(transport.sends, 0);
            assert!(repo.intents.is_empty());
            assert!(repo.receipts.is_empty());
        }
    }

    #[tokio::test]
    async fn unknown_pair_is_not_found_without_send() {
        let mut repo = cmd_repo();
        repo.pair = None;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
    }

    #[tokio::test]
    async fn amount_above_access_range_is_denied_before_send() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(200_000),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_VALUE_OUT_OF_RANGE");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn unknown_reply_stays_awaiting_and_blocks_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Unknown);
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::AwaitingOutcome);
        assert_eq!(first.receipt, None);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::AwaitingOutcome);
        assert_eq!(transport.sends, 1);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn failed_reply_keeps_awaiting_without_receipt() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn invalid_target_is_invalid_without_send() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut bad = request(1500);
        bad.property_id = "property 1".to_owned();
        let error =
            submit_pos_room_charge_first_send(&mut repo, &mut transport, &authority(), &bad, NOW)
                .await
                .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        assert_eq!(transport.sends, 0);
        assert!(repo.intents.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn first_send_persists_original_caller_binding() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].command_id, "cmd-0001");
        assert_eq!(repo.bindings[0].pair_id.as_str(), "pair-1");
        assert_eq!(repo.bindings[0].company_id.as_str(), "company-1");
        assert_eq!(repo.bindings[0].holding_id.as_str(), "holding-1");
        assert_eq!(repo.bindings[0].branch_id.as_str(), "branch-1");
        assert_eq!(repo.bindings[0].user_id.as_str(), "user-cashier");
        assert_eq!(repo.bindings[0].submitted_at, NOW);
    }

    #[tokio::test]
    async fn repeat_submit_by_different_user_is_denied_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        let mut other = authority();
        other.user_id = UserId::new("user-other").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn repeat_submit_by_different_branch_is_denied_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        let mut other = authority();
        other.branch_id = RecordId::new("branch-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn existing_intent_without_caller_binding_fails_closed_without_send() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert!(repo.bindings.is_empty());
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn repeat_submit_with_changed_target_conflicts_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(
            repo.intents[0].target,
            Some(charge_target_domain(
                &requested_target(&request(1500)).unwrap()
            ))
        );
        let mut changed = request(1500);
        changed.account_id = "account-2".to_owned();
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &changed,
            400,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert_eq!(second.status, CommandStatus::Conflicted);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Confirmed);
    }

    #[tokio::test]
    async fn changed_target_after_restart_conflicts_against_stored_binding() {
        let mut repo = cmd_repo();
        repo.bindings.push(cmd_binding());
        let stored = cmd_intent(1500, Some(200));
        repo.intents.push(stored.clone());
        repo.receipts.push(CommandReceipt {
            command_id: stored.command_id.clone(),
            pair_id: stored.pair_id.clone(),
            package_id: stored.package_id.clone(),
            kind: stored.kind.clone(),
            payload_hash: stored.payload_hash.clone(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        });
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut changed = request(1500);
        changed.account_id = "account-2".to_owned();
        let conflicted = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &changed,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(conflicted.status, CommandStatus::Conflicted);
        assert_eq!(
            conflicted.receipt.as_ref().unwrap().payload_hash,
            stored.payload_hash
        );
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].outcome, ReceiptOutcome::Confirmed);
        let same = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(same.status, CommandStatus::Confirmed);
        assert_eq!(same.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 0);
    }

    #[test]
    fn request_wire_rejects_trusted_fields_and_missing_target() {
        let plain: PosRoomChargeSubmitRequest = serde_json::from_str(
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1"}"#,
        )
        .unwrap();
        assert_eq!(plain, request(1500));
        for raw in [
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","company_id":"company-1"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","grant_revision":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","payload_hash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","fields":[]}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","purpose":"charge"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"stay_id":"stay-1","account_id":"account-1"}"#,
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","account_id":"account-1"}"#,
        ] {
            assert!(
                serde_json::from_str::<PosRoomChargeSubmitRequest>(raw).is_err(),
                "{raw}"
            );
        }
    }
}
