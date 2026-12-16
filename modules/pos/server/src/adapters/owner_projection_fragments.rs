//! Native-owned POS owner-projection fragments for the cross-owner read tail.
//!
//! The platform `pos_settings` projection lives in this owner's JSON
//! contract, bound into Rust with `include_str!` and read by the
//! TypeScript adapter through the same contract port. No statement token
//! remains in that TypeScript adapter; its consumer still prepares its
//! own composed statement with its own guards and binds. The
//! package-settlement, finance-record, finance-bank-cash and denied
//! fragments were retired in retire.pos.next-read-family-8 (G1-G4, G6):
//! their consumers now run through native owner kinds and the denied
//! shape carries empty sql. The restaurant addon settlement sources were
//! retired in retire.pos.next-read-family-9 and the hotel addon
//! settlement sources in retire.pos.next-read-family-10:
//! `settlement_sources` fails closed for both packages while the
//! restaurant and hotel facts kinds stay live.

/// Native-owned SQL contract for the one remaining POS owner-projection fragment.
pub const OWNER_PROJECTION_FRAGMENTS_JSON: &str = include_str!("owner-projection-fragments.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionFragments {
    #[serde(rename = "platformPosSettings")]
    platform_pos_settings: String,
}

static FRAGMENTS: std::sync::OnceLock<OwnerProjectionFragments> = std::sync::OnceLock::new();

fn fragments() -> &'static OwnerProjectionFragments {
    FRAGMENTS.get_or_init(|| {
        serde_json::from_str(OWNER_PROJECTION_FRAGMENTS_JSON)
            .expect("pos owner projection fragments SQL contract must be valid JSON")
    })
}

/// Frozen platform `pos_settings` currency projection.
pub fn platform_pos_settings() -> &'static str {
    &fragments().platform_pos_settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literals() {
        // Fam8 (retire.pos.next-read-family-8): the package-settlement,
        // finance-record, finance-bank-cash and denied entries retired
        // with their consumers (G1-G4, G6); the platform settings entry
        // remains until its async owner-kind cutover (G5) is stamped.
        // Fam10 (retire.pos.next-read-family-10): the seven hotel addon
        // settlement entries retired with their last TS branch; hotel
        // facts still run through their native obligation kinds.
        let sql = platform_pos_settings();
        assert_eq!(
            sha(sql),
            "5ec8c0b4562d7ee7f54da50308003c38edd421bf4f59fc999ce0548ea4994fab"
        );
        assert_eq!(sql.len(), 48);
        assert!(!sql.contains("INSERT INTO"));
        assert!(!sql.contains("DELETE FROM"));
        assert!(!sql.contains("FOR UPDATE"));
        assert!(!sql.contains("FOR SHARE"));
        assert!(!sql.contains("LOCK TABLE"));
        assert!(!sql.contains(';'));
    }

    #[test]
    fn typescript_adapters_carry_no_statement_token() {
        for (file, content) in [(
            "platform-owner-projection-sources.ts",
            include_str!("platform-owner-projection-sources.ts"),
        )] {
            assert!(
                !content.contains("SELECT "),
                "{file} must carry no statement token"
            );
            assert!(
                content.contains("owner-projection-fragments.json"),
                "{file} must read the contract"
            );
        }
        for (file, content) in [
            (
                "package-obligations.ts",
                include_str!("package-obligations.ts"),
            ),
            (
                "records-source-facts.ts",
                include_str!("records-source-facts.ts"),
            ),
            (
                "finance-record-sources.ts",
                include_str!("finance-record-sources.ts"),
            ),
            (
                "addon-package-obligations.ts",
                include_str!("addon-package-obligations.ts"),
            ),
        ] {
            assert!(
                !content.contains("SELECT "),
                "{file} must carry no statement token"
            );
            assert!(
                !content.contains("owner-projection-fragments.json"),
                "{file} must not read the contract"
            );
        }
    }

    #[test]
    fn addon_settlement_sources_fail_closed_for_both_packages() {
        use crate::adapters::obligation_reads;
        // Fam9 retired the restaurant settlement text and fam10 the hotel
        // settlement text: no production caller embeds either projection,
        // while both facts kinds stay live in the registry.
        assert!(obligation_reads::settlement_sources("pos").is_none());
        assert!(obligation_reads::settlement_sources(obligation_reads::POS_RESTAURANT).is_none());
        assert!(obligation_reads::settlement_sources(obligation_reads::POS_HOTEL_CHARGE).is_none());
        assert!(obligation_reads::sql(obligation_reads::ADDON_RESTAURANT).is_some());
        assert!(obligation_reads::sql(obligation_reads::ADDON_HOTEL).is_some());
    }

    #[test]
    fn native_port_reexports_the_frozen_fragments() {
        let port = include_str!("../public/owner_projection_fragments.rs");
        assert!(port.contains("pub use crate::adapters::owner_projection_fragments::"));
        assert!(port.contains("platform_pos_settings"), "port must re-export platform_pos_settings");
        for name in [
            "addon_hotel_sales_source",
            "addon_hotel_payments_source",
            "addon_hotel_fulfillments_source",
            "addon_hotel_reservations_source",
            "addon_hotel_stock_moves_source",
            "addon_hotel_required_postings_source",
            "addon_hotel_postings_source",
        ] {
            assert!(!port.contains(name), "port must not re-export retired {name}");
        }
    }
}
