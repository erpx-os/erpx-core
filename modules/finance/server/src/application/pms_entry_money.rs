//! Finance-owned PMS entry money port: the carry/reversal producer leg of
//! the retained `capturePmsMoneyRecords` entry phase.
//!
//! The changed-records leg landed as `pms_money_capture` (quote inputs the
//! PMS consumer already collected). This module is the entry phase that
//! follows it: for every *new* `pms_entry` row the retained PMS application
//! classifies the entry in a fixed order and hands each leg to the Finance
//! producer, executing each statement before the next entry —
//!
//! 1. `total < 0` (a refund): with funding, every
//!    `funding:<entryId>` leg reverses its own `pms_entry` total after the
//!    funding sum is checked against `-total`; without funding, one
//!    reversal of `-total` against `row.originalId`.
//! 2. `online-payment:` / `counter-payment:` source keys: a carry of the
//!    full total against the provider payment's `requested` row, with the
//!    caller-supplied allocation offset (`providerPaymentOffset ?? 0`).
//! 3. `transfer` entries with an original: a carry against the counter
//!    entry's original total (the counter lookup is PMS record graph, so
//!    the caller resolves it and passes the source id here).
//! 4. `night:` source keys: a carry against the reviewed stay-price row
//!    for that night; the caller resolves the candidate through the
//!    retained `PMS_RD_COMMAND_MONEY_SNAPSHOT` read (descending version
//!    suffix) and passes the winning source id, or none when the read is
//!    empty.
//! 5. Any other funded entry: per-source carries after the funding sum is
//!    checked against `total`.
//! 6. Otherwise one plain `snapshotMoney` quote at the property currency.
//!
//! The classifier below is pure and preserves that branch order, the leg
//! order inside an entry and the retained `PMS_*` funding/price errors.
//! The generic producer plans (`plan_money_carry` / `plan_money_reversal`)
//! are the retained `snapshotMoneyCarry` / `snapshotMoneyReversal`
//! computations: proportional (cumulative, for allocated carries) USD from
//! the original evidence, and the negative-amount reversal plan whose USD
//! the database trigger allocates cumulatively. Implementations run on
//! the caller's connection inside the caller's serializable unit and mint
//! no authority of their own.
use crate::adapters::money_snapshot::{
    MoneySnapshotEvidence, MoneySnapshotInput, validate_money_snapshot_input,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use num_bigint::BigInt;
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

pub type FinancePmsEntryMoneyFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// One immutable snapshot identity, as used for an original/carried source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneySourceIdentity {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
}

/// The retained `snapshotMoneyCarry` request: the new row's identity and
/// date, the carried amount, an optional allocation offset inside the
/// original source, and the original identity. Carries take their
/// currency/scale/quote from the original evidence, never from today.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCarryInput {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub amount_units: i64,
    pub allocation_offset_units: Option<i64>,
    pub original: MoneySourceIdentity,
}

/// The retained `snapshotMoneyReversal` request: the new row's identity
/// and date, the positive amount to reverse, and the original identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyReversalInput {
    pub source_type: String,
    pub source_id: String,
    pub amount_kind: String,
    pub transaction_date: String,
    pub amount_units: i64,
    pub original: MoneySourceIdentity,
}

/// One executed leg of the entry phase, in retained execution order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PmsEntryMoneyOperation {
    /// `snapshotMoney`: quote at the property currency and persist plain.
    Plain(MoneySnapshotInput),
    /// `snapshotMoneyCarry` against the original evidence.
    Carry(MoneyCarryInput),
    /// `snapshotMoneyReversal` against the original evidence.
    Reversal(MoneyReversalInput),
}

impl PmsEntryMoneyOperation {
    fn target(&self) -> (&str, &str, &str) {
        match self {
            Self::Plain(input) => (
                input.source_type.as_str(),
                input.source_id.as_str(),
                input.amount_kind.as_str(),
            ),
            Self::Carry(input) => (
                input.source_type.as_str(),
                input.source_id.as_str(),
                input.amount_kind.as_str(),
            ),
            Self::Reversal(input) => (
                input.source_type.as_str(),
                input.source_id.as_str(),
                input.amount_kind.as_str(),
            ),
        }
    }
}

/// One funding source of a PMS entry (`row.data.funding[]`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsEntryFunding {
    pub entry_id: String,
    pub amount_units: i64,
}

/// One new `pms_entry` row as classified by the retained entry phase.
///
/// The record-graph resolutions stay with the PMS caller: for a transfer
/// it resolves the counter entry's `originalId` into
/// `transfer_original_source_id`, and for a `night:` entry it resolves the
/// `PMS_RD_COMMAND_MONEY_SNAPSHOT` candidates (highest version suffix) into
/// `night_candidate_source_id` (`None` when no candidate exists). The
/// property currency/scale are only read by the plain leg.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PmsEntryMoneyInput {
    pub entry_id: String,
    pub transaction_date: String,
    pub total_units: i64,
    pub source_key: String,
    pub kind: String,
    pub original_id: Option<String>,
    pub funding: Vec<PmsEntryFunding>,
    pub provider_payment_offset_units: Option<i64>,
    pub transfer_original_source_id: Option<String>,
    pub night_candidate_source_id: Option<String>,
    pub currency: String,
    pub currency_scale: Option<i64>,
}

fn identity(source_type: &str, source_id: &str, amount_kind: &str) -> MoneySourceIdentity {
    MoneySourceIdentity {
        source_type: source_type.into(),
        source_id: source_id.into(),
        amount_kind: amount_kind.into(),
    }
}

fn base(
    input: &PmsEntryMoneyInput,
    amount_kind: &str,
    amount_units: i64,
) -> (String, String, String, String, i64) {
    (
        "pms_entry".into(),
        input.entry_id.clone(),
        amount_kind.into(),
        input.transaction_date.clone(),
        amount_units,
    )
}

fn reversal(
    input: &PmsEntryMoneyInput,
    amount_kind: &str,
    amount_units: i64,
    original: MoneySourceIdentity,
) -> PmsEntryMoneyOperation {
    let (source_type, source_id, kind, transaction_date, _) =
        base(input, amount_kind, amount_units);
    PmsEntryMoneyOperation::Reversal(MoneyReversalInput {
        source_type,
        source_id,
        amount_kind: kind,
        transaction_date,
        amount_units,
        original,
    })
}

fn carry(
    input: &PmsEntryMoneyInput,
    amount_kind: &str,
    amount_units: i64,
    allocation_offset_units: Option<i64>,
    original: MoneySourceIdentity,
) -> PmsEntryMoneyOperation {
    let (source_type, source_id, kind, transaction_date, _) =
        base(input, amount_kind, amount_units);
    PmsEntryMoneyOperation::Carry(MoneyCarryInput {
        source_type,
        source_id,
        amount_kind: kind,
        transaction_date,
        amount_units,
        allocation_offset_units,
        original,
    })
}

fn funding_ops(
    input: &PmsEntryMoneyInput,
    leg: fn(&PmsEntryMoneyInput, &PmsEntryFunding) -> PmsEntryMoneyOperation,
) -> Vec<PmsEntryMoneyOperation> {
    input
        .funding
        .iter()
        .map(|source| leg(input, source))
        .collect()
}

fn funding_sum(input: &PmsEntryMoneyInput) -> BigInt {
    input
        .funding
        .iter()
        .map(|source| BigInt::from(source.amount_units))
        .sum()
}

/// Classify one new PMS entry exactly as the retained entry phase does,
/// in branch order. Funding-sum and missing-night-candidate failures
/// carry the retained PMS conflict codes/messages; identity bounds are
/// checked separately by [`validate_pms_entry_money`] before execution,
/// mirroring the per-call validation inside each producer.
pub fn plan_pms_entry_money(
    input: &PmsEntryMoneyInput,
) -> Result<Vec<PmsEntryMoneyOperation>, BusinessError> {
    if input.total_units < 0 {
        if !input.funding.is_empty() {
            if funding_sum(input) != -BigInt::from(input.total_units) {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PMS_REFUND_FUNDING_CHANGED",
                    "The refund must retain all of its original payment sources.",
                ));
            }
            return Ok(funding_ops(input, |entry, source| {
                reversal(
                    entry,
                    &format!("funding:{}", source.entry_id),
                    source.amount_units,
                    identity("pms_entry", &source.entry_id, "total"),
                )
            }));
        }
        let amount = input.total_units.checked_neg().unwrap_or(i64::MAX);
        return Ok(vec![reversal(
            input,
            "total",
            amount,
            identity(
                "pms_entry",
                input.original_id.as_deref().unwrap_or_default(),
                "total",
            ),
        )]);
    }

    if let Some(source_id) = input.source_key.strip_prefix("online-payment:") {
        return Ok(vec![carry(
            input,
            "total",
            input.total_units,
            Some(input.provider_payment_offset_units.unwrap_or(0)),
            identity("pms_booking_payment", source_id, "requested"),
        )]);
    }
    if let Some(source_id) = input.source_key.strip_prefix("counter-payment:") {
        return Ok(vec![carry(
            input,
            "total",
            input.total_units,
            Some(input.provider_payment_offset_units.unwrap_or(0)),
            identity("pms_stripe_payment", source_id, "requested"),
        )]);
    }
    if input.kind == "transfer" && input.original_id.is_some() {
        return Ok(vec![carry(
            input,
            "total",
            input.total_units,
            None,
            identity(
                "pms_entry",
                input
                    .transfer_original_source_id
                    .as_deref()
                    .unwrap_or_default(),
                "total",
            ),
        )]);
    }
    if input.source_key.starts_with("night:") {
        let Some(candidate) = &input.night_candidate_source_id else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_PRICE_SNAPSHOT_REQUIRED",
                "The room charge must retain its reviewed booking price.",
            ));
        };
        let date: String = input
            .source_key
            .chars()
            .rev()
            .take(10)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Ok(vec![carry(
            input,
            "total",
            input.total_units,
            None,
            identity("pms_stay_price", candidate, &date),
        )]);
    }
    if !input.funding.is_empty() {
        if funding_sum(input) != BigInt::from(input.total_units) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PMS_ALLOCATION_FUNDING_CHANGED",
                "The allocation must retain its original payment sources.",
            ));
        }
        return Ok(funding_ops(input, |entry, source| {
            carry(
                entry,
                &format!("funding:{}", source.entry_id),
                source.amount_units,
                None,
                identity("pms_entry", &source.entry_id, "total"),
            )
        }));
    }
    let (source_type, source_id, amount_kind, transaction_date, amount_units) =
        base(input, "total", input.total_units);
    Ok(vec![PmsEntryMoneyOperation::Plain(MoneySnapshotInput {
        source_type,
        source_id,
        amount_kind,
        transaction_date,
        currency: input.currency.clone(),
        currency_scale: input.currency_scale,
        amount_units,
    })])
}

fn validate_identity(
    typed: &str,
    id: &str,
    kind: &str,
    transaction_date: &str,
    amount_units: i64,
) -> Result<(), BusinessError> {
    // The retained identity schema bounds plus the native safe-integer
    // amount bound, checked through the one shared validator.
    validate_money_snapshot_input(&MoneySnapshotInput {
        source_type: typed.into(),
        source_id: id.into(),
        amount_kind: kind.into(),
        transaction_date: transaction_date.into(),
        currency: "USD".into(),
        currency_scale: None,
        amount_units,
    })
}

/// Validate one entry's legs before its first write, in leg order: every
/// new-row and original identity satisfies the retained bounds, offsets
/// are non-negative, and no immutable target key repeats inside the entry
/// (the retained inserts would fail on the duplicate key, so the port
/// denies it up front with the producer's conflict). Cross-entry repeats
/// are denied by the adapter's absent-source witness at execution, as a
/// plain replay is.
pub fn validate_pms_entry_money(
    operations: &[PmsEntryMoneyOperation],
) -> Result<(), BusinessError> {
    let mut seen: HashSet<(&str, &str, &str)> = HashSet::new();
    for operation in operations {
        match operation {
            PmsEntryMoneyOperation::Plain(input) => validate_money_snapshot_input(input)?,
            PmsEntryMoneyOperation::Carry(input) => {
                validate_identity(
                    &input.source_type,
                    &input.source_id,
                    &input.amount_kind,
                    &input.transaction_date,
                    input.amount_units,
                )?;
                validate_identity(
                    &input.original.source_type,
                    &input.original.source_id,
                    &input.original.amount_kind,
                    &input.transaction_date,
                    0,
                )?;
                if input
                    .allocation_offset_units
                    .is_some_and(|offset| offset < 0)
                {
                    return Err(BusinessError::invalid(
                        "MONEY_SNAPSHOT_INVALID",
                        "Provide valid Money snapshot facts.",
                    ));
                }
            }
            PmsEntryMoneyOperation::Reversal(input) => {
                validate_identity(
                    &input.source_type,
                    &input.source_id,
                    &input.amount_kind,
                    &input.transaction_date,
                    input.amount_units,
                )?;
                validate_identity(
                    &input.original.source_type,
                    &input.original.source_id,
                    &input.original.amount_kind,
                    &input.transaction_date,
                    0,
                )?;
            }
        }
        let (source_type, source_id, amount_kind) = operation.target();
        if !seen.insert((source_type, source_id, amount_kind)) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MONEY_SNAPSHOT_CHANGED",
                "The Money source changed.",
            ));
        }
    }
    Ok(())
}

/// The original evidence a carry reads (`finance_rd_money_carry_source`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCarrySource {
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
    pub original_source_type: Option<String>,
}

/// The retained carry computation over the original evidence: currency,
/// scale and quote are the original's, USD is the proportional share
/// (cumulative rounding across an allocation offset), captured at the
/// caller's clock by the adapter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCarryPlan {
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
    pub allocation_offset_units: Option<String>,
}

fn units(text: &str) -> Option<BigInt> {
    BigInt::parse_bytes(text.as_bytes(), 10)
}

fn carry_source_invalid() -> BusinessError {
    BusinessError::invalid(
        "MONEY_CARRY_SOURCE_INVALID",
        "Choose a positive immutable monetary source in this Company for the handoff.",
    )
}

/// Plan a carry exactly as the retained `snapshotMoneyCarry`: the source
/// must exist, be positive, not itself be a reversal and cover the amount;
/// an allocation offset must stay inside the source. The first failure
/// wins, in that order.
pub fn plan_money_carry(
    source: Option<&MoneyCarrySource>,
    amount_units: i64,
    allocation_offset_units: Option<i64>,
) -> Result<MoneyCarryPlan, BusinessError> {
    let Some(source) = source else {
        return Err(carry_source_invalid());
    };
    let (Some(source_amount), Some(source_usd)) =
        (units(&source.amount_units), units(&source.usd_units))
    else {
        return Err(carry_source_invalid());
    };
    let amount = BigInt::from(amount_units);
    if source_amount <= BigInt::from(0)
        || source.original_source_type.is_some()
        || amount < BigInt::from(0)
        || amount > source_amount
    {
        return Err(carry_source_invalid());
    }
    let offset = allocation_offset_units.map(BigInt::from);
    if let Some(offset) = &offset {
        if offset + &amount > source_amount {
            return Err(BusinessError::invalid(
                "MONEY_CARRY_ALLOCATION_EXCEEDS_SOURCE",
                "The handoff allocation exceeds its original monetary source.",
            ));
        }
    }
    let half = &source_amount / BigInt::from(2);
    let rounded = |value: &BigInt| (source_usd.clone() * value + &half) / &source_amount;
    let usd = match &offset {
        None => rounded(&amount),
        Some(offset) => rounded(&(offset + &amount)) - rounded(offset),
    };
    Ok(MoneyCarryPlan {
        currency: source.currency.clone(),
        currency_scale: source.currency_scale,
        amount_units: amount.to_string(),
        usd_units: usd.to_string(),
        rate_id: source.rate_id.clone(),
        used_latest_fallback: source.used_latest_fallback,
        allocation_offset_units: offset.map(|value| value.to_string()),
    })
}

/// The original evidence a reversal reads
/// (`finance_rd_money_reversal_source`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyReversalSource {
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
}

/// The retained reversal computation: the original's currency/scale/quote,
/// the negated amount, and a zero USD placeholder the database trigger
/// replaces with the cumulative allocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyReversalPlan {
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
}

/// Plan a reversal exactly as the retained `snapshotMoneyReversal`: a
/// positive amount first, then the original must exist in this Company
/// and cover it.
pub fn plan_money_reversal(
    source: Option<&MoneyReversalSource>,
    amount_units: i64,
) -> Result<MoneyReversalPlan, BusinessError> {
    if amount_units <= 0 || amount_units > MAX_SAFE {
        return Err(BusinessError::invalid(
            "INVALID_REVERSAL_AMOUNT",
            "A reversal must have a positive amount in original minor units.",
        ));
    }
    let Some(source) = source else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
            "The original money evidence is unavailable in this Company.",
        ));
    };
    let exceeds = || {
        BusinessError::invalid(
            "INVALID_REVERSAL_AMOUNT",
            "The reversal exceeds the positive original money evidence.",
        )
    };
    let (Some(original_units), Some(original_usd)) =
        (units(&source.amount_units), units(&source.usd_units))
    else {
        return Err(exceeds());
    };
    let amount = BigInt::from(amount_units);
    if original_units <= BigInt::from(0)
        || original_usd < BigInt::from(0)
        || amount > original_units
    {
        return Err(exceeds());
    }
    Ok(MoneyReversalPlan {
        currency: source.currency.clone(),
        currency_scale: source.currency_scale,
        amount_units: (-amount).to_string(),
        usd_units: "0".into(),
        rate_id: source.rate_id.clone(),
        used_latest_fallback: source.used_latest_fallback,
    })
}

/// Finance entry-phase repository: classify and execute every new PMS
/// entry on the caller's unit, in input order, returning the retained
/// evidence per executed leg in the same order. The first failure aborts
/// the call; the caller's transaction rolls every leg back, so no partial
/// entry phase can commit — the retained atomicity. An empty entry list
/// captures nothing.
pub trait FinancePmsEntryMoneyRepository: Send {
    type Error: From<BusinessError> + Send;

    fn capture_entry_money<'a>(
        &'a mut self,
        company: &'a CompanyId,
        inputs: &'a [PmsEntryMoneyInput],
    ) -> FinancePmsEntryMoneyFuture<'a, Vec<MoneySnapshotEvidence>, Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(total_units: i64) -> PmsEntryMoneyInput {
        PmsEntryMoneyInput {
            entry_id: "entry-1".into(),
            transaction_date: "2026-07-15".into(),
            total_units,
            source_key: "manual".into(),
            kind: "room".into(),
            original_id: None,
            funding: vec![],
            provider_payment_offset_units: None,
            transfer_original_source_id: None,
            night_candidate_source_id: None,
            currency: "THB".into(),
            currency_scale: Some(2),
        }
    }

    fn carry_source() -> MoneyCarrySource {
        MoneyCarrySource {
            currency: "THB".into(),
            currency_scale: 2,
            amount_units: "80000".into(),
            usd_units: "2000".into(),
            rate_id: Some("rate-1".into()),
            used_latest_fallback: false,
            original_source_type: None,
        }
    }

    #[test]
    fn classifier_keeps_the_retained_branch_order() {
        // Negative wins over every other branch, even a provider key.
        let mut refund = entry(-5_000);
        refund.source_key = "online-payment:booking-1".into();
        refund.original_id = Some("entry-orig".into());
        let operations = plan_pms_entry_money(&refund).unwrap();
        assert!(matches!(operations[0], PmsEntryMoneyOperation::Reversal(_)));
        // Provider carry beats transfer and night; transfer beats night.
        let mut online = entry(5_000);
        online.source_key = "online-payment:booking-1".into();
        online.kind = "transfer".into();
        online.original_id = Some("counter".into());
        online.transfer_original_source_id = Some("entry-counter-orig".into());
        match &plan_pms_entry_money(&online).unwrap()[0] {
            PmsEntryMoneyOperation::Carry(input) => {
                assert_eq!(input.original.source_type, "pms_booking_payment");
                assert_eq!(input.original.source_id, "booking-1");
                assert_eq!(input.allocation_offset_units, Some(0));
            }
            _ => panic!("online-payment must carry"),
        }
        let mut transfer = entry(5_000);
        transfer.source_key = "night:stay-1:2026-07-15".into();
        transfer.kind = "transfer".into();
        transfer.original_id = Some("counter".into());
        transfer.transfer_original_source_id = Some("entry-counter-orig".into());
        match &plan_pms_entry_money(&transfer).unwrap()[0] {
            PmsEntryMoneyOperation::Carry(input) => {
                assert_eq!(input.original.source_id, "entry-counter-orig");
                assert_eq!(input.allocation_offset_units, None);
            }
            _ => panic!("transfer must carry before night"),
        }
    }

    #[test]
    fn carry_plan_uses_cumulative_rounding_over_the_offset() {
        let source = carry_source();
        let plain = plan_money_carry(Some(&source), 40_000, None).unwrap();
        assert_eq!(plain.usd_units, "1000");
        assert_eq!(plain.allocation_offset_units, None);
        let allocated = plan_money_carry(Some(&source), 40_000, Some(20_000)).unwrap();
        assert_eq!(allocated.usd_units, "1000");
        assert_eq!(allocated.allocation_offset_units.as_deref(), Some("20000"));
        assert_eq!(allocated.currency, "THB");
        // Rounding is conserved across slices of an indivisible source.
        let mut odd = carry_source();
        odd.amount_units = "3".into();
        odd.usd_units = "10".into();
        let first = plan_money_carry(Some(&odd), 1, Some(0)).unwrap();
        let second = plan_money_carry(Some(&odd), 1, Some(1)).unwrap();
        let third = plan_money_carry(Some(&odd), 1, Some(2)).unwrap();
        assert_eq!(first.usd_units, "3");
        assert_eq!(second.usd_units, "4");
        assert_eq!(third.usd_units, "3");
        assert_eq!(
            plan_money_carry(Some(&source), 80_001, None)
                .unwrap_err()
                .code,
            "MONEY_CARRY_SOURCE_INVALID"
        );
        assert_eq!(
            plan_money_carry(Some(&source), 40_000, Some(40_001))
                .unwrap_err()
                .code,
            "MONEY_CARRY_ALLOCATION_EXCEEDS_SOURCE"
        );
        assert_eq!(
            plan_money_carry(None, 1, None).unwrap_err().code,
            "MONEY_CARRY_SOURCE_INVALID"
        );
    }

    #[test]
    fn reversal_plan_negates_the_amount_and_keeps_the_zero_placeholder() {
        let source = MoneyReversalSource {
            currency: "THB".into(),
            currency_scale: 2,
            amount_units: "30000".into(),
            usd_units: "750".into(),
            rate_id: Some("rate-1".into()),
            used_latest_fallback: true,
        };
        let plan = plan_money_reversal(Some(&source), 25_000).unwrap();
        assert_eq!(plan.amount_units, "-25000");
        assert_eq!(plan.usd_units, "0");
        assert_eq!(plan.rate_id.as_deref(), Some("rate-1"));
        assert_eq!(
            plan_money_reversal(Some(&source), 0).unwrap_err().code,
            "INVALID_REVERSAL_AMOUNT"
        );
        assert_eq!(
            plan_money_reversal(Some(&source), 30_001).unwrap_err().code,
            "INVALID_REVERSAL_AMOUNT"
        );
        let missing = plan_money_reversal(None, 1).unwrap_err();
        assert_eq!(missing.code, "MONEY_SOURCE_SNAPSHOT_NOT_FOUND");
        assert_eq!(missing.kind, FailureKind::NotFound);
    }

    #[test]
    fn funding_errors_keep_the_retained_pms_codes() {
        let mut refund = entry(-50_000);
        refund.funding = vec![PmsEntryFunding {
            entry_id: "entry-fund-1".into(),
            amount_units: 30_000,
        }];
        let error = plan_pms_entry_money(&refund).unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_FUNDING_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "The refund must retain all of its original payment sources."
        );
        let mut allocation = entry(50_000);
        allocation.funding = vec![PmsEntryFunding {
            entry_id: "entry-fund-1".into(),
            amount_units: 30_000,
        }];
        let error = plan_pms_entry_money(&allocation).unwrap_err();
        assert_eq!(error.code, "PMS_ALLOCATION_FUNDING_CHANGED");
        let mut night = entry(100_000);
        night.source_key = "night:stay-1:2026-07-15".into();
        let error = plan_pms_entry_money(&night).unwrap_err();
        assert_eq!(error.code, "PMS_PRICE_SNAPSHOT_REQUIRED");
        assert_eq!(
            error.message,
            "The room charge must retain its reviewed booking price."
        );
    }
}
