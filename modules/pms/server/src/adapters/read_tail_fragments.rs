//! Native-owned PMS read-tail fragment heads (r20, r22, r27, r31, r39).
//!
//! The two r20 projections, the r22 recipient head, the r27 purchase-clock
//! head, the two r31 reservation renders and the two r39 journal heads were
//! composed as TypeScript literals. Their exact bytes now live in this
//! owner's JSON contract, bound into Rust with `include_str!` and read by
//! the TypeScript adapters through the same contract file. The r22 and r27
//! heads freeze only the literal segment before the interpolated owner
//! text, so both interpolations stay live. Each consumer still prepares
//! its own composed statement with its own guards and binds.

/// Native-owned SQL contract for the eight PMS read-tail fragments.
pub const READ_TAIL_FRAGMENTS_JSON: &str = include_str!("read-tail-fragments.json");

#[derive(serde::Deserialize)]
struct ReadTailFragments {
    #[serde(rename = "pmsPropertiesProjection")]
    pms_properties_projection: String,
    #[serde(rename = "pmsRecordsProjection")]
    pms_records_projection: String,
    #[serde(rename = "pmsRecipientFromHead")]
    pms_recipient_from_head: String,
    #[serde(rename = "pmsPurchaseClockHead")]
    pms_purchase_clock_head: String,
    #[serde(rename = "crmHotelReservationWithState")]
    crm_hotel_reservation_with_state: String,
    #[serde(rename = "crmHotelReservationWithoutState")]
    crm_hotel_reservation_without_state: String,
    #[serde(rename = "pmsJournalIdentityHead")]
    pms_journal_identity_head: String,
    #[serde(rename = "pmsImportJournalIdentityHead")]
    pms_import_journal_identity_head: String,
}

static FRAGMENTS: std::sync::OnceLock<ReadTailFragments> = std::sync::OnceLock::new();

fn fragments() -> &'static ReadTailFragments {
    FRAGMENTS.get_or_init(|| {
        serde_json::from_str(READ_TAIL_FRAGMENTS_JSON)
            .expect("pms read-tail fragments SQL contract must be valid JSON")
    })
}

/// Frozen r20 `pms_properties` projection.
pub fn pms_properties_projection() -> &'static str {
    &fragments().pms_properties_projection
}

/// Frozen r20 `pms_records` projection.
pub fn pms_records_projection() -> &'static str {
    &fragments().pms_records_projection
}

/// Frozen r22 recipient FROM head, before the interpolated sources text.
pub fn pms_recipient_from_head() -> &'static str {
    &fragments().pms_recipient_from_head
}

/// Frozen r27 purchase-clock CTE head, before the interpolated clock text.
pub fn pms_purchase_clock_head() -> &'static str {
    &fragments().pms_purchase_clock_head
}

/// Frozen r31 reservation source render with the state column.
pub fn crm_hotel_reservation_with_state() -> &'static str {
    &fragments().crm_hotel_reservation_with_state
}

/// Frozen r31 reservation source render without the state column.
pub fn crm_hotel_reservation_without_state() -> &'static str {
    &fragments().crm_hotel_reservation_without_state
}

/// Frozen r39 journal identity head.
pub fn pms_journal_identity_head() -> &'static str {
    &fragments().pms_journal_identity_head
}

/// Frozen r39 import journal identity head.
pub fn pms_import_journal_identity_head() -> &'static str {
    &fragments().pms_import_journal_identity_head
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
        for (sql, hash, len) in [
            (
                pms_properties_projection(),
                "1de43805cc251c7cb067247a96063c0293c2cd0b80a8f8b9a9ed481f79d01d44",
                137,
            ),
            (
                pms_records_projection(),
                "e5a1b766cb3fdc80c36a351c90fcbf3e60732647e84bab6ff66504c2c0ca0b89",
                84,
            ),
            (
                pms_recipient_from_head(),
                "898ddba1b59ab6d3423022e1d4db0a2f16fff2bd9e38c41053fc046c748dafc7",
                52,
            ),
            (
                pms_purchase_clock_head(),
                "1b576f3e8bdd60cf5738cdde6c4b070ca1b1e8773b729d0805d2bf1b4d51d21e",
                44,
            ),
            (
                crm_hotel_reservation_with_state(),
                "961e6fd45064a91fd3cf83ff726023ae25334ceeb8ef6d3797f67555d9d3c840",
                276,
            ),
            (
                crm_hotel_reservation_without_state(),
                "894adb793c531fc10ca443a4ec06361163246f58f2674f24e5d98322e29a222a",
                231,
            ),
            (
                pms_journal_identity_head(),
                "0109be0033492b2007c802a987e263f0d49e00f74ef842db3aa8d9cb934c0121",
                35,
            ),
            (
                pms_import_journal_identity_head(),
                "b7824fb69759a8493689cee4374cc9d3865fdd1aeddcd6b421d540c7e8a8f052",
                36,
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), 1);
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("FOR SHARE"));
            assert!(!sql.contains("LOCK TABLE"));
            assert!(!sql.contains(';'));
        }
    }

    #[test]
    fn contract_carries_exactly_the_eight_keys() {
        let value: serde_json::Value =
            serde_json::from_str(READ_TAIL_FRAGMENTS_JSON).expect("valid JSON");
        let object = value.as_object().expect("contract is an object");
        assert_eq!(object.len(), 8);
        for key in [
            "pmsPropertiesProjection",
            "pmsRecordsProjection",
            "pmsRecipientFromHead",
            "pmsPurchaseClockHead",
            "crmHotelReservationWithState",
            "crmHotelReservationWithoutState",
            "pmsJournalIdentityHead",
            "pmsImportJournalIdentityHead",
        ] {
            assert!(object.contains_key(key), "contract must carry {key}");
        }
        assert!(!object.contains_key("pmsUnknown"));
    }

    #[test]
    fn typescript_adapters_carry_no_statement_token() {
        for (file, content) in [
            ("pms-read-tail-r20-sql.ts", include_str!("pms-read-tail-r20-sql.ts")),
            ("pms-read-tail-r22-sql.ts", include_str!("pms-read-tail-r22-sql.ts")),
            ("pms-read-tail-r27-sql.ts", include_str!("pms-read-tail-r27-sql.ts")),
            ("pms-read-tail-r31-sql.ts", include_str!("pms-read-tail-r31-sql.ts")),
            ("pms-read-tail-r39-sql.ts", include_str!("pms-read-tail-r39-sql.ts")),
        ] {
            assert!(
                !content.contains("SELECT "),
                "{file} must carry no statement token"
            );
            assert!(
                content.contains("read-tail-fragments.json"),
                "{file} must read the contract"
            );
        }
    }

    #[test]
    fn native_port_reexports_the_frozen_fragments() {
        let port = include_str!("../public/read_tail_fragments.rs");
        assert!(port.contains("pub use crate::adapters::read_tail_fragments::"));
        for name in [
            "pms_properties_projection",
            "pms_purchase_clock_head",
            "crm_hotel_reservation_with_state",
            "pms_journal_identity_head",
        ] {
            assert!(port.contains(name), "port must re-export {name}");
        }
    }
}
