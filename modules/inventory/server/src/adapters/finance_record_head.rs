//! Native-owned static Inventory finance-record journal heads.
//!
//! The TypeScript `inventoryFinanceRecordSources` journal templates and
//! `supplyInventoryTerminalReceipts` were the canonical posted-count,
//! transit-loss, quality-count and landed-cost journal source strings.
//! Every template splices a read-tail helper or a runtime row set, so
//! only the fixed segments between splices moved: their exact bytes now
//! live in this owner's JSON contract, bound into Rust with
//! `include_str!` and read by the TypeScript adapters through their
//! native contract import. No statement token remains in TypeScript;
//! the adapters keep every helper call and splice order and assemble
//! the same rendered strings for their existing callers.

/// Native-owned SQL contract for the static Inventory finance-record heads.
pub const FINANCE_RECORD_HEAD_SOURCES_JSON: &str = include_str!("finance-record-head-sources.json");

#[derive(serde::Deserialize)]
struct FinanceRecordSources {
    #[serde(rename = "initialPhysicalCountJournalTail")]
    initial_physical_count_journal_tail: Vec<String>,
    #[serde(rename = "countJournal")]
    count_journal: Vec<String>,
    #[serde(rename = "transitLossJournal")]
    transit_loss_journal: Vec<String>,
    #[serde(rename = "salesQualityCountJournal")]
    sales_quality_count_journal: Vec<String>,
    #[serde(rename = "landedCostJournal")]
    landed_cost_journal: Vec<String>,
    #[serde(rename = "supplyInventoryTerminalReceipts")]
    supply_inventory_terminal_receipts: Vec<String>,
}

static SOURCES: std::sync::OnceLock<FinanceRecordSources> = std::sync::OnceLock::new();

fn sources() -> &'static FinanceRecordSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(FINANCE_RECORD_HEAD_SOURCES_JSON)
            .expect("inventory finance-record head SQL contract must be valid JSON")
    })
}

/// Fixed segments of the shared initial-physical-count journal tail,
/// in splice order around the two account-line proofs and the terminal
/// receipt match.
pub fn initial_physical_count_journal_tail_segments() -> &'static [String] {
    &sources().initial_physical_count_journal_tail
}

/// Fixed segments of the posted count journal, around the marked-rows
/// splice.
pub fn count_journal_segments() -> &'static [String] {
    &sources().count_journal
}

/// Fixed segments of the transit loss journal, around the two journal
/// line sums.
pub fn transit_loss_journal_segments() -> &'static [String] {
    &sources().transit_loss_journal
}

/// Fixed segments of the sales quality count journal, around the
/// runtime disposal rows.
pub fn sales_quality_count_journal_segments() -> &'static [String] {
    &sources().sales_quality_count_journal
}

/// Fixed segments of the landed cost journal, around the clock CTE,
/// purchase source rows, capability predicate and journal line sums.
pub fn landed_cost_journal_segments() -> &'static [String] {
    &sources().landed_cost_journal
}

/// Fixed segments of the supply terminal receipts string, around the
/// record attachment version steps.
pub fn supply_inventory_terminal_receipts_segments() -> &'static [String] {
    &sources().supply_inventory_terminal_receipts
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn segments(name: &str) -> &'static [String] {
        match name {
            "initialPhysicalCountJournalTail" => initial_physical_count_journal_tail_segments(),
            "countJournal" => count_journal_segments(),
            "transitLossJournal" => transit_loss_journal_segments(),
            "salesQualityCountJournal" => sales_quality_count_journal_segments(),
            "landedCostJournal" => landed_cost_journal_segments(),
            "supplyInventoryTerminalReceipts" => supply_inventory_terminal_receipts_segments(),
            other => panic!("unknown finance-record template {other}"),
        }
    }

    const TS_FINANCE: &str = include_str!("finance-record-sources.ts");
    const TS_SUPPLY: &str = include_str!("supply-terminal-receipts.ts");

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literals() {
        for (name, index, expected, hash, len) in [
            // initialPhysicalCountJournalTail (4 segments)
            (
                "initialPhysicalCountJournalTail",
                0,
                "\n WHERE c.net_value_minor>0 AND c.net_value_minor=(SELECT sum(line.counted_value_minor-line.snapshot_value_minor) FROM inventory_count_lines line WHERE line.count_id=c.id)\n AND (SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=j.id)=2\n AND ",
                "b10b3bbf003602ce1f5312422f1849e457f6c6760151c37a4cf3edd898d044cd",
                261,
            ),
            (
                "initialPhysicalCountJournalTail",
                1,
                "\n AND ",
                "79875736a266f6de98e0d0c087d1e63d56402d7eec959529d0c3fa6e4ce22b4b",
                6,
            ),
            (
                "initialPhysicalCountJournalTail",
                2,
                "\n AND ",
                "79875736a266f6de98e0d0c087d1e63d56402d7eec959529d0c3fa6e4ce22b4b",
                6,
            ),
            (
                "initialPhysicalCountJournalTail",
                3,
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                0,
            ),
            // countJournal (2 segments)
            (
                "countJournal",
                0,
                "SELECT c.company_id,c.journal_id id FROM inventory_counts c JOIN finance_journals j ON j.id=c.journal_id AND j.company_id=c.company_id AND j.source_type='stock_count' AND j.source_id=c.id AND j.status='posted' WHERE c.status='posted' AND NOT EXISTS(",
                "872c4ad6cd0c693d42f457bfc385a4b46089d0fb6812cbc24466c392f4bcf9e1",
                249,
            ),
            (
                "countJournal",
                1,
                " marker WHERE marker.id=c.id)",
                "4020492d90d2ef22754413621ef34c7b8253b50d749d9a018f122d5eff53fdd0",
                29,
            ),
            // transitLossJournal (3 segments)
            (
                "transitLossJournal",
                0,
                "SELECT d.company_id,e.journal_id id FROM inventory_transit_events e\n JOIN inventory_transit_events p ON p.id=e.proposal_id AND p.transit_id=e.transit_id AND p.line_id=e.line_id AND p.kind='loss_requested' AND p.quantity_milli=e.quantity_milli\n JOIN inventory_transit_lines l ON l.id=e.line_id AND l.transit_id=e.transit_id\n JOIN inventory_transit d ON d.id=e.transit_id\n JOIN inventory_transfers t ON t.id=d.transfer_id AND t.company_id=d.company_id AND t.source_warehouse_id=d.source_warehouse_id AND t.target_warehouse_id=d.target_warehouse_id AND t.source_branch_id=d.source_branch_id AND t.target_branch_id=d.target_branch_id AND t.delivery_mode='transit' AND t.status='posted'\n JOIN finance_journals j ON j.id=e.journal_id AND j.company_id=d.company_id AND j.chart_id=d.chart_id AND j.currency=d.currency AND j.source_type='inventory_transit_loss' AND j.source_id=p.id AND j.status='posted'\n WHERE e.kind='loss_approved' AND e.quantity_milli>0 AND e.value_minor>0 AND d.dispatch_date IS NOT NULL AND d.status IN ('in_transit','completed')\n AND ",
                "a1b6d07de646607f064f2a1c8d100c00d45f0a0c9a247f979d612a9548a46759",
                1049,
            ),
            (
                "transitLossJournal",
                1,
                "=e.value_minor AND ",
                "03707c87c6fc03f0c9184030872d2409e955ac951c08edf0e234146eb7dc9a6d",
                19,
            ),
            (
                "transitLossJournal",
                2,
                "=e.value_minor",
                "e7ec9779f7451f028f869ad91ad933d44e8a7bedf10ed7fada198de2ce5e5009",
                14,
            ),
            // salesQualityCountJournal (2 segments)
            (
                "salesQualityCountJournal",
                0,
                "SELECT source.company_id,c.journal_id id FROM (",
                "ba25ba56a1cbf732d6fa617a76b130ad124d5899895d68bf8ad0ed5b4a456aa0",
                47,
            ),
            (
                "salesQualityCountJournal",
                1,
                ") source JOIN inventory_counts c ON c.id=source.id AND c.company_id=source.company_id AND c.status='posted' JOIN finance_journals j ON j.id=c.journal_id AND j.company_id=c.company_id AND j.source_type='stock_count' AND j.source_id=c.id AND j.status='posted' WHERE source.kind='customer-return'",
                "0d3dfd3bc84b8cba6a18fdd354251ac508dee30d19c958fbdbc025373a833819",
                293,
            ),
            // landedCostJournal (6 segments)
            (
                "landedCostJournal",
                0,
                "WITH ",
                "8872ee161f80eeaf5b78ad432e3bdaccc2c3f8f90bec84b4f3e3ca1c1a66fcef",
                5,
            ),
            (
                "landedCostJournal",
                1,
                " SELECT source.company_id,c.journal_id id FROM (",
                "dca416e0962c25f635bdb6b74374e1b9352ff1c79dbd66720dd8f106969edec7",
                48,
            ),
            (
                "landedCostJournal",
                2,
                ") source JOIN inventory_landed_costs c ON c.id=source.id AND c.company_id=source.company_id AND c.status='posted' JOIN finance_journals j ON j.id=c.journal_id AND j.company_id=c.company_id AND j.source_type='landed_cost' AND j.source_id=c.id AND j.status='posted' AND j.currency=c.currency CROSS JOIN landed_finance_clock WHERE ",
                "0d1120f5cf22e061647b6dfb7c4add29137838de20fd8fd5579efe1e8e39f477",
                328,
            ),
            (
                "landedCostJournal",
                3,
                " AND ",
                "f1d7e37e3063ea463ed08d6822e6341adcdabea357d3d0aee752b05a8bf851ac",
                5,
            ),
            (
                "landedCostJournal",
                4,
                "=c.amount_minor AND ",
                "47998081003577a1ba89e536485faa199c800e1af54b25a98b69fdb8a6d5a250",
                20,
            ),
            (
                "landedCostJournal",
                5,
                "=c.amount_minor",
                "cb27c09fda9bdcbe60df93cf40940a79c7e5b7d22ad242efe3f6628bf3eff664",
                15,
            ),
            // supplyInventoryTerminalReceipts (2 segments)
            (
                "supplyInventoryTerminalReceipts",
                0,
                "WITH terminals AS(\n SELECT 'count'::text kind,count.id,count.company_id,count.status,count.version,\n event.reviewed_version+1 terminal_version,command.command_id\n FROM inventory_counts count JOIN inventory_count_decisions event ON event.count_id=count.id\n JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=count.id AND command.actor_id=event.actor_id\n AND command.operation='inventory.count.'||event.action AND command.authority_json::jsonb->>'companyId'=count.company_id\n AND command.result_json::jsonb->>'status'=count.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text\n WHERE count.status IN ('posted','cancelled','rejected') AND event.action=CASE count.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END\n UNION ALL SELECT 'landed-cost',cost.id,cost.company_id,cost.status,cost.version,event.reviewed_version+1,command.command_id\n FROM inventory_landed_costs cost JOIN inventory_landed_cost_events event ON event.landed_cost_id=cost.id\n JOIN command_receipts command ON command.command_id=event.command_id AND command.record_id=cost.id AND command.actor_id=event.actor_id\n AND command.operation='inventory.landed_cost.'||event.action AND command.authority_json::jsonb->>'companyId'=cost.company_id\n AND command.result_json::jsonb->>'status'=cost.status AND command.result_json::jsonb->>'version'=(event.reviewed_version+1)::text\n WHERE cost.status IN ('posted','cancelled','rejected') AND event.action=CASE cost.status WHEN 'posted' THEN 'post' WHEN 'rejected' THEN 'reject' ELSE 'cancel' END\n ) SELECT terminal.* FROM terminals terminal WHERE terminal.terminal_version<=terminal.version AND EXISTS(\n WITH RECURSIVE versions(version) AS(SELECT terminal.terminal_version UNION\n SELECT binding.next_version FROM versions JOIN (",
                "e8b1933c60cd3c586f74d73b226f743cbd73d02e37de4ba468727e1703f95e9f",
                1831,
            ),
            (
                "supplyInventoryTerminalReceipts",
                1,
                ") binding ON binding.previous_version=versions.version\n AND binding.company_id=terminal.company_id AND binding.target_id=terminal.id\n AND (terminal.kind='count' AND binding.target_type IN ('stock_count','inventory_stock_count') OR terminal.kind='landed-cost' AND binding.target_type='landed_cost')\n WHERE binding.next_version<=terminal.version) SELECT 1 FROM versions WHERE version=terminal.version)",
                "93fc1902f90c710f936ed6c054a3313a2149918c85f03f53739039103556a20f",
                399,
            ),
        ] {
            let actual = &segments(name)[index];
            assert_eq!(actual, expected, "{name}[{index}] bytes");
            assert_eq!(sha(actual), hash, "{name}[{index}] sha256");
            assert_eq!(actual.len(), len, "{name}[{index}] length");
            for write in [
                "INSERT INTO",
                "DELETE FROM",
                "UPDATE ",
                "FOR UPDATE",
                "LOCK TABLE",
            ] {
                assert!(!actual.contains(write), "{name}[{index}] write token");
            }
        }
        assert_eq!(segments("initialPhysicalCountJournalTail").len(), 4);
        assert_eq!(segments("countJournal").len(), 2);
        assert_eq!(segments("transitLossJournal").len(), 3);
        assert_eq!(segments("salesQualityCountJournal").len(), 2);
        assert_eq!(segments("landedCostJournal").len(), 6);
        assert_eq!(segments("supplyInventoryTerminalReceipts").len(), 2);
        assert_eq!(
            FINANCE_RECORD_HEAD_SOURCES_JSON.matches("SELECT ").count(),
            12
        );
    }

    #[test]
    fn typescript_helpers_carry_no_statement_token() {
        for ts in [TS_FINANCE, TS_SUPPLY] {
            assert!(!ts.contains("SELECT "));
            assert!(ts.contains("finance-record-head-sources.json"));
            assert!(!ts.contains(".prepare("));
            assert!(!ts.contains(".bind("));
        }
        assert!(TS_FINANCE.contains("export const inventoryFinanceRecordSources"));
        assert!(TS_FINANCE.contains("export async function salesCountJournal"));
        assert!(TS_FINANCE.contains("export async function inventoryFinanceRecordSourcesJournal"));
        assert!(TS_FINANCE.contains("export async function inventoryFinanceSourceReadLocks"));
        assert!(TS_SUPPLY.contains("export const supplyInventoryTerminalReceipts"));
    }
}
