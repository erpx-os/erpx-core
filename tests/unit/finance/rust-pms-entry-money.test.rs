//! Unit coverage for the Finance PMS entry money port over its public
//! surface: the retained branch order (refund, provider carry, transfer,
//! night, funding, plain), funding/price error codes, carry kinds with
//! allocation offsets, duplicate-key denial and the empty phase.
use erpx_finance_server::public::pms_entry_money::{
    MoneyCarrySource, MoneyReversalSource, PmsEntryFunding, PmsEntryMoneyInput,
    PmsEntryMoneyOperation, plan_money_carry, plan_money_reversal, plan_pms_entry_money,
    validate_pms_entry_money,
};
use erpx_platform_shared_server::public::FailureKind;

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

fn funding(entry_id: &str, amount_units: i64) -> PmsEntryFunding {
    PmsEntryFunding {
        entry_id: entry_id.into(),
        amount_units,
    }
}

#[test]
fn plain_single_snapshot_is_the_fallback_leg() {
    let operations = plan_pms_entry_money(&entry(100_000)).unwrap();
    assert_eq!(operations.len(), 1);
    match &operations[0] {
        PmsEntryMoneyOperation::Plain(input) => {
            assert_eq!(input.source_type, "pms_entry");
            assert_eq!(input.source_id, "entry-1");
            assert_eq!(input.amount_kind, "total");
            assert_eq!(input.amount_units, 100_000);
            assert_eq!(input.currency, "THB");
        }
        _ => panic!("expected the plain snapshot leg"),
    }
    assert!(validate_pms_entry_money(&operations).is_ok());
}

#[test]
fn provider_carry_kinds_keep_their_source_and_offset() {
    // online-payment: booking payment `requested`, offset defaults to 0.
    let mut online = entry(40_000);
    online.source_key = "online-payment:booking-1".into();
    match &plan_pms_entry_money(&online).unwrap()[0] {
        PmsEntryMoneyOperation::Carry(input) => {
            assert_eq!(input.original.source_type, "pms_booking_payment");
            assert_eq!(input.original.source_id, "booking-1");
            assert_eq!(input.original.amount_kind, "requested");
            assert_eq!(input.allocation_offset_units, Some(0));
        }
        _ => panic!("expected an online carry"),
    }
    // counter-payment: stripe payment `requested`, caller offset kept.
    let mut counter = entry(40_000);
    counter.source_key = "counter-payment:pi_1".into();
    counter.provider_payment_offset_units = Some(20_000);
    match &plan_pms_entry_money(&counter).unwrap()[0] {
        PmsEntryMoneyOperation::Carry(input) => {
            assert_eq!(input.original.source_type, "pms_stripe_payment");
            assert_eq!(input.original.source_id, "pi_1");
            assert_eq!(input.allocation_offset_units, Some(20_000));
        }
        _ => panic!("expected a counter carry"),
    }
}

#[test]
fn transfer_and_night_carries_use_the_caller_resolved_sources() {
    let mut transfer = entry(50_000);
    transfer.kind = "transfer".into();
    transfer.original_id = Some("counter-entry".into());
    transfer.transfer_original_source_id = Some("entry-counter-orig".into());
    match &plan_pms_entry_money(&transfer).unwrap()[0] {
        PmsEntryMoneyOperation::Carry(input) => {
            assert_eq!(input.original.source_type, "pms_entry");
            assert_eq!(input.original.source_id, "entry-counter-orig");
            assert_eq!(input.allocation_offset_units, None);
        }
        _ => panic!("expected a transfer carry"),
    }
    // A transfer without an original id falls through to the plain leg.
    let mut bare = entry(50_000);
    bare.kind = "transfer".into();
    assert!(matches!(
        plan_pms_entry_money(&bare).unwrap()[0],
        PmsEntryMoneyOperation::Plain(_)
    ));

    let mut night = entry(100_000);
    night.source_key = "night:stay-1:2026-07-15".into();
    night.night_candidate_source_id = Some("stay-1:2".into());
    match &plan_pms_entry_money(&night).unwrap()[0] {
        PmsEntryMoneyOperation::Carry(input) => {
            assert_eq!(input.original.source_type, "pms_stay_price");
            assert_eq!(input.original.source_id, "stay-1:2");
            assert_eq!(input.original.amount_kind, "2026-07-15");
        }
        _ => panic!("expected a night carry"),
    }
}

#[test]
fn night_without_a_candidate_keeps_the_price_snapshot_error() {
    let mut night = entry(100_000);
    night.source_key = "night:stay-1:2026-07-15".into();
    let error = plan_pms_entry_money(&night).unwrap_err();
    assert_eq!(error.code, "PMS_PRICE_SNAPSHOT_REQUIRED");
    assert_eq!(error.kind, FailureKind::Conflict);
    assert_eq!(
        error.message,
        "The room charge must retain its reviewed booking price."
    );
}

#[test]
fn refund_and_allocation_funding_expand_in_source_order() {
    // Negative with balanced funding: one reversal leg per source.
    let mut refund = entry(-50_000);
    refund.funding = vec![
        funding("entry-fund-1", 30_000),
        funding("entry-fund-2", 20_000),
    ];
    let operations = plan_pms_entry_money(&refund).unwrap();
    assert_eq!(operations.len(), 2);
    for (operation, (entry_id, amount)) in operations
        .iter()
        .zip([("entry-fund-1", 30_000), ("entry-fund-2", 20_000)])
    {
        match operation {
            PmsEntryMoneyOperation::Reversal(input) => {
                assert_eq!(input.amount_kind, format!("funding:{entry_id}"));
                assert_eq!(input.amount_units, amount);
                assert_eq!(input.original.source_id, entry_id);
            }
            _ => panic!("expected refund reversal legs"),
        }
    }
    // Negative without funding: a single reversal of -total.
    let mut single = entry(-25_000);
    single.original_id = Some("entry-orig".into());
    match &plan_pms_entry_money(&single).unwrap()[0] {
        PmsEntryMoneyOperation::Reversal(input) => {
            assert_eq!(input.amount_kind, "total");
            assert_eq!(input.amount_units, 25_000);
            assert_eq!(input.original.source_id, "entry-orig");
        }
        _ => panic!("expected the single reversal leg"),
    }
    // Positive with funding: one carry leg per source.
    let mut allocation = entry(50_000);
    allocation.funding = vec![
        funding("entry-fund-1", 30_000),
        funding("entry-fund-2", 20_000),
    ];
    let operations = plan_pms_entry_money(&allocation).unwrap();
    assert!(
        operations
            .iter()
            .all(|operation| matches!(operation, PmsEntryMoneyOperation::Carry(_)))
    );
}

#[test]
fn funding_mismatches_keep_the_retained_pms_codes() {
    let mut refund = entry(-50_000);
    refund.funding = vec![funding("entry-fund-1", 30_000)];
    let error = plan_pms_entry_money(&refund).unwrap_err();
    assert_eq!(error.code, "PMS_REFUND_FUNDING_CHANGED");
    assert_eq!(
        error.message,
        "The refund must retain all of its original payment sources."
    );
    let mut allocation = entry(50_000);
    allocation.funding = vec![funding("entry-fund-1", 30_000)];
    let error = plan_pms_entry_money(&allocation).unwrap_err();
    assert_eq!(error.code, "PMS_ALLOCATION_FUNDING_CHANGED");
    assert_eq!(
        error.message,
        "The allocation must retain its original payment sources."
    );
}

#[test]
fn duplicate_leg_keys_are_denied_before_any_write() {
    // The same funding source twice plans two legs with one target key.
    let mut allocation = entry(50_000);
    allocation.funding = vec![
        funding("entry-fund-1", 25_000),
        funding("entry-fund-1", 25_000),
    ];
    let operations = plan_pms_entry_money(&allocation).unwrap();
    let error = validate_pms_entry_money(&operations).unwrap_err();
    assert_eq!(error.code, "MONEY_SNAPSHOT_CHANGED");
    assert_eq!(error.kind, FailureKind::Conflict);
}

#[test]
fn carry_and_reversal_plans_keep_the_producer_errors() {
    let source = MoneyCarrySource {
        currency: "THB".into(),
        currency_scale: 2,
        amount_units: "80000".into(),
        usd_units: "2000".into(),
        rate_id: Some("rate-1".into()),
        used_latest_fallback: false,
        original_source_type: None,
    };
    // A reversal-shaped source cannot be carried.
    let mut reversed = source.clone();
    reversed.original_source_type = Some("pms_entry".into());
    assert_eq!(
        plan_money_carry(Some(&reversed), 1, None).unwrap_err().code,
        "MONEY_CARRY_SOURCE_INVALID"
    );
    assert_eq!(
        plan_money_carry(Some(&source), -1, None).unwrap_err().code,
        "MONEY_CARRY_SOURCE_INVALID"
    );
    let reversal = MoneyReversalSource {
        currency: "THB".into(),
        currency_scale: 2,
        amount_units: "30000".into(),
        usd_units: "750".into(),
        rate_id: Some("rate-1".into()),
        used_latest_fallback: false,
    };
    assert_eq!(
        plan_money_reversal(Some(&reversal), 30_001)
            .unwrap_err()
            .message,
        "The reversal exceeds the positive original money evidence."
    );
}

#[test]
fn empty_phase_validates_and_plans_nothing() {
    assert!(validate_pms_entry_money(&[]).is_ok());
    assert!(plan_money_carry(None, 0, None).is_err());
}
