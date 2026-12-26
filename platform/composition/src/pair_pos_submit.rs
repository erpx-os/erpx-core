use crate::pair_command_transport::{
    CHARGE_TO_ROOM_KIND, CHARGE_TO_ROOM_PACKAGE, HttpPairCommandTransport, PairChargeTargetWire,
    charge_target_domain, charge_to_room_field_publications, sender_unauthenticated, sha256_hex,
};
use erpx_identity_access_server::public::field_sharing::{
    CommandCallerBinding, CommandEnvelope, CommandInput, CommandIntent, CommandReceipt,
    CommandStatus,
    CommandTransportOutcome, FieldSharingKey, InstallationId, InstallationPair, PairCommandPrepare,
    PairCommandRepository, PairCommandTransport, PairVerifyPrepare, PgFieldSharing,
    TransportReply, cross_company_forbidden, finalize_verify_pair_command,
    lookup_prepared_pair_verify, offline_grant_required, prepare_pair_command,
    prepare_verify_pair_command, record_pair_command_reply, transport_invalid,
    verify_pair_command,
};
use erpx_identity_access_server::public::workflow_access::WorkflowOfflineGrant;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::Deserialize;
use sqlx::Row;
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
    #[serde(default)]
    pub sale_operation_id: Option<String>,
    #[serde(default)]
    pub currency: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosPairSubmitAuthority {
    pub company_id: CompanyId,
    pub branch_id: RecordId,
    pub holding_id: HoldingId,
    pub user_id: UserId,
    pub local_installation_id: InstallationId,
    pub offline_grant: Option<WorkflowOfflineGrant>,
}

fn require_pos_offline_grant(
    authority: &PosPairSubmitAuthority,
    pair: &InstallationPair,
    now: i64,
    sale_retry: bool,
) -> Result<(), BusinessError> {
    let grant = authority
        .offline_grant
        .as_ref()
        .ok_or_else(offline_grant_required)?;
    if grant.holding_id != pair.holding_id {
        return Err(offline_grant_required());
    }
    if grant.company_id != pair.company_id {
        return Err(cross_company_forbidden());
    }
    if (!sale_retry
        && (grant.user_id != authority.user_id
            || grant.branch_id.as_ref() != Some(&authority.branch_id)))
        || grant.expires_at <= now
        || grant.emergency_until.is_some_and(|until| until <= now)
        || grant.assignment_version < 1
        || grant.role.is_empty()
        || grant.role_revision < 1
        || grant.identity_version < 0
        || grant.selection_revision < 0
        || grant.hr_appointment_version.is_some_and(|version| version < 1)
    {
        return Err(offline_grant_required());
    }
    Ok(())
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

fn canonical_command_id(pair_id: &RecordId, company_id: &CompanyId, operation: &str) -> String {
    let preimage = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        pair_id.as_str(),
        company_id.as_str(),
        CHARGE_TO_ROOM_PACKAGE,
        CHARGE_TO_ROOM_KIND,
        POS_ROOM_CHARGE_PURPOSE,
        operation,
    );
    format!("pos-room-charge-{}", sha256_hex(preimage.as_bytes()))
}

fn currency_command_id(
    pair_id: &RecordId,
    company_id: &CompanyId,
    operation: &str,
    currency: &str,
) -> String {
    let mut preimage = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        pair_id.as_str(),
        company_id.as_str(),
        CHARGE_TO_ROOM_PACKAGE,
        CHARGE_TO_ROOM_KIND,
        POS_ROOM_CHARGE_PURPOSE,
        operation,
    );
    preimage.push('\n');
    preimage.push_str(currency);
    format!("pos-room-charge-{}", sha256_hex(preimage.as_bytes()))
}

fn legacy_command_id(
    pair_id: &RecordId,
    company_id: &CompanyId,
    holding_id: &HoldingId,
    branch_id: &RecordId,
    user_id: &UserId,
    installation_id: &InstallationId,
    operation: &str,
) -> String {
    let preimage = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        pair_id.as_str(),
        company_id.as_str(),
        holding_id.as_str(),
        branch_id.as_str(),
        user_id.as_str(),
        installation_id.as_str(),
        CHARGE_TO_ROOM_PACKAGE,
        CHARGE_TO_ROOM_KIND,
        POS_ROOM_CHARGE_PURPOSE,
        operation,
    );
    format!("pos-room-charge-{}", sha256_hex(preimage.as_bytes()))
}

const ISO_CURRENCIES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "ANG", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT",
    "BGN", "BHD", "BIF", "BMD", "BND", "BOB", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD", "CAD",
    "CDF", "CHF", "CLP", "CNY", "COP", "CRC", "CUP", "CVE", "CZK", "DJF", "DKK", "DOP", "DZD",
    "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GGP", "GHS", "GIP", "GMD", "GNF",
    "GTQ", "GYD", "HKD", "HNL", "HRK", "HTG", "HUF", "IDR", "ILS", "IMP", "INR", "IQD", "IRR",
    "ISK", "JEP", "JMD", "JOD", "JPY", "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD", "KYD",
    "KZT", "LAK", "LBP", "LKR", "LRD", "LSL", "LYD", "MAD", "MDL", "MGA", "MKD", "MMK", "MNT",
    "MOP", "MRU", "MUR", "MVR", "MWK", "MXN", "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR",
    "NZD", "OMR", "PAB", "PEN", "PGK", "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB",
    "RWF", "SAR", "SBD", "SCR", "SDG", "SEK", "SGD", "SHP", "SLL", "SOS", "SPL", "SRD", "STN",
    "SVC", "SYP", "SZL", "THB", "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TVD", "TWD", "TZS",
    "UAH", "UGX", "USD", "UYU", "UZS", "VES", "VND", "VUV", "WST", "XAF", "XCD", "XDR", "XOF",
    "XPF", "YER", "ZAR", "ZMW", "ZWD",
];

fn currency_command_ids(
    pair_id: &RecordId,
    company_id: &CompanyId,
    operation: &str,
) -> Vec<String> {
    ISO_CURRENCIES
        .iter()
        .map(|currency| currency_command_id(pair_id, company_id, operation, currency))
        .collect()
}

fn legacy_candidates(
    rows: &[(String, String, String, String, String, String)],
    pair_id: &RecordId,
    operation: &str,
) -> Vec<String> {
    let mut candidates = Vec::new();
    for (command_id, company_id, holding_id, branch_id, user_id, installation_id) in rows {
        let Ok(company_id) = CompanyId::new(company_id.as_str()) else {
            continue;
        };
        let Ok(holding_id) = HoldingId::new(holding_id.as_str()) else {
            continue;
        };
        let Ok(branch_id) = RecordId::new(branch_id.as_str()) else {
            continue;
        };
        let Ok(user_id) = UserId::new(user_id.as_str()) else {
            continue;
        };
        let Ok(installation_id) = InstallationId::new(installation_id.as_str()) else {
            continue;
        };
        if legacy_command_id(
            pair_id,
            &company_id,
            &holding_id,
            &branch_id,
            &user_id,
            &installation_id,
            operation,
        ) == *command_id
            && !candidates.contains(command_id)
        {
            candidates.push(command_id.clone());
        }
    }
    candidates
}

fn effective_command_id(
    pair_id: &RecordId,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
) -> Result<String, BusinessError> {
    let Some(operation) = &request.sale_operation_id else {
        return Ok(request.command_id.clone());
    };
    if operation.is_empty()
        || operation.chars().count() > 200
        || operation.chars().any(|value| value.is_control() || value.is_whitespace())
    {
        return Err(transport_invalid());
    }
    Ok(canonical_command_id(
        pair_id,
        &authority.company_id,
        operation,
    ))
}

fn build_input(
    pair_id: &RecordId,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
) -> Result<CommandInput, BusinessError> {
    if request.amount_minor <= 0 {
        return Err(transport_invalid());
    }
    if !request.currency.is_empty()
        && !(request.currency.len() == 3
            && request.currency.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err(transport_invalid());
    }
    let target = requested_target(request)?;
    let input = CommandInput {
        command_id: effective_command_id(pair_id, authority, request)?,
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

fn caller_binding_matches_sale_retry(
    binding: &CommandCallerBinding,
    authority: &PosPairSubmitAuthority,
    pair_id: &RecordId,
) -> bool {
    binding.pair_id == *pair_id
        && binding.company_id == authority.company_id
        && binding.holding_id == authority.holding_id
}

fn caller_binding_matches_for(
    binding: &CommandCallerBinding,
    authority: &PosPairSubmitAuthority,
    pair_id: &RecordId,
    sale_retry: bool,
) -> bool {
    if sale_retry {
        caller_binding_matches_sale_retry(binding, authority, pair_id)
    } else {
        caller_binding_matches(binding, authority, pair_id)
    }
}

enum HistoricalCommand {
    Adopt(String),
    DenyCurrencyMismatch(CommandIntent),
    None,
}

async fn resolve_historical_command<R>(
    repository: &mut R,
    pair: &InstallationPair,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
    input: &CommandInput,
    recorded_legacy: &[String],
    currency_hits: Option<&[String]>,
) -> Result<HistoricalCommand, R::Error>
where
    R: PairCommandRepository,
{
    let operation = request.sale_operation_id.as_deref().unwrap_or_default();
    let presented = if request.currency.is_empty() {
        String::new()
    } else {
        currency_command_id(&pair.id, &authority.company_id, operation, &request.currency)
    };
    let mut keys = vec![input.command_id.clone()];
    if !presented.is_empty() {
        keys.push(presented.clone());
    }
    keys.push(legacy_command_id(
        &pair.id,
        &authority.company_id,
        &authority.holding_id,
        &authority.branch_id,
        &authority.user_id,
        &authority.local_installation_id,
        operation,
    ));
    keys.dedup();
    let mut existing: Vec<(String, Option<CommandIntent>)> = Vec::new();
    for key in &keys {
        let intent = repository.load_command_intent(key).await?;
        let receipt = repository.load_command_receipt(key).await?;
        if intent.is_some() || receipt.is_some() {
            existing.push((key.clone(), intent));
        }
    }
    if !existing.is_empty() {
        for (key, intent) in &existing {
            if let Some(intent) = intent {
                let mut candidate = input.clone();
                candidate.command_id = key.clone();
                if persisted_room_charge_matches(intent, authority, &pair.id, &candidate) {
                    return Ok(HistoricalCommand::Adopt(key.clone()));
                }
            }
        }
        return Ok(HistoricalCommand::Adopt(existing[0].0.clone()));
    }
    let mut recorded: Vec<(String, Option<CommandIntent>)> = Vec::new();
    for key in recorded_legacy {
        if keys.contains(key) {
            continue;
        }
        let intent = repository.load_command_intent(key).await?;
        let receipt = repository.load_command_receipt(key).await?;
        if intent.is_some() || receipt.is_some() {
            recorded.push((key.clone(), intent));
        }
    }
    if !recorded.is_empty() {
        for (key, intent) in &recorded {
            if let Some(intent) = intent {
                let mut candidate = input.clone();
                candidate.command_id = key.clone();
                if persisted_room_charge_matches(intent, authority, &pair.id, &candidate) {
                    return Ok(HistoricalCommand::Adopt(key.clone()));
                }
            }
        }
        return Ok(HistoricalCommand::Adopt(recorded[0].0.clone()));
    }
    let currency_keys: Vec<String> = match currency_hits {
        Some(hits) => hits
            .iter()
            .filter(|key| **key != presented && *key != &input.command_id)
            .cloned()
            .collect(),
        None => currency_command_ids(&pair.id, &authority.company_id, operation)
            .into_iter()
            .filter(|key| *key != presented && *key != input.command_id)
            .collect(),
    };
    let mut currency_existing: Vec<(String, CommandIntent, bool)> = Vec::new();
    for key in currency_keys {
        let Some(intent) = repository.load_command_intent(&key).await? else {
            continue;
        };
        let receipt = repository.load_command_receipt(&key).await?;
        currency_existing.push((key, intent, receipt.is_some()));
    }
    if !currency_existing.is_empty() {
        for (key, intent, receipted) in &currency_existing {
            let mut candidate = input.clone();
            candidate.command_id = key.clone();
            if persisted_room_charge_matches(intent, authority, &pair.id, &candidate) {
                return Ok(if *receipted {
                    HistoricalCommand::Adopt(key.clone())
                } else {
                    HistoricalCommand::DenyCurrencyMismatch(intent.clone())
                });
            }
        }
        if let Some((key, ..)) = currency_existing
            .iter()
            .find(|(_, _, receipted)| *receipted)
        {
            return Ok(HistoricalCommand::Adopt(key.clone()));
        }
        return Ok(HistoricalCommand::Adopt(currency_existing[0].0.clone()));
    }
    let mut queued = repository
        .load_queued_command_intents(pair.id.as_str())
        .await?;
    queued.sort_by(|left, right| {
        left.prepared_at
            .cmp(&right.prepared_at)
            .then_with(|| left.command_id.cmp(&right.command_id))
    });
    let mut scoped: Vec<(CommandIntent, CommandCallerBinding)> = Vec::new();
    for intent in queued {
        if intent.command_id == input.command_id
            || intent.pair_id != pair.id
            || intent.company_id != authority.company_id
            || intent.package_id != input.package_id
            || intent.kind != input.kind
            || intent.purpose != input.purpose
        {
            continue;
        }
        let Some(binding) = repository
            .load_command_caller_binding(&intent.command_id)
            .await?
        else {
            continue;
        };
        if !caller_binding_matches_sale_retry(&binding, authority, &pair.id) {
            continue;
        }
        scoped.push((intent, binding));
    }
    let mut legacy: Vec<&CommandIntent> = Vec::new();
    for (intent, binding) in &scoped {
        let recomputed = legacy_command_id(
            &pair.id,
            &binding.company_id,
            &binding.holding_id,
            &binding.branch_id,
            &binding.user_id,
            &pair.initiator_installation_id,
            operation,
        );
        if recomputed == intent.command_id {
            legacy.push(intent);
        }
    }
    for intent in &legacy {
        let mut candidate = input.clone();
        candidate.command_id = intent.command_id.clone();
        if persisted_room_charge_matches(intent, authority, &pair.id, &candidate) {
            return Ok(HistoricalCommand::Adopt(intent.command_id.clone()));
        }
    }
    if let Some(intent) = legacy.first() {
        return Ok(HistoricalCommand::Adopt(intent.command_id.clone()));
    }
    if !request.currency.is_empty() {
        let attributable = currency_command_ids(&pair.id, &authority.company_id, operation);
        for (intent, _) in &scoped {
            if !attributable.contains(&intent.command_id) {
                continue;
            }
            let mut candidate = input.clone();
            candidate.command_id = intent.command_id.clone();
            if persisted_room_charge_matches(intent, authority, &pair.id, &candidate) {
                return Ok(HistoricalCommand::DenyCurrencyMismatch(intent.clone()));
            }
        }
    }
    Ok(HistoricalCommand::None)
}

async fn prepare_pos_first_send<R>(
    repository: &mut R,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
    now: i64,
    recorded_legacy: &[String],
    currency_hits: Option<&[String]>,
) -> Result<(PairCommandPrepare, bool), R::Error>
where
    R: PairCommandRepository,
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
    let mut input = match build_input(&pair.id, authority, request) {
        Ok(input) => input,
        Err(error) => return Err(error.into()),
    };
    if request.sale_operation_id.is_some() {
        match resolve_historical_command(
            repository,
            &pair,
            authority,
            request,
            &input,
            recorded_legacy,
            currency_hits,
        )
        .await?
        {
            HistoricalCommand::Adopt(command_id) => input.command_id = command_id,
            HistoricalCommand::DenyCurrencyMismatch(intent) => {
                return Ok((
                    PairCommandPrepare::Done(CommandTransportOutcome {
                        command_id: intent.command_id,
                        status: CommandStatus::Conflicted,
                        payload_hash: intent.payload_hash,
                        receipt: None,
                        held: None,
                    }),
                    false,
                ));
            }
            HistoricalCommand::None => {}
        }
    }
    let intent = repository.load_command_intent(&input.command_id).await?;
    let receipt = repository.load_command_receipt(&input.command_id).await?;
    let binding = repository
        .load_command_caller_binding(&input.command_id)
        .await?;
    let resumed_unsent = receipt.is_none()
        && intent
            .as_ref()
            .is_some_and(|row| row.sent_at.is_none());
    match &binding {
        Some(binding)
            if binding.command_id == input.command_id
                && caller_binding_matches_for(
                    binding,
                    authority,
                    &pair.id,
                    request.sale_operation_id.is_some(),
                ) => {}
        Some(_) => return Err(pair_not_found().into()),
        None if intent.is_some() || receipt.is_some() => {
            return Err(pair_not_found().into());
        }
        None => {}
    }
    if let Err(error) =
        require_pos_offline_grant(authority, &pair, now, request.sale_operation_id.is_some())
    {
        return Err(error.into());
    }
    let prepared = prepare_pair_command(repository, &input, now).await?;
    if let PairCommandPrepare::Done(mut outcome) = prepared {
        if let Some(stored_intent) = &intent {
            if let Some(receipt) = &outcome.receipt {
                if !receipt_matches(stored_intent, receipt) {
                    outcome.status = CommandStatus::Conflicted;
                    outcome.receipt = None;
                }
            }
        }
        return Ok((PairCommandPrepare::Done(outcome), resumed_unsent));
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
    Ok((prepared, resumed_unsent))
}

async fn prepare_pos_first_send_sealed<R>(
    repository: &mut R,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
    now: i64,
    seal_error: &Option<BusinessError>,
    recorded_legacy: &[String],
    currency_hits: Option<&[String]>,
) -> Result<(PairCommandPrepare, bool), R::Error>
where
    R: PairCommandRepository,
{
    let (prepared, resumed_unsent) = prepare_pos_first_send(
        repository,
        authority,
        request,
        now,
        recorded_legacy,
        currency_hits,
    )
    .await?;
    if matches!(prepared, PairCommandPrepare::Ready { .. }) {
        if let Some(error) = seal_error {
            return Err(error.clone().into());
        }
    }
    Ok((prepared, resumed_unsent))
}

fn receipt_matches(intent: &CommandIntent, receipt: &CommandReceipt) -> bool {
    receipt.command_id == intent.command_id
        && receipt.pair_id == intent.pair_id
        && receipt.package_id == intent.package_id
        && receipt.kind == intent.kind
        && receipt.payload_hash == intent.payload_hash
}

fn conflicted_outcome(
    intent: &CommandIntent,
    receipt: CommandReceipt,
) -> CommandTransportOutcome {
    CommandTransportOutcome {
        command_id: intent.command_id.clone(),
        status: CommandStatus::Conflicted,
        payload_hash: intent.payload_hash.clone(),
        receipt: Some(receipt),
        held: None,
    }
}

fn receipt_conflict(
    intent: &CommandIntent,
    reply: &TransportReply,
) -> Option<CommandTransportOutcome> {
    match reply {
        TransportReply::Receipt(receipt) if !receipt_matches(intent, receipt) => {
            Some(conflicted_outcome(intent, receipt.clone()))
        }
        _ => None,
    }
}

async fn reconcile_lost_ack<T>(transport: &mut T, intent: &CommandIntent) -> TransportReply
where
    T: PairCommandTransport,
{
    match transport.lookup_receipt(&intent.command_id).await {
        Ok(Some(receipt)) if receipt.command_id == intent.command_id => {
            TransportReply::Receipt(receipt)
        }
        _ => TransportReply::Unknown,
    }
}

async fn send_reply<T>(
    transport: &mut T,
    envelope: &CommandEnvelope,
    intent: &CommandIntent,
) -> TransportReply
where
    T: PairCommandTransport,
{
    match transport.send(envelope).await {
        Ok(TransportReply::Receipt(receipt)) => TransportReply::Receipt(receipt),
        Ok(TransportReply::Unknown) => reconcile_lost_ack(transport, intent).await,
        Err(_) => reconcile_lost_ack(transport, intent).await,
    }
}

fn persisted_room_charge_matches(
    intent: &CommandIntent,
    authority: &PosPairSubmitAuthority,
    pair_id: &RecordId,
    input: &CommandInput,
) -> bool {
    intent.command_id == input.command_id
        && intent.pair_id == *pair_id
        && intent.company_id == authority.company_id
        && intent.package_id == input.package_id
        && intent.kind == input.kind
        && intent.purpose == input.purpose
        && intent.target == input.target
        && intent.fields.len() == input.fields.len()
        && intent
            .fields
            .iter()
            .zip(input.fields.iter())
            .all(|(stored, (key, value))| stored.key == *key && stored.value == *value)
}

async fn verify_awaiting_room_charge<R, T>(
    repository: &mut R,
    transport: &mut T,
    authority: &PosPairSubmitAuthority,
    pair_id: &RecordId,
    input: &CommandInput,
    now: i64,
    sale_retry: bool,
) -> Result<CommandTransportOutcome, R::Error>
where
    R: PairCommandRepository,
    T: PairCommandTransport<Error = R::Error>,
{
    let intent = repository
        .load_command_intent(&input.command_id)
        .await?
        .ok_or_else(|| pair_not_found().into())?;
    if !persisted_room_charge_matches(&intent, authority, pair_id, input) {
        return Err(pair_not_found().into());
    }
    let binding = repository
        .load_command_caller_binding(&input.command_id)
        .await?;
    if !binding.as_ref().is_some_and(|binding| {
        binding.command_id == input.command_id
            && caller_binding_matches_for(binding, authority, pair_id, sale_retry)
    }) {
        return Err(pair_not_found().into());
    }
    let verified = verify_pair_command(repository, transport, &input.command_id, now).await?;
    let intent = repository
        .load_command_intent(&input.command_id)
        .await?
        .ok_or_else(|| pair_not_found().into())?;
    if verified.command_id != input.command_id
        || !persisted_room_charge_matches(&intent, authority, pair_id, input)
    {
        return Err(pair_not_found().into());
    }
    let binding = repository
        .load_command_caller_binding(&input.command_id)
        .await?;
    if !binding.as_ref().is_some_and(|binding| {
        binding.command_id == input.command_id
            && caller_binding_matches_for(binding, authority, pair_id, sale_retry)
    }) {
        return Err(pair_not_found().into());
    }
    Ok(verified)
}

pub(crate) async fn submit_pos_room_charge_first_send<R, T>(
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
    let (prepared, resumed_unsent) =
        prepare_pos_first_send(repository, authority, request, now, &[], None).await?;
    match prepared {
        PairCommandPrepare::Done(outcome) => {
            if outcome.status == CommandStatus::AwaitingOutcome && outcome.receipt.is_none() {
                let command_id = outcome.command_id.clone();
                let verified = match RecordId::new(request.pair_id.clone()) {
                    Ok(pair_id) => match build_input(&pair_id, authority, request) {
                        Ok(mut input) => {
                            input.command_id = command_id.clone();
                            verify_awaiting_room_charge(
                                repository,
                                transport,
                                authority,
                                &pair_id,
                                &input,
                                now,
                                request.sale_operation_id.is_some(),
                            )
                            .await
                            .ok()
                        }
                        Err(_) => None,
                    },
                    Err(_) => None,
                };
                match verified {
                    Some(verified) => Ok(verified),
                    None => Ok(outcome),
                }
            } else {
                Ok(outcome)
            }
        }
        PairCommandPrepare::Ready { intent, envelope } => {
            let reply = if resumed_unsent {
                match reconcile_lost_ack(transport, &intent).await {
                    TransportReply::Receipt(receipt) => TransportReply::Receipt(receipt),
                    TransportReply::Unknown => send_reply(transport, &envelope, &intent).await,
                }
            } else {
                send_reply(transport, &envelope, &intent).await
            };
            if let Some(outcome) = receipt_conflict(&intent, &reply) {
                return Ok(outcome);
            }
            let binding = repository
                .load_command_caller_binding(&intent.command_id)
                .await?;
            if !binding.as_ref().is_some_and(|binding| {
                binding.command_id == intent.command_id
                    && caller_binding_matches_for(
                        binding,
                        authority,
                        &intent.pair_id,
                        request.sale_operation_id.is_some(),
                    )
            }) {
                return Err(pair_not_found().into());
            }
            record_pair_command_reply(repository, &intent, reply).await
        }
    }
}

async fn verify_awaiting_pos_command(
    pool: &DatabasePool,
    transport: &mut HttpPairCommandTransport,
    authority: &PosPairSubmitAuthority,
    pair_id: &str,
    command_id: &str,
    sale_retry: bool,
) -> Result<CommandTransportOutcome, BusinessError> {
    let pair_record = RecordId::new(pair_id.to_owned()).map_err(|_| pair_not_found())?;
    let authority = authority.clone();
    let finalize_authority = authority.clone();
    let finalize_pair = pair_record.clone();
    let pair_owned = pair_id.to_owned();
    let command_owned = command_id.to_owned();
    let verify_now = now_millis();
    let prepared = PgUnitOfWork::new(pool.clone())
        .run::<PairVerifyPrepare, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let authority = authority.clone();
                let pair_record = pair_record.clone();
                let pair_owned = pair_owned.clone();
                let command_owned = command_owned.clone();
                let sale_retry = sale_retry;
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    let pair = repository
                        .load_pair(&pair_owned)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if pair.id != pair_record {
                        return Err(pair_not_found().into());
                    }
                    let intent = repository
                        .load_command_intent(&command_owned)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if intent.pair_id != pair.id {
                        return Err(pair_not_found().into());
                    }
                    let binding = repository
                        .load_command_caller_binding(&command_owned)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if !caller_binding_matches_for(&binding, &authority, &pair.id, sale_retry) {
                        return Err(pair_not_found().into());
                    }
                    let prepared =
                        prepare_verify_pair_command(&mut repository, &command_owned, verify_now)
                            .await?;
                    let scoped = match &prepared {
                        PairVerifyPrepare::Ready(ready) => ready.intent.pair_id == pair.id,
                        PairVerifyPrepare::Done(outcome) => outcome
                            .receipt
                            .as_ref()
                            .is_some_and(|receipt| receipt.pair_id == pair.id),
                    };
                    if scoped {
                        Ok(prepared)
                    } else {
                        Err(pair_not_found().into())
                    }
                })
            },
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => destination_unavailable(),
        })?;
    let prepared = match prepared {
        PairVerifyPrepare::Done(outcome) => return Ok(outcome),
        PairVerifyPrepare::Ready(prepared) => prepared,
    };
    transport.remember_verified_intent_record(&prepared.intent, verify_now)?;
    let lookup = lookup_prepared_pair_verify(transport, &prepared).await;
    let finalize_now = now_millis();
    PgUnitOfWork::new(pool.clone())
        .run::<CommandTransportOutcome, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let authority = finalize_authority.clone();
                let pair_record = finalize_pair.clone();
                let prepared = prepared.clone();
                let lookup = lookup.clone();
                let sale_retry = sale_retry;
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    let pair = repository
                        .load_pair(pair_record.as_str())
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if pair.id != pair_record {
                        return Err(pair_not_found().into());
                    }
                    let intent = repository
                        .load_command_intent(&prepared.intent.command_id)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if intent.pair_id != pair.id {
                        return Err(pair_not_found().into());
                    }
                    let binding = repository
                        .load_command_caller_binding(&prepared.intent.command_id)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if !caller_binding_matches_for(&binding, &authority, &pair.id, sale_retry) {
                        return Err(pair_not_found().into());
                    }
                    finalize_verify_pair_command(&mut repository, prepared, lookup, finalize_now)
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

pub async fn submit_pos_room_charge(
    pool: &DatabasePool,
    transport: &mut HttpPairCommandTransport,
    authority: &PosPairSubmitAuthority,
    request: &PosRoomChargeSubmitRequest,
) -> Result<CommandTransportOutcome, BusinessError> {
    let charge_target = requested_target(request)?;
    let authority = authority.clone();
    let verify_authority = authority.clone();
    let request = request.clone();
    let pair_id = request.pair_id.clone();
    let sale_retry = request.sale_operation_id.is_some();
    let now = now_millis();
    let seal_error = transport.set_charge_target(charge_target).err();
    let (prepared, resumed_unsent) = PgUnitOfWork::new(pool.clone())
        .run::<(PairCommandPrepare, bool), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let authority = authority.clone();
            let request = request.clone();
            let seal_error = seal_error.clone();
            Box::pin(async move {
                let mut recorded: Vec<String> = Vec::new();
                let mut currency_hits: Vec<String> = Vec::new();
                if let Some(operation) = &request.sale_operation_id {
                    let pair_id = RecordId::new(request.pair_id.clone())
                        .map_err(|_| transport_invalid())?;
                    let rows = sqlx::query(
                        "SELECT c.command_id,b.company_id,b.holding_id,b.branch_id,b.user_id,\
                         p.initiator_installation_id FROM installation_pair_commands c \
                         JOIN installation_pair_command_callers b ON b.command_id=c.command_id \
                         JOIN installation_pairs p ON p.id=c.pair_id \
                         WHERE c.pair_id=$1 AND c.company_id=$2 AND c.package_id=$3 \
                         AND c.kind=$4 AND c.purpose=$5 \
                         ORDER BY c.prepared_at,c.command_id LIMIT 1000",
                    )
                    .bind(request.pair_id.as_str())
                    .bind(authority.company_id.as_str())
                    .bind(CHARGE_TO_ROOM_PACKAGE)
                    .bind(CHARGE_TO_ROOM_KIND)
                    .bind(POS_ROOM_CHARGE_PURPOSE)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| destination_unavailable())?;
                    let mut raw: Vec<(String, String, String, String, String, String)> =
                        Vec::with_capacity(rows.len());
                    for row in &rows {
                        raw.push((
                            row.try_get("command_id")
                                .map_err(|_| destination_unavailable())?,
                            row.try_get("company_id")
                                .map_err(|_| destination_unavailable())?,
                            row.try_get("holding_id")
                                .map_err(|_| destination_unavailable())?,
                            row.try_get("branch_id")
                                .map_err(|_| destination_unavailable())?,
                            row.try_get("user_id")
                                .map_err(|_| destination_unavailable())?,
                            row.try_get("initiator_installation_id")
                                .map_err(|_| destination_unavailable())?,
                        ));
                    }
                    recorded = legacy_candidates(&raw, &pair_id, operation);
                    let ids = currency_command_ids(&pair_id, &authority.company_id, operation);
                    let rows = sqlx::query(
                        "SELECT c.command_id FROM installation_pair_commands c \
                         WHERE c.command_id = ANY($1)",
                    )
                    .bind(&ids)
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| destination_unavailable())?;
                    for row in &rows {
                        currency_hits.push(
                            row.try_get("command_id")
                                .map_err(|_| destination_unavailable())?,
                        );
                    }
                }
                let mut repository = PgFieldSharing::new(connection);
                prepare_pos_first_send_sealed(
                    &mut repository,
                    &authority,
                    &request,
                    now,
                    &seal_error,
                    &recorded,
                    Some(&currency_hits),
                )
                .await
            })
        })
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => destination_unavailable(),
        })?;
    let (intent, envelope) = match prepared {
        PairCommandPrepare::Done(outcome) => {
            if outcome.status == CommandStatus::AwaitingOutcome && outcome.receipt.is_none() {
                let command_id = outcome.command_id.clone();
                match verify_awaiting_pos_command(
                    pool,
                    transport,
                    &verify_authority,
                    &pair_id,
                    &command_id,
                    sale_retry,
                )
                .await
                {
                    Ok(verified) => return Ok(verified),
                    Err(_) => return Ok(outcome),
                }
            }
            return Ok(outcome);
        }
        PairCommandPrepare::Ready { intent, envelope } => (intent, envelope),
    };
    let reply = if resumed_unsent {
        transport.remember_verified_intent_record(&intent, now_millis())?;
        match reconcile_lost_ack(transport, &intent).await {
            TransportReply::Receipt(receipt) => TransportReply::Receipt(receipt),
            TransportReply::Unknown => send_reply(transport, &envelope, &intent).await,
        }
    } else {
        send_reply(transport, &envelope, &intent).await
    };
    if let Some(outcome) = receipt_conflict(&intent, &reply) {
        return Ok(outcome);
    }
    let recorded_intent = intent.clone();
    let recorded_reply = reply.clone();
    let record_authority = verify_authority.clone();
    match PgUnitOfWork::new(pool.clone())
        .run::<CommandTransportOutcome, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let intent = recorded_intent.clone();
                let reply = recorded_reply.clone();
                let record_authority = record_authority.clone();
                let sale_retry = sale_retry;
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    let pair = repository
                        .load_pair(intent.pair_id.as_str())
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if pair.id != intent.pair_id {
                        return Err(pair_not_found().into());
                    }
                    let binding = repository
                        .load_command_caller_binding(&intent.command_id)
                        .await?
                        .ok_or_else(pair_not_found)?;
                    if !caller_binding_matches_for(
                        &binding,
                        &record_authority,
                        &pair.id,
                        sale_retry,
                    ) {
                        return Err(pair_not_found().into());
                    }
                    record_pair_command_reply(&mut repository, &intent, reply).await
                })
            },
        )
        .await
    {
        Ok(outcome) => Ok(outcome),
        Err(PgTransactionError::Business(error)) => Err(error),
        Err(PgTransactionError::Persistence(_)) => Err(destination_unavailable()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pair_command_transport::{PairInstallationIdentity, charge_payload_hash};
    use erpx_identity_access_server::public::field_sharing::{
        CentralCopyRetention, CommandEnvelope, CommandIntent, CommandReceipt, CommandStatus,
        FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition, FieldRevocationTombstone,
        FieldSharingError, FieldSharingPolicy, InstallationPair, PairAppGrant, PairAppGrantState,
        PairCommandLookup, PairDirection, PairFuture, PairState, ProjectedField,
        PublicationRegistry, PublishedField, ReceiptOutcome, SharingDisposition,
        SnapshotFreshness, TransportReply,
    };
    use erpx_platform_shared_server::public::{AssignmentId, HoldingId};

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
            field_class: Some(FieldClass::Normal),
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
            offline_grant: Some(WorkflowOfflineGrant {
                holding_id: HoldingId::new("holding-1").unwrap(),
                company_id: CompanyId::new("company-1").unwrap(),
                branch_id: Some(RecordId::new("branch-1").unwrap()),
                department_id: None,
                user_id: UserId::new("user-cashier").unwrap(),
                session_id: RecordId::new("session-1").unwrap(),
                assignment_id: AssignmentId::new("assignment-1").unwrap(),
                assignment_version: 1,
                role: "cashier".to_owned(),
                role_revision: 1,
                identity_version: 1,
                selection_revision: 1,
                hr_appointment_version: None,
                emergency_until: None,
                expires_at: 2_000_000_000,
            }),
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
            sale_operation_id: None,
            currency: String::new(),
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
        fail_receipt_save: bool,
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
                if self.fail_receipt_save {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PAIR_DESTINATION_UNAVAILABLE",
                        "The destination installation is unavailable.",
                    ));
                }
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

        fn load_queued_command_intents<'a>(
            &'a mut self,
            pair_id: &'a str,
        ) -> PairFuture<'a, Vec<CommandIntent>, Self::Error> {
            Box::pin(async move {
                let done: Vec<String> = self
                    .receipts
                    .iter()
                    .map(|row| row.command_id.clone())
                    .collect();
                let mut queued: Vec<CommandIntent> = self
                    .intents
                    .iter()
                    .filter(|intent| {
                        intent.pair_id.as_str() == pair_id
                            && !done.contains(&intent.command_id)
                    })
                    .cloned()
                    .collect();
                queued.sort_by(|left, right| {
                    left.prepared_at
                        .cmp(&right.prepared_at)
                        .then_with(|| left.command_id.cmp(&right.command_id))
                });
                Ok(queued)
            })
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum FakeMode {
        Confirm,
        ConfirmWrongHash,
        ConfirmWrongPair,
        Unknown,
        Fail,
        Timeout,
    }

    struct FakeTransport {
        sends: usize,
        lookups: usize,
        last_lookup: Option<String>,
        lookup: Option<CommandReceipt>,
        lookup_fail: bool,
        mode: FakeMode,
    }

    impl FakeTransport {
        fn new(mode: FakeMode) -> Self {
            Self {
                sends: 0,
                lookups: 0,
                last_lookup: None,
                lookup: None,
                lookup_fail: false,
                mode,
            }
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
                    FakeMode::ConfirmWrongHash => Ok(TransportReply::Receipt(CommandReceipt {
                        command_id: envelope.command_id.clone(),
                        pair_id: envelope.pair_id.clone(),
                        package_id: envelope.package_id.clone(),
                        kind: envelope.kind.clone(),
                        payload_hash: "f".repeat(64),
                        outcome: ReceiptOutcome::Confirmed,
                        reason: None,
                        recorded_at: envelope.prepared_at,
                        checked_at: envelope.prepared_at,
                    })),
                    FakeMode::ConfirmWrongPair => Ok(TransportReply::Receipt(CommandReceipt {
                        command_id: envelope.command_id.clone(),
                        pair_id: RecordId::new("pair-2").unwrap(),
                        package_id: envelope.package_id.clone(),
                        kind: envelope.kind.clone(),
                        payload_hash: envelope.payload_hash.clone(),
                        outcome: ReceiptOutcome::Confirmed,
                        reason: None,
                        recorded_at: envelope.prepared_at,
                        checked_at: envelope.prepared_at,
                    })),
                    FakeMode::Unknown => Ok(TransportReply::Unknown),
                    FakeMode::Fail | FakeMode::Timeout => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    )),
                }
            })
        }

        fn lookup_receipt<'a>(
            &'a mut self,
            command_id: &'a str,
        ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
            Box::pin(async move {
                self.lookups += 1;
                self.last_lookup = Some(command_id.to_owned());
                if self.lookup_fail {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PAIR_TRANSPORT_UNAVAILABLE",
                        "The peer installation did not answer.",
                    ));
                }
                Ok(self.lookup.clone())
            })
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
    async fn unsent_intent_peer_confirmed_recovers_by_lookup_without_resend() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, None));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup =
            Some(peer_receipt(cmd_intent(1500, None).payload_hash.clone()));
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
        assert_eq!(transport.sends, 0);
        assert_eq!(transport.lookups, 1);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.receipt, outcome.receipt);
        assert_eq!(transport.sends, 0);
        assert_eq!(transport.lookups, 1);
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
        let mut caller = authority();
        caller.company_id = CompanyId::new("company-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &caller,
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
        let mut caller = authority();
        caller.local_installation_id = InstallationId::new("install-b").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &caller,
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
        let mut caller = authority();
        caller.holding_id = HoldingId::new("holding-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &caller,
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
    async fn unclassified_policy_denied_before_send() {
        let mut repo = cmd_repo();
        repo.policies[0].field_class = None;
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
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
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
        assert_eq!(transport.lookups, 2);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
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
    async fn queued_submit_by_different_user_persists_nothing_and_sends_nothing() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, None));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut other = authority();
        other.user_id = UserId::new("user-other").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, None);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].user_id.as_str(), "user-cashier");
        assert!(repo.receipts.is_empty());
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
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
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

    #[tokio::test]
    async fn revoked_app_grant_replay_stays_held_with_receipt() {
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
        repo.grants[0].state = PairAppGrantState::Revoked;
        let replay = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replay.status, CommandStatus::Confirmed);
        assert_eq!(replay.held.as_deref(), Some("PAIR_APP_GRANT_REVOKED"));
        assert_eq!(replay.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn rotated_grant_revision_replay_stays_held_with_receipt() {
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
        let rotated = "d".repeat(64);
        repo.pair.as_mut().unwrap().grant_revision = rotated.clone();
        repo.policies[0].grant_revision = rotated.clone();
        repo.registry.as_mut().unwrap().grant_revision = rotated;
        let replay = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(replay.status, CommandStatus::Confirmed);
        assert_eq!(replay.held.as_deref(), Some("FIELD_SHARING_POLICY_STALE"));
        assert_eq!(replay.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn changed_amount_after_confirmation_conflicts_with_stored_receipt() {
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
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1400),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Conflicted);
        assert_eq!(second.payload_hash, first.payload_hash);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.intents[0].fields[0].value, 1500);
    }

    #[tokio::test]
    async fn conflicting_submit_does_not_change_caller_binding() {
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
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].submitted_at, 200);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn fresh_client_id_same_sale_operation_returns_stored_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        assert!(first.command_id.starts_with("pos-room-charge-"));
        let mut retry = request(1500);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn fresh_client_id_same_sale_operation_different_amount_conflicts_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut retry = request(1400);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Conflicted);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn fresh_client_id_same_sale_operation_different_target_conflicts_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut retry = request(1500);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        retry.account_id = "account-2".to_owned();
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Conflicted);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.payload_hash, first.payload_hash);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].target.as_ref().unwrap().account_id, "account-1");
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
    }

    #[tokio::test]
    async fn same_sale_operation_currency_change_reuses_stored_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        first_request.currency = "THB".to_owned();
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut retry = request(1500);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        retry.currency = "USD".to_owned();
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        let mut changed_amount = request(1400);
        changed_amount.command_id = "cmd-0003".to_owned();
        changed_amount.sale_operation_id = Some("sale-op-1".to_owned());
        changed_amount.currency = "USD".to_owned();
        let third = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &changed_amount,
            500,
        )
        .await
        .unwrap();
        assert_eq!(third.status, CommandStatus::Conflicted);
        assert_eq!(third.command_id, first.command_id);
        assert_eq!(third.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    fn legacy_sale_id(branch: &str, user: &str, operation: &str) -> String {
        legacy_command_id(
            &RecordId::new("pair-1").unwrap(),
            &CompanyId::new("company-1").unwrap(),
            &HoldingId::new("holding-1").unwrap(),
            &RecordId::new(branch).unwrap(),
            &UserId::new(user).unwrap(),
            &InstallationId::new("install-a").unwrap(),
            operation,
        )
    }

    fn seed_sale_intent(repo: &mut FakeRepo, command_id: &str, amount: i64, sent_at: Option<i64>) {
        let mut intent = cmd_intent(amount, sent_at);
        intent.command_id = command_id.to_owned();
        repo.intents.push(intent);
    }

    fn seed_sale_binding(repo: &mut FakeRepo, command_id: &str, branch: &str, user: &str) {
        let mut binding = cmd_binding();
        binding.command_id = command_id.to_owned();
        binding.branch_id = RecordId::new(branch).unwrap();
        binding.user_id = UserId::new(user).unwrap();
        repo.bindings.push(binding);
    }

    fn seed_sale_receipt(repo: &mut FakeRepo, command_id: &str, amount: i64) {
        let intent = repo
            .intents
            .iter()
            .find(|row| row.command_id == command_id)
            .unwrap()
            .clone();
        assert_eq!(amount, intent.fields[0].value);
        repo.receipts.push(CommandReceipt {
            command_id: intent.command_id.clone(),
            pair_id: intent.pair_id.clone(),
            package_id: intent.package_id.clone(),
            kind: intent.kind.clone(),
            payload_hash: intent.payload_hash.clone(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        });
    }

    fn sale_request(amount: i64, operation: &str) -> PosRoomChargeSubmitRequest {
        let mut req = request(amount);
        req.command_id = "cmd-0002".to_owned();
        req.sale_operation_id = Some(operation.to_owned());
        req
    }

    #[tokio::test]
    async fn legacy_recorded_sale_reused_under_new_canonical_key_without_resend() {
        let mut repo = cmd_repo();
        let legacy = legacy_sale_id("branch-1", "user-cashier", "sale-op-1");
        seed_sale_intent(&mut repo, &legacy, 1500, Some(200));
        seed_sale_binding(&mut repo, &legacy, "branch-1", "user-cashier");
        seed_sale_receipt(&mut repo, &legacy, 1500);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.command_id, legacy);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn legacy_pending_sale_changed_user_adopted_without_resend() {
        let mut repo = cmd_repo();
        let legacy = legacy_sale_id("branch-9", "user-other", "sale-op-1");
        seed_sale_intent(&mut repo, &legacy, 1500, Some(200));
        seed_sale_binding(&mut repo, &legacy, "branch-9", "user-other");
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.command_id, legacy);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert!(transport.lookups >= 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn legacy_pending_sale_changed_amount_conflicts_without_send() {
        let mut repo = cmd_repo();
        let legacy = legacy_sale_id("branch-9", "user-other", "sale-op-1");
        seed_sale_intent(&mut repo, &legacy, 1400, Some(200));
        seed_sale_binding(&mut repo, &legacy, "branch-9", "user-other");
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.command_id, legacy);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 1);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn currency_scoped_pending_sale_mismatched_currency_denied_without_send() {
        let mut repo = cmd_repo();
        let scoped = currency_command_id(
            &RecordId::new("pair-1").unwrap(),
            &CompanyId::new("company-1").unwrap(),
            "sale-op-1",
            "THB",
        );
        seed_sale_intent(&mut repo, &scoped, 1500, Some(200));
        seed_sale_binding(&mut repo, &scoped, "branch-1", "user-cashier");
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut retry = sale_request(1500, "sale-op-1");
        retry.currency = "USD".to_owned();
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.command_id, scoped);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 1);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn legacy_recorded_sale_changed_user_adopted_without_resend() {
        let mut repo = cmd_repo();
        let legacy = legacy_sale_id("branch-9", "user-other", "sale-op-1");
        seed_sale_intent(&mut repo, &legacy, 1500, Some(200));
        seed_sale_binding(&mut repo, &legacy, "branch-9", "user-other");
        seed_sale_receipt(&mut repo, &legacy, 1500);
        let rows = vec![(
            legacy.clone(),
            "company-1".to_owned(),
            "holding-1".to_owned(),
            "branch-9".to_owned(),
            "user-other".to_owned(),
            "install-a".to_owned(),
        )];
        assert_eq!(
            legacy_candidates(&rows, &RecordId::new("pair-1").unwrap(), "sale-op-1"),
            vec![legacy.clone()]
        );
        let (prepared, _) = prepare_pos_first_send(
            &mut repo,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
            &[legacy.clone()],
            None,
        )
        .await
        .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(outcome.command_id, legacy);
                assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
            }
            PairCommandPrepare::Ready { .. } => panic!("recorded sale must not be ready"),
        }
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn currency_recorded_sale_cross_currency_reused_without_resend() {
        let mut repo = cmd_repo();
        let scoped = currency_command_id(
            &RecordId::new("pair-1").unwrap(),
            &CompanyId::new("company-1").unwrap(),
            "sale-op-1",
            "THB",
        );
        seed_sale_intent(&mut repo, &scoped, 1500, Some(200));
        seed_sale_binding(&mut repo, &scoped, "branch-1", "user-cashier");
        seed_sale_receipt(&mut repo, &scoped, 1500);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut retry = sale_request(1500, "sale-op-1");
        retry.currency = "USD".to_owned();
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.command_id, scoped);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn currency_probe_prefers_receipted_match_over_pending_mismatch() {
        let mut repo = cmd_repo();
        let pair = RecordId::new("pair-1").unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let pending = currency_command_id(&pair, &company, "sale-op-1", "AED");
        let receipted = currency_command_id(&pair, &company, "sale-op-1", "THB");
        seed_sale_intent(&mut repo, &pending, 1400, Some(200));
        seed_sale_binding(&mut repo, &pending, "branch-1", "user-cashier");
        seed_sale_intent(&mut repo, &receipted, 1500, Some(200));
        seed_sale_binding(&mut repo, &receipted, "branch-1", "user-cashier");
        seed_sale_receipt(&mut repo, &receipted, 1500);
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut retry = sale_request(1500, "sale-op-1");
        retry.currency = "USD".to_owned();
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(outcome.command_id, receipted);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 2);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn batch_currency_hits_prefer_receipted_match() {
        let mut repo = cmd_repo();
        let pair = RecordId::new("pair-1").unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let pending = currency_command_id(&pair, &company, "sale-op-1", "AED");
        let receipted = currency_command_id(&pair, &company, "sale-op-1", "THB");
        seed_sale_intent(&mut repo, &pending, 1400, Some(200));
        seed_sale_binding(&mut repo, &pending, "branch-1", "user-cashier");
        seed_sale_intent(&mut repo, &receipted, 1500, Some(200));
        seed_sale_binding(&mut repo, &receipted, "branch-1", "user-cashier");
        seed_sale_receipt(&mut repo, &receipted, 1500);
        let (prepared, _) = prepare_pos_first_send(
            &mut repo,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
            &[],
            Some(&[pending, receipted.clone()]),
        )
        .await
        .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(outcome.command_id, receipted);
                assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
            }
            PairCommandPrepare::Ready { .. } => {
                panic!("batch receipted match must not be ready")
            }
        }
    }

    #[tokio::test]
    async fn batch_empty_currency_hits_skip_currency_probe() {
        let mut repo = cmd_repo();
        let pair = RecordId::new("pair-1").unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let receipted = currency_command_id(&pair, &company, "sale-op-1", "THB");
        seed_sale_intent(&mut repo, &receipted, 1500, Some(200));
        seed_sale_binding(&mut repo, &receipted, "branch-1", "user-cashier");
        seed_sale_receipt(&mut repo, &receipted, 1500);
        let (prepared, _) = prepare_pos_first_send(
            &mut repo,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
            &[],
            Some(&[]),
        )
        .await
        .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                panic!("batch empty hits must not adopt probed currency {outcome:?}")
            }
            PairCommandPrepare::Ready { intent, .. } => {
                assert_eq!(
                    intent.command_id,
                    canonical_command_id(&pair, &company, "sale-op-1")
                );
            }
        }
    }

    #[tokio::test]
    async fn distinct_operation_same_payload_pending_sale_not_denied() {
        let mut repo = cmd_repo();
        let first_id = canonical_command_id(
            &RecordId::new("pair-1").unwrap(),
            &CompanyId::new("company-1").unwrap(),
            "sale-op-1",
        );
        seed_sale_intent(&mut repo, &first_id, 1500, Some(200));
        seed_sale_binding(&mut repo, &first_id, "branch-1", "user-cashier");
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut repeat = sale_request(1500, "sale-op-2");
        repeat.currency = "USD".to_owned();
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &repeat,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_ne!(outcome.command_id, first_id);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 2);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn legacy_pending_sales_payload_match_preferred_over_earliest() {
        let mut repo = cmd_repo();
        let earlier = legacy_sale_id("branch-9", "user-a", "sale-op-1");
        let matching = legacy_sale_id("branch-8", "user-b", "sale-op-1");
        seed_sale_intent(&mut repo, &earlier, 1400, Some(200));
        seed_sale_binding(&mut repo, &earlier, "branch-9", "user-a");
        seed_sale_intent(&mut repo, &matching, 1500, Some(200));
        seed_sale_binding(&mut repo, &matching, "branch-8", "user-b");
        repo.intents
            .iter_mut()
            .find(|row| row.command_id == earlier)
            .unwrap()
            .prepared_at = 100;
        repo.intents
            .iter_mut()
            .find(|row| row.command_id == matching)
            .unwrap()
            .prepared_at = 300;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &sale_request(1500, "sale-op-1"),
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.command_id, matching);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.intents.len(), 2);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn new_sale_operation_preserves_legitimate_repeat_and_partial_payment() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut repeat = request(1500);
        repeat.command_id = "cmd-0002".to_owned();
        repeat.sale_operation_id = Some("sale-op-2".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &repeat,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_ne!(second.command_id, first.command_id);
        assert_eq!(transport.sends, 2);
        let mut partial = request(500);
        partial.command_id = "cmd-0003".to_owned();
        partial.sale_operation_id = Some("sale-op-3".to_owned());
        let third = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &partial,
            500,
        )
        .await
        .unwrap();
        assert_eq!(third.status, CommandStatus::Confirmed);
        assert_eq!(transport.sends, 3);
        assert_eq!(repo.intents.len(), 3);
        assert_eq!(repo.receipts.len(), 3);
    }

    #[tokio::test]
    async fn same_sale_operation_different_user_reuses_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut other = authority();
        other.user_id = UserId::new("user-other").unwrap();
        let mut retry = request(1500);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].user_id.as_str(), "user-cashier");
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn same_sale_operation_different_branch_reuses_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::Confirmed);
        let mut other = authority();
        other.branch_id = RecordId::new("branch-2").unwrap();
        let mut retry = request(1500);
        retry.command_id = "cmd-0002".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].branch_id.as_str(), "branch-1");
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn invalid_sale_operation_id_is_invalid_without_send() {
        for operation in ["", "sale op 1"] {
            let mut repo = cmd_repo();
            let mut transport = FakeTransport::new(FakeMode::Confirm);
            let mut bad = request(1500);
            bad.sale_operation_id = Some(operation.to_owned());
            let error = submit_pos_room_charge_first_send(
                &mut repo,
                &mut transport,
                &authority(),
                &bad,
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
    async fn record_failure_propagates_instead_of_downgraded_awaiting() {
        let mut repo = cmd_repo();
        repo.fail_receipt_save = true;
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
        assert_eq!(error.code, "PAIR_DESTINATION_UNAVAILABLE");
        assert_eq!(transport.sends, 1);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    fn peer_receipt(payload_hash: String) -> CommandReceipt {
        CommandReceipt {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            package_id: CHARGE_TO_ROOM_PACKAGE.to_owned(),
            kind: CHARGE_TO_ROOM_KIND.to_owned(),
            payload_hash,
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: NOW,
            checked_at: NOW,
        }
    }

    #[tokio::test]
    async fn lost_ack_unknown_recovers_matching_receipt_by_lookup_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Unknown);
        transport.lookup = Some(peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone()));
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(first.receipt, Some(repo.receipts[0].clone()));
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn lost_ack_lookup_mismatch_never_confirms_or_resends() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        transport.lookup = Some(peer_receipt("f".repeat(64)));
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    #[tokio::test]
    async fn immediate_receipt_wrong_hash_never_confirms_or_persists() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::ConfirmWrongHash);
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
        assert_eq!(outcome.receipt.as_ref().unwrap().payload_hash, "f".repeat(64));
        assert_eq!(outcome.payload_hash, repo.intents[0].payload_hash);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 0);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    #[tokio::test]
    async fn immediate_receipt_wrong_pair_never_confirms_or_persists() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::ConfirmWrongPair);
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
        assert_eq!(outcome.receipt.as_ref().unwrap().pair_id.as_str(), "pair-2");
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 0);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    #[tokio::test]
    async fn lost_ack_lookup_wrong_pair_never_confirms_or_resends() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Fail);
        let mut receipt = peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone());
        receipt.pair_id = RecordId::new("pair-2").unwrap();
        transport.lookup = Some(receipt);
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    #[tokio::test]
    async fn inconsistent_stored_receipt_replay_returns_owner_conflicted_held_without_send() {
        let mut repo = cmd_repo();
        let stored = cmd_intent(1500, Some(200));
        repo.intents.push(stored.clone());
        repo.bindings.push(cmd_binding());
        repo.receipts.push(CommandReceipt {
            command_id: stored.command_id.clone(),
            pair_id: stored.pair_id.clone(),
            package_id: stored.package_id.clone(),
            kind: stored.kind.clone(),
            payload_hash: "f".repeat(64),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: 250,
            checked_at: 250,
        });
        let pair = repo.pair.as_mut().unwrap();
        pair.state = PairState::Revoked;
        pair.terminal_at = Some(400);
        pair.version = 3;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            500,
        )
        .await
        .unwrap();
        assert_eq!(outcome.command_id, stored.command_id);
        assert_eq!(outcome.status, CommandStatus::Conflicted);
        assert_eq!(outcome.held.as_deref(), Some("INSTALLATION_PAIR_REVOKED"));
        assert_eq!(outcome.payload_hash, stored.payload_hash);
        assert_eq!(outcome.receipt, None);
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].payload_hash, "f".repeat(64));
        assert_eq!(repo.receipts[0].recorded_at, 250);
        assert_eq!(repo.receipts[0].checked_at, 250);
        let mut other = authority();
        other.user_id = UserId::new("user-other").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.receipts[0].payload_hash, "f".repeat(64));
    }

    #[tokio::test]
    async fn transport_timeout_after_peer_processed_recovers_receipt_and_resubmit_sends_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
        transport.lookup = Some(peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone()));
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(first.receipt, Some(repo.receipts[0].clone()));
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.receipt, first.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn transport_timeout_without_receipt_stays_awaiting_and_resubmit_sends_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        assert!(repo.receipts.is_empty());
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
        assert_eq!(second.receipt, None);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn transport_timeout_with_lookup_failure_stays_awaiting_and_resubmit_sends_once() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
        transport.lookup_fail = true;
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
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        assert!(repo.receipts.is_empty());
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
        assert_eq!(second.receipt, None);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn ambiguous_replay_checks_original_command_status_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::AwaitingOutcome);
        assert_eq!(first.receipt, None);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert_eq!(
            transport.last_lookup.as_deref(),
            Some(first.command_id.as_str())
        );
        let mut receipt = peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone());
        receipt.command_id = first.command_id.clone();
        transport.lookup = Some(receipt);
        let mut retry = request(1500);
        retry.command_id = "cmd-9999".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
        assert_eq!(
            transport.last_lookup.as_deref(),
            Some(first.command_id.as_str())
        );
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        let third = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &retry,
            500,
        )
        .await
        .unwrap();
        assert_eq!(third.status, CommandStatus::Confirmed);
        assert_eq!(third.receipt, second.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
    }

    #[tokio::test]
    async fn timed_out_sale_retry_uses_original_identity_through_fresh_transport_without_resend() {
        let mut repo = cmd_repo();
        let mut first_transport = FakeTransport::new(FakeMode::Timeout);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut first_transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::AwaitingOutcome);
        assert_eq!(first.receipt, None);
        assert_eq!(first_transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert!(repo.receipts.is_empty());
        let mut fresh_transport = FakeTransport::new(FakeMode::Confirm);
        let mut receipt = peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone());
        receipt.command_id = first.command_id.clone();
        fresh_transport.lookup = Some(receipt);
        let mut retry = request(1500);
        retry.command_id = "cmd-9999".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut fresh_transport,
            &authority(),
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(fresh_transport.sends, 0);
        assert_eq!(fresh_transport.lookups, 1);
        assert_eq!(
            fresh_transport.last_lookup.as_deref(),
            Some(first.command_id.as_str())
        );
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(second.receipt, Some(repo.receipts[0].clone()));
        let third = submit_pos_room_charge_first_send(
            &mut repo,
            &mut fresh_transport,
            &authority(),
            &retry,
            500,
        )
        .await
        .unwrap();
        assert_eq!(third.status, CommandStatus::Confirmed);
        assert_eq!(third.command_id, first.command_id);
        assert_eq!(third.receipt, second.receipt);
        assert_eq!(fresh_transport.sends, 0);
        assert_eq!(fresh_transport.lookups, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn lost_reply_retry_by_changed_role_recovers_receipt_without_resend() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
        let mut first_request = request(1500);
        first_request.sale_operation_id = Some("sale-op-1".to_owned());
        let first = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &first_request,
            NOW,
        )
        .await
        .unwrap();
        assert_eq!(first.status, CommandStatus::AwaitingOutcome);
        assert_eq!(first.receipt, None);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 1);
        assert!(repo.receipts.is_empty());
        let mut receipt = peer_receipt(cmd_intent(1500, Some(NOW)).payload_hash.clone());
        receipt.command_id = first.command_id.clone();
        transport.lookup = Some(receipt);
        let mut changed = authority();
        changed.user_id = UserId::new("user-other").unwrap();
        changed.branch_id = RecordId::new("branch-2").unwrap();
        let mut retry = request(1500);
        retry.command_id = "cmd-9999".to_owned();
        retry.sale_operation_id = Some("sale-op-1".to_owned());
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &changed,
            &retry,
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Confirmed);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(second.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(repo.bindings.len(), 1);
        assert_eq!(repo.bindings[0].user_id.as_str(), "user-cashier");
        assert_eq!(repo.bindings[0].branch_id.as_str(), "branch-1");
        let mut changed_amount = retry.clone();
        changed_amount.amount_minor = 1400;
        let third = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &changed,
            &changed_amount,
            500,
        )
        .await
        .unwrap();
        assert_eq!(third.status, CommandStatus::Conflicted);
        assert_eq!(third.command_id, first.command_id);
        assert_eq!(third.receipt, second.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn ambiguous_replay_lookup_mismatch_never_confirms_or_resends() {
        let mut repo = cmd_repo();
        let mut transport = FakeTransport::new(FakeMode::Timeout);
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
        assert_eq!(first.command_id, "cmd-0001");
        transport.lookup = Some(peer_receipt("f".repeat(64)));
        let second = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(second.status, CommandStatus::Conflicted);
        assert_eq!(second.command_id, first.command_id);
        assert_eq!(transport.sends, 1);
        assert_eq!(transport.lookups, 2);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
        assert!(repo
            .receipts
            .iter()
            .all(|row| row.outcome != ReceiptOutcome::Confirmed));
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
    }

    #[test]
    fn request_wire_rejects_trusted_fields_and_missing_target() {
        let plain: PosRoomChargeSubmitRequest = serde_json::from_str(
            r#"{"command_id":"cmd-0001","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1"}"#,
        )
        .unwrap();
        assert_eq!(plain, request(1500));
        let with_operation: PosRoomChargeSubmitRequest = serde_json::from_str(
            r#"{"command_id":"cmd-0002","pair_id":"pair-1","amount_minor":1500,"property_id":"property-1","stay_id":"stay-1","account_id":"account-1","sale_operation_id":"sale-op-1"}"#,
        )
        .unwrap();
        let mut expected = request(1500);
        expected.command_id = "cmd-0002".to_owned();
        expected.sale_operation_id = Some("sale-op-1".to_owned());
        assert_eq!(with_operation, expected);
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

    #[tokio::test]
    async fn awaiting_sent_intent_recovers_peer_receipt_by_lookup_without_resend() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup =
            Some(peer_receipt(cmd_intent(1500, Some(200)).payload_hash.clone()));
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
        assert_eq!(transport.sends, 0);
        assert_eq!(transport.lookups, 1);
        assert_eq!(transport.last_lookup.as_deref(), Some("cmd-0001"));
        assert_eq!(repo.receipts.len(), 1);
        assert_eq!(outcome.receipt, Some(repo.receipts[0].clone()));
        assert_eq!(repo.receipts[0].checked_at, NOW);
    }

    #[tokio::test]
    async fn awaiting_sent_intent_other_user_fails_closed_without_lookup_or_resend() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup =
            Some(peer_receipt(cmd_intent(1500, Some(200)).payload_hash.clone()));
        let mut other = authority();
        other.user_id = UserId::new("user-other").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert_eq!(transport.lookups, 0);
        assert!(repo.receipts.is_empty());
    }

    #[tokio::test]
    async fn awaiting_sent_intent_other_branch_fails_closed_without_lookup_or_resend() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        transport.lookup =
            Some(peer_receipt(cmd_intent(1500, Some(200)).payload_hash.clone()));
        let mut other = authority();
        other.branch_id = RecordId::new("branch-2").unwrap();
        let error = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &other,
            &request(1500),
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INSTALLATION_PAIR_NOT_FOUND");
        assert_eq!(transport.sends, 0);
        assert_eq!(transport.lookups, 0);
        assert!(repo.receipts.is_empty());
    }

    fn fresh_http_transport() -> HttpPairCommandTransport {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _ = listener.set_nonblocking(true);
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while std::time::Instant::now() < until {
                match listener.accept() {
                    Ok((stream, _)) => drop(stream),
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
                }
            }
        });
        HttpPairCommandTransport::new(
            std::collections::BTreeMap::from([(
                "pair-1".to_owned(),
                format!("http://127.0.0.1:{port}"),
            )]),
            Some(PairInstallationIdentity {
                installation_id: "install-a".to_owned(),
                fingerprint: "c".repeat(64),
                public_key: "d".repeat(64),
            }),
        )
    }

    #[tokio::test]
    async fn fresh_http_transport_rehydrates_persisted_sent_intent_by_lookup_only() {
        let mut repo = cmd_repo();
        repo.intents.push(cmd_intent(1500, Some(200)));
        repo.bindings.push(cmd_binding());
        let mut transport = fresh_http_transport();
        let prepared = match prepare_verify_pair_command(&mut repo, "cmd-0001", NOW)
            .await
            .unwrap()
        {
            PairVerifyPrepare::Ready(prepared) => prepared,
            PairVerifyPrepare::Done(_) => {
                panic!("persisted sent intent without receipt must prepare verify")
            }
        };
        assert_eq!(
            lookup_prepared_pair_verify(&mut transport, &prepared).await,
            PairCommandLookup::NotFound
        );
        transport
            .remember_verified_intent_record(&prepared.intent, NOW)
            .unwrap();
        let lookup = lookup_prepared_pair_verify(&mut transport, &prepared).await;
        assert_eq!(lookup, PairCommandLookup::Unavailable);
        let outcome = finalize_verify_pair_command(&mut repo, prepared, lookup, NOW)
            .await
            .unwrap();
        assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
        assert_eq!(outcome.receipt, None);
        assert_eq!(outcome.held, None);
        assert!(repo.receipts.is_empty());
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(200));
    }

    #[tokio::test]
    async fn fresh_http_transport_seed_rejects_wrong_pair_and_keeps_persisted_routing() {
        let mut transport = fresh_http_transport();
        transport
            .remember_verified_intent("cmd-0001", "pair-1")
            .unwrap();
        let error = transport
            .remember_verified_intent("cmd-0001", "pair-2")
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
        assert!(transport
            .lookup_receipt("cmd-other")
            .await
            .unwrap()
            .is_none());
        let error = transport.lookup_receipt("cmd-0001").await.unwrap_err();
        match error {
            FieldSharingError::Business(error) => {
                assert_eq!(error.code, "PAIR_TRANSPORT_UNAVAILABLE")
            }
            FieldSharingError::Persistence(_) => {
                panic!("peer lookup failure must stay business unavailable")
            }
        }
    }

    #[tokio::test]
    async fn unsealed_submit_reaches_prepare_before_seal_gate() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;
        let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
        let mut transport = fresh_http_transport();
        let error = submit_pos_room_charge(&pool, &mut transport, &authority(), &request(1500))
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_DESTINATION_UNAVAILABLE");
        let error = transport
            .set_charge_target(requested_target(&request(1500)).unwrap())
            .unwrap_err();
        assert_eq!(error.code, "PAIR_CHARGE_TARGET_SEAL_REQUIRED");
        let mut bad = request(1500);
        bad.property_id = "property 1".to_owned();
        let error = submit_pos_room_charge(&pool, &mut transport, &authority(), &bad)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PAIR_COMMAND_INVALID");
    }

    #[tokio::test]
    async fn seal_failed_ready_prepare_rolls_back_so_retry_sends_once() {
        let seal_error = fresh_http_transport()
            .set_charge_target(requested_target(&request(1500)).unwrap())
            .unwrap_err();
        assert_eq!(seal_error.code, "PAIR_CHARGE_TARGET_SEAL_REQUIRED");
        let mut repo = cmd_repo();
        let intents = repo.intents.clone();
        let bindings = repo.bindings.clone();
        let error = prepare_pos_first_send_sealed(
            &mut repo,
            &authority(),
            &request(1500),
            NOW,
            &Some(seal_error),
            &[],
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PAIR_CHARGE_TARGET_SEAL_REQUIRED");
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.intents[0].sent_at, Some(NOW));
        repo.intents = intents;
        repo.bindings = bindings;
        let mut transport = FakeTransport::new(FakeMode::Confirm);
        let outcome = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            400,
        )
        .await
        .unwrap();
        assert_eq!(outcome.status, CommandStatus::Confirmed);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.intents.len(), 1);
        assert_eq!(repo.receipts.len(), 1);
        let retry = submit_pos_room_charge_first_send(
            &mut repo,
            &mut transport,
            &authority(),
            &request(1500),
            500,
        )
        .await
        .unwrap();
        assert_eq!(retry.status, CommandStatus::Confirmed);
        assert_eq!(retry.receipt, outcome.receipt);
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
    }

    #[tokio::test]
    async fn seal_error_does_not_block_stored_receipt_replay() {
        let seal_error = fresh_http_transport()
            .set_charge_target(requested_target(&request(1500)).unwrap())
            .unwrap_err();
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
        let (prepared, _) = prepare_pos_first_send_sealed(
            &mut repo,
            &authority(),
            &request(1500),
            400,
            &Some(seal_error),
            &[],
            None,
        )
        .await
        .unwrap();
        match prepared {
            PairCommandPrepare::Done(outcome) => {
                assert_eq!(outcome.status, CommandStatus::Confirmed);
                assert_eq!(outcome.receipt, first.receipt);
            }
            PairCommandPrepare::Ready { .. } => {
                panic!("stored receipt replay must stay seal-free Done")
            }
        }
        assert_eq!(transport.sends, 1);
        assert_eq!(repo.receipts.len(), 1);
    }
}
