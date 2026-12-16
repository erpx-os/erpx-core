//! Finance-owned PMS money-snapshot capture port for the cutover import.
//!
//! The retained PMS `capturePmsMoneyRecords` collects quote rows from the
//! changed PMS records and hands them to Finance `captureMoneySnapshots`
//! (`snapshotMoneyBatch`): stay-night prices first (`pms_stay_price`, one
//! `<stayId>:<version>` source per changed night), then changed
//! rate/item/credit/refund/shift amounts (`pms_rate` `price`/`extra_adult`/
//! `child_band:<i>`/`calendar:<date>`, `pms_item` `price`, `pms_credit`
//! `limit`, `pms_refund` `requested`, `pms_shift` `opening`/`counted`/
//! `variance`/`movement:<i>`; `<recordId>:<version>` sources), then the
//! caller's additional quotes, in that order. Dedupe against the original
//! snapshot is the PMS consumer's diff (unchanged nights/amounts are never
//! collected); Finance owns the quotes themselves. This port is the batch
//! leg only: the source-sensitive `pms_entry` carry/reversal reads stay
//! with their own ordered ports.
//!
//! Implementations run on the caller's connection inside the caller's
//! serializable unit and mint no authority of their own: the coordinator
//! takes the Finance money fences (`lock_money_snapshot_sources`) on that
//! unit before the first capture, exactly as the POS/Ecommerce composition
//! binds do for the generic producer this port reuses.
use crate::adapters::money_snapshot::{
    MoneySnapshotEvidence, MoneySnapshotInput, validate_money_snapshot_input,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;

pub type FinancePmsMoneyCaptureFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Validate one capture batch before any quote or write, in input order:
/// every row satisfies the retained `snapshotMoney` identity/scale bounds
/// (`validate_money_snapshot_input`, the same check `snapshotMoneyBatch`
/// parses first), and no `(source_type, source_id, amount_kind)` key
/// repeats — the retained batch insert would fail on the duplicate
/// immutable key, so the port denies it up front with the producer's
/// `MONEY_SNAPSHOT_CHANGED` conflict instead of writing a prefix of the
/// batch. An empty batch is valid and captures nothing.
pub fn validate_pms_money_capture(inputs: &[MoneySnapshotInput]) -> Result<(), BusinessError> {
    let mut seen: HashSet<(&str, &str, &str)> = HashSet::new();
    for input in inputs {
        validate_money_snapshot_input(input)?;
        if !seen.insert((
            input.source_type.as_str(),
            input.source_id.as_str(),
            input.amount_kind.as_str(),
        )) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MONEY_SNAPSHOT_CHANGED",
                "The Money source changed.",
            ));
        }
    }
    Ok(())
}

/// Read-only Finance capture repository: quote and persist every input row
/// on the caller's unit, in input order, returning the retained evidence
/// in the same order. The first failure aborts the batch; the caller's
/// transaction rolls every row back, so no partial batch can commit —
/// the retained `captureMoneySnapshots` atomicity.
pub trait FinancePmsMoneyCaptureRepository: Send {
    type Error: From<BusinessError> + Send;

    /// `tx.captureMoneySnapshots(company, quotes)`: one immutable
    /// `money_transaction_snapshots` row per input, quoted at each row's
    /// own transaction date under this Company's scale/FX facts.
    fn capture_money_snapshots<'a>(
        &'a mut self,
        company: &'a CompanyId,
        inputs: &'a [MoneySnapshotInput],
    ) -> FinancePmsMoneyCaptureFuture<'a, Vec<MoneySnapshotEvidence>, Self::Error>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(source_type: &str, source_id: &str, amount_kind: &str) -> MoneySnapshotInput {
        MoneySnapshotInput {
            source_type: source_type.into(),
            source_id: source_id.into(),
            amount_kind: amount_kind.into(),
            transaction_date: "2026-07-15".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
            amount_units: 12_345,
        }
    }

    #[test]
    fn empty_batch_is_valid() {
        assert!(validate_pms_money_capture(&[]).is_ok());
    }

    #[test]
    fn stay_rate_and_entry_quotes_validate_in_collection_order() {
        // The retained collection order: stay prices, then rate bands, then
        // the caller's additional quotes (here a plain entry total).
        let inputs = vec![
            quote("pms_stay_price", "stay-1:2", "2026-07-15"),
            quote("pms_rate", "rate-1:1", "price"),
            quote("pms_rate", "rate-1:1", "child_band:0"),
            quote("pms_rate", "rate-1:1", "calendar:2026-07-15"),
            quote("pms_entry", "entry-1", "total"),
        ];
        assert!(validate_pms_money_capture(&inputs).is_ok());
    }

    #[test]
    fn duplicate_quote_key_is_denied_before_any_write() {
        let mut inputs = vec![quote("pms_rate", "rate-1:1", "price")];
        inputs.push(quote("pms_rate", "rate-1:1", "price"));
        let error = validate_pms_money_capture(&inputs).unwrap_err();
        assert_eq!(error.code, "MONEY_SNAPSHOT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        // Same key with a different payload is still the same immutable
        // source row to the retained batch insert.
        let mut changed = inputs.clone();
        changed[1].amount_units = 1;
        assert_eq!(
            validate_pms_money_capture(&changed).unwrap_err().code,
            "MONEY_SNAPSHOT_CHANGED"
        );
    }

    #[test]
    fn malformed_quote_is_denied_with_the_retained_identity_error() {
        let mut bad = quote("pms_stay_price", "stay-1:2", "2026-07-15");
        bad.currency = "thb".into();
        assert_eq!(
            validate_pms_money_capture(&[bad]).unwrap_err().code,
            "MONEY_SNAPSHOT_INVALID"
        );
        let mut bad = quote("pms_entry", "entry-1", "total");
        bad.amount_units = 9_007_199_254_740_992;
        assert_eq!(
            validate_pms_money_capture(&[bad]).unwrap_err().code,
            "MONEY_SNAPSHOT_INVALID"
        );
    }
}
