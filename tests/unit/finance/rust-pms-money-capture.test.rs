//! Unit coverage for the Finance PMS money-snapshot capture port: the
//! retained batch validation (identity bounds, duplicate immutable keys)
//! over the PMS quote shapes `capturePmsMoneyRecords` collects — stay
//! prices, rate bands and plain entry totals.
use erpx_finance_server::public::money_snapshot::MoneySnapshotInput;
use erpx_finance_server::public::pms_money_capture::validate_pms_money_capture;

fn quote(
    source_type: &str,
    source_id: &str,
    amount_kind: &str,
    amount_units: i64,
) -> MoneySnapshotInput {
    MoneySnapshotInput {
        source_type: source_type.into(),
        source_id: source_id.into(),
        amount_kind: amount_kind.into(),
        transaction_date: "2026-07-15".into(),
        currency: "THB".into(),
        currency_scale: Some(2),
        amount_units,
    }
}

#[test]
fn empty_capture_batch_is_valid() {
    assert!(validate_pms_money_capture(&[]).is_ok());
}

#[test]
fn collected_pms_quotes_validate_in_retained_order() {
    // Stay prices first, then the changed rate amounts, then additional
    // quotes; distinct amount kinds on one source stay distinct rows.
    let inputs = vec![
        quote("pms_stay_price", "stay-1:2", "2026-07-15", 100_000),
        quote("pms_stay_price", "stay-1:2", "2026-07-16", 100_000),
        quote("pms_rate", "rate-1:1", "price", 50_000),
        quote("pms_rate", "rate-1:1", "extra_adult", 10_000),
        quote("pms_rate", "rate-1:1", "child_band:0", 0),
        quote("pms_rate", "rate-1:1", "calendar:2026-07-15", 60_000),
        quote("pms_item", "item-1:1", "price", 5_000),
        quote("pms_credit", "credit-1:1", "limit", 200_000),
        quote("pms_refund", "refund-1:1", "requested", 30_000),
        quote("pms_shift", "shift-1:1", "opening", 1_000),
        quote("pms_entry", "entry-1", "total", 100_000),
    ];
    assert!(validate_pms_money_capture(&inputs).is_ok());
}

#[test]
fn duplicate_quote_key_is_denied_even_with_a_different_amount() {
    let inputs = vec![
        quote("pms_rate", "rate-1:1", "price", 50_000),
        quote("pms_stay_price", "stay-1:2", "2026-07-15", 100_000),
        quote("pms_rate", "rate-1:1", "price", 51_000),
    ];
    let error = validate_pms_money_capture(&inputs).unwrap_err();
    assert_eq!(error.code, "MONEY_SNAPSHOT_CHANGED");
}

#[test]
fn malformed_quotes_are_denied_with_the_retained_identity_error() {
    let mut bad_currency = quote("pms_stay_price", "stay-1:2", "2026-07-15", 100_000);
    bad_currency.currency = "thb".into();
    assert_eq!(
        validate_pms_money_capture(&[bad_currency]).unwrap_err().code,
        "MONEY_SNAPSHOT_INVALID"
    );
    let mut bad_date = quote("pms_entry", "entry-1", "total", 100_000);
    bad_date.transaction_date = "2026-02-30".into();
    assert_eq!(
        validate_pms_money_capture(&[bad_date]).unwrap_err().code,
        "MONEY_SNAPSHOT_INVALID"
    );
    let mut oversized = quote("pms_entry", "entry-1", "total", 100_000);
    oversized.source_id = "x".repeat(201);
    assert_eq!(
        validate_pms_money_capture(&[oversized]).unwrap_err().code,
        "MONEY_SNAPSHOT_INVALID"
    );
    let mut unsafe_amount = quote("pms_entry", "entry-1", "total", 100_000);
    unsafe_amount.amount_units = 9_007_199_254_740_992;
    assert_eq!(
        validate_pms_money_capture(&[unsafe_amount]).unwrap_err().code,
        "MONEY_SNAPSHOT_INVALID"
    );
}
