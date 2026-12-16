//! PMS simulated-snapshot money-capture planning.
//!
//! [`plan_simulated_money_capture`] is the pure consumer side of the
//! retained import persist (`tx.persist(snapshot, original)`,
//! `application/import.ts:363`, then `capturePmsMoneyRecords`): given
//! the untouched initial snapshot and one [`SimulateOutput`], it plans
//! the changed-record quote batch plus the new-entry classification
//! inputs over `output.records`. The simulation `links` carry no money
//! facts of their own — every record they reference is already in
//! `records` — so they are deliberately not read here.
//!
//! Execution stays composition-side: after the opening entries are
//! stamped, the coordinator takes the Finance money fences
//! (`lock_money_snapshot_sources`) on its serializable unit, reads the
//! night candidates for the new night entries
//! (`PMS_RD_COMMAND_MONEY_SNAPSHOT`), captures `plan.quotes` through
//! Finance, then hands `plan.entries` to the Finance entry producer.
//! This module issues no SQL and mints no authority.
use crate::domain::import_simulate::SimulateOutput;
use crate::domain::money_capture::{
    MoneyCaptureFacts, MoneyCapturePlan, NightMoneyCandidates, PmsMoneyQuote, plan_money_capture,
};
use crate::domain::room_board::PmsRecord;
use erpx_platform_shared_server::public::BusinessError;

/// Plan the money capture for one simulated import snapshot against its
/// initial baseline. `night_candidates` supplies, per new night entry,
/// the already-filtered candidate source ids the composition read on
/// the same unit; entries without a set resolve to no candidate, which
/// the Finance classifier denies with the retained price error.
pub fn plan_simulated_money_capture(
    initial: &[PmsRecord],
    output: &SimulateOutput,
    facts: &MoneyCaptureFacts,
    additional_quotes: &[PmsMoneyQuote],
    night_candidates: &[NightMoneyCandidates],
) -> Result<MoneyCapturePlan, BusinessError> {
    plan_money_capture(
        initial,
        &output.records,
        facts,
        additional_quotes,
        night_candidates,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::import_simulate::ImportLink;
    use crate::domain::pms_import::{PreviewCounts, PreviewReport, PreviewTotals};
    use serde_json::json;

    #[test]
    fn simulated_output_plans_over_records_and_ignores_links() {
        let initial = vec![PmsRecord {
            id: "stay-1".into(),
            kind: "stay".into(),
            version: 1,
            updated_at: 1,
            data: json!({"prices": [{"date": "2026-01-01", "total": 100}]}),
        }];
        let mut simulated = initial.clone();
        simulated.push(PmsRecord {
            id: "entry-1".into(),
            kind: "entry".into(),
            version: 1,
            updated_at: 1,
            data: json!({
                "total": 100, "date": "2026-01-10", "kind": "charge",
                "sourceKey": "night:stay-1:2026-01-01", "stayId": "stay-1",
            }),
        });
        let output = SimulateOutput {
            records: simulated,
            report: PreviewReport {
                errors: vec![],
                counts: PreviewCounts {
                    room_types: 0,
                    rooms: 0,
                    rates: 0,
                    guests: 0,
                    reservations: 1,
                },
                totals: PreviewTotals {
                    due: 100,
                    advance: 0,
                    advance_tax: 0,
                    deposit: 0,
                },
                can_approve: true,
            },
            links: vec![ImportLink {
                source_key: "res-1".into(),
                guest_account_id: "ga-1".into(),
                reservation_id: "reservation-1".into(),
                opening_invoice_id: None,
            }],
        };
        let facts = MoneyCaptureFacts {
            business_date: "2026-01-10".into(),
            currency: "THB".into(),
            currency_scale: Some(2),
        };
        let candidates = vec![NightMoneyCandidates {
            entry_id: "entry-1".into(),
            source_ids: vec!["stay-1:1".into()],
        }];
        let plan =
            plan_simulated_money_capture(&initial, &output, &facts, &[], &candidates).unwrap();
        assert_eq!(
            plan,
            plan_money_capture(&initial, &output.records, &facts, &[], &candidates).unwrap()
        );
        assert_eq!(plan.entries.len(), 1);
        assert_eq!(
            plan.entries[0].night_candidate_source_id.as_deref(),
            Some("stay-1:1")
        );
        assert!(plan.quotes.is_empty());
    }
}
