//! Native-owned PMS read-tail fragment heads (r20, r22, r27, r31, r39,
//! r44, r45, r49, r50, r53).
//!
//! The two r20 projections, the r22 recipient head, the r27 purchase-clock
//! head, the two r31 reservation renders and the two r39 journal heads were
//! composed as TypeScript literals. Their exact bytes now live in this
//! owner's JSON contract, bound into Rust with `include_str!` and read by
//! the TypeScript adapters through the same contract file. The r22 and r27
//! heads freeze only the literal segment before the interpolated owner
//! text, so both interpolations stay live. Fam16 appends the r44 payment
//! union heads and tails, split at the live r58 document identity, the r45
//! join head, split at the live r60 records join, and its CRM guest render,
//! the r49 settlement head, the r50 settled head and the r53 postings
//! projection; the r44 and r45 interpolations stay live for the same
//! reason. Fam18 appends the invoice identity head (before the live r58
//! document identity), the `pms_sources` projection and the three
//! scheduled-feature heads mirrored by `native_read_sql.rs`. Fam17
//! appends the denied source sentinel, the readable-ids head (after the
//! live clock interpolation) and the transfer and correction arms of
//! `pmsSourcesSql`, whose record-property join call stays live. Each
//! consumer still prepares its own composed statement with its own
//! guards and binds.

/// Native-owned SQL contract for the twenty-seven PMS read-tail fragments.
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
    #[serde(rename = "pmsPaymentUnionHeadIdentityAlias")]
    pms_payment_union_head_identity_alias: String,
    #[serde(rename = "pmsPaymentUnionHeadIdentity")]
    pms_payment_union_head_identity: String,
    #[serde(rename = "pmsPaymentUnionHeadSourceImage")]
    pms_payment_union_head_source_image: String,
    #[serde(rename = "pmsPaymentUnionTailIdentity")]
    pms_payment_union_tail_identity: String,
    #[serde(rename = "pmsPaymentUnionTailSourceImage")]
    pms_payment_union_tail_source_image: String,
    #[serde(rename = "pmsRecordPropertyJoinHead")]
    pms_record_property_join_head: String,
    #[serde(rename = "crmGuestJoinSource")]
    crm_guest_join_source: String,
    #[serde(rename = "pmsSettlementSourceKeyHead")]
    pms_settlement_source_key_head: String,
    #[serde(rename = "pmsSettledProjectionHead")]
    pms_settled_projection_head: String,
    #[serde(rename = "pmsPostingsProjection")]
    pms_postings_projection: String,
    #[serde(rename = "pmsInvoiceIdentityHead")]
    pms_invoice_identity_head: String,
    #[serde(rename = "pmsSourcesProjection")]
    pms_sources_projection: String,
    #[serde(rename = "pmsScheduledFeatureExists")]
    pms_scheduled_feature_exists: String,
    #[serde(rename = "pmsScheduledFeatureEngWrap")]
    pms_scheduled_feature_eng_wrap: String,
    #[serde(rename = "pmsScheduledActiveRollout")]
    pms_scheduled_active_rollout: String,
    #[serde(rename = "pmsDeniedSourceSql")]
    pms_denied_source_sql: String,
    #[serde(rename = "pmsSourceIdsHead")]
    pms_source_ids_head: String,
    #[serde(rename = "pmsSourcesTransferArm")]
    pms_sources_transfer_arm: String,
    #[serde(rename = "pmsSourcesCorrectionArm")]
    pms_sources_correction_arm: String,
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

/// Frozen r44 payment union head, identity variant with document id alias.
pub fn pms_payment_union_head_identity_alias() -> &'static str {
    &fragments().pms_payment_union_head_identity_alias
}

/// Frozen r44 payment union head, identity variant without the alias.
pub fn pms_payment_union_head_identity() -> &'static str {
    &fragments().pms_payment_union_head_identity
}

/// Frozen r44 payment union head, source-image variant.
pub fn pms_payment_union_head_source_image() -> &'static str {
    &fragments().pms_payment_union_head_source_image
}

/// Frozen r44 payment union tail, identity variant after the document arm.
pub fn pms_payment_union_tail_identity() -> &'static str {
    &fragments().pms_payment_union_tail_identity
}

/// Frozen r44 payment union tail, source-image variant after the document arm.
pub fn pms_payment_union_tail_source_image() -> &'static str {
    &fragments().pms_payment_union_tail_source_image
}

/// Frozen r45 record property join head, before the interpolated records join.
pub fn pms_record_property_join_head() -> &'static str {
    &fragments().pms_record_property_join_head
}

/// Frozen r45 CRM guest join source render.
pub fn crm_guest_join_source() -> &'static str {
    &fragments().crm_guest_join_source
}

/// Frozen r49 settlement source-key head, before the interpolated key text.
pub fn pms_settlement_source_key_head() -> &'static str {
    &fragments().pms_settlement_source_key_head
}

/// Frozen r50 settled projection head.
pub fn pms_settled_projection_head() -> &'static str {
    &fragments().pms_settled_projection_head
}

/// Frozen r53 postings projection.
pub fn pms_postings_projection() -> &'static str {
    &fragments().pms_postings_projection
}

/// Frozen invoice identity head, before the interpolated r58 document identity.
pub fn pms_invoice_identity_head() -> &'static str {
    &fragments().pms_invoice_identity_head
}

/// Frozen `pms_sources` owner projection.
pub fn pms_sources_projection() -> &'static str {
    &fragments().pms_sources_projection
}

/// Frozen scheduled-feature exists head, mirrored in `native_read_sql.rs`.
pub fn pms_scheduled_feature_exists() -> &'static str {
    &fragments().pms_scheduled_feature_exists
}

/// Frozen scheduled-feature engineering wrap head, mirrored in `native_read_sql.rs`.
pub fn pms_scheduled_feature_eng_wrap() -> &'static str {
    &fragments().pms_scheduled_feature_eng_wrap
}

/// Frozen scheduled active-rollout head, mirrored in `native_read_sql.rs`.
pub fn pms_scheduled_active_rollout() -> &'static str {
    &fragments().pms_scheduled_active_rollout
}

/// Frozen denied source sentinel sql beside the structured denied flag.
pub fn pms_denied_source_sql() -> &'static str {
    &fragments().pms_denied_source_sql
}

/// Frozen readable-ids head, after the live clock interpolation.
pub fn pms_source_ids_head() -> &'static str {
    &fragments().pms_source_ids_head
}

/// Frozen transfer arm of the shared sources union.
pub fn pms_sources_transfer_arm() -> &'static str {
    &fragments().pms_sources_transfer_arm
}

/// Frozen correction arm of the shared sources union.
pub fn pms_sources_correction_arm() -> &'static str {
    &fragments().pms_sources_correction_arm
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
    fn contract_fam16_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, hash, len, selects) in [
            (
                pms_payment_union_head_identity_alias(),
                "e30a64933c70115aefa4e0fb5c31c9342297b20185585b590f5e6e146186b70e",
                36,
                1,
            ),
            (
                pms_payment_union_head_identity(),
                "cd58e5e19eda689421aa008480e5156d4604ca8c89450ace23e5009c3fca9f2b",
                33,
                1,
            ),
            (
                pms_payment_union_head_source_image(),
                "62136c3f2842a0270b2864fc536c2f366c7705a5162f8e77a56c772ed434a768",
                115,
                1,
            ),
            (
                pms_payment_union_tail_identity(),
                "62cc7bf9c32298ff2bb9c357e3982e6071cb4a62144d5585e730195b5191440e",
                264,
                2,
            ),
            (
                pms_payment_union_tail_source_image(),
                "af8f3073a599820095bc6178ea90117b3b2ecab4d16edac49aeae97635f83f3b",
                351,
                2,
            ),
            (
                pms_record_property_join_head(),
                "1b155e692e80c37a647928b0a8ba7a951caf00c37495c469744baa37b3e417b1",
                149,
                1,
            ),
            (
                crm_guest_join_source(),
                "a84830470603d60e1e5bcbfe63c40b9bd2db095661d7bb510f3efe57abf13048",
                163,
                1,
            ),
            (
                pms_settlement_source_key_head(),
                "313cf8690dfd69d374dcb339dc9bfe0ae211dd363d0bfb83e735b98d52fd5942",
                53,
                1,
            ),
            (
                pms_settled_projection_head(),
                "5db767503182f32bec5ea6f4cd01b9243d4f9f252caf66b1bd6518d6e8359cca",
                47,
                1,
            ),
            (
                pms_postings_projection(),
                "1423db312b6135c3f1e8baee11d357947f428b9fc6e23eb904592af7f3145674",
                97,
                1,
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), selects);
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("FOR SHARE"));
            assert!(!sql.contains("LOCK TABLE"));
            assert!(!sql.contains(';'));
        }
        assert!(pms_payment_union_tail_identity().contains("UNION SELECT"));
        assert!(pms_payment_union_tail_source_image().contains("UNION ALL SELECT"));
    }

    #[test]
    fn contract_fam18_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, hash, len, selects) in [
            (
                pms_invoice_identity_head(),
                "e30a64933c70115aefa4e0fb5c31c9342297b20185585b590f5e6e146186b70e",
                36,
                1,
            ),
            (
                pms_sources_projection(),
                "817d698ecde6bd36e54402bad3cf8572397e7cf79327fa87d0a848830503ed83",
                62,
                1,
            ),
            (
                pms_scheduled_feature_exists(),
                "6c181d3e74df3843bafdf05d1daf717335b8adb31b12d00f4f46742473f3c4e1",
                117,
                1,
            ),
            (
                pms_scheduled_feature_eng_wrap(),
                "fc704c87ffbe7a9d9cdde15343fc98b03b1252671613980b4668af6613a168fe",
                99,
                2,
            ),
            (
                pms_scheduled_active_rollout(),
                "84034a3aef27a8eb6e5e7bfd062bc1c31161c92f88b056c6aa3ac081dc1fd2f1",
                192,
                0,
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), selects);
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("FOR SHARE"));
            assert!(!sql.contains("LOCK TABLE"));
            assert!(!sql.contains(';'));
        }
        assert_eq!(
            pms_scheduled_feature_exists(),
            crate::adapters::native_read_sql::PMS_SCHEDULED_FEATURE_EXISTS
        );
        assert_eq!(
            pms_scheduled_feature_eng_wrap(),
            crate::adapters::native_read_sql::PMS_SCHEDULED_FEATURE_ENG_WRAP
        );
        assert_eq!(
            pms_scheduled_active_rollout(),
            crate::adapters::native_read_sql::PMS_SCHEDULED_ACTIVE_ROLLOUT
        );
        assert_eq!(
            pms_invoice_identity_head(),
            pms_payment_union_head_identity_alias()
        );
    }

    #[test]
    fn contract_fam17_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, hash, len, selects) in [
            (
                pms_denied_source_sql(),
                "bc32bafc497951614c7a714cee3058ab9a8c9021f9e9b61defdab9641ddb57f2",
                32,
                1,
            ),
            (
                pms_source_ids_head(),
                "4cf4638f905280c26fbf9271b3d8e668c12b275797dee40e448be540eb605fe4",
                13,
                1,
            ),
            (
                pms_sources_transfer_arm(),
                "891707bad0aa98a8f7124d60c12f49c894bae9e2e67e7d4faba4786c245c5139",
                331,
                1,
            ),
            (
                pms_sources_correction_arm(),
                "53c30b68f60abd71c2ac675ebe210e004658600463436e534bf0bbfb5fb231ba",
                337,
                1,
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), selects);
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("FOR SHARE"));
            assert!(!sql.contains("LOCK TABLE"));
            assert!(!sql.contains(';'));
        }
        assert!(pms_sources_transfer_arm().contains("UNION ALL\n  SELECT"));
        assert!(pms_sources_correction_arm().contains("UNION ALL\n  SELECT"));
        assert!(pms_denied_source_sql().contains("WHERE FALSE"));
    }

    #[test]
    fn contract_carries_exactly_the_twenty_seven_keys() {
        let value: serde_json::Value =
            serde_json::from_str(READ_TAIL_FRAGMENTS_JSON).expect("valid JSON");
        let object = value.as_object().expect("contract is an object");
        assert_eq!(object.len(), 27);
        for key in [
            "pmsPropertiesProjection",
            "pmsRecordsProjection",
            "pmsRecipientFromHead",
            "pmsPurchaseClockHead",
            "crmHotelReservationWithState",
            "crmHotelReservationWithoutState",
            "pmsJournalIdentityHead",
            "pmsImportJournalIdentityHead",
            "pmsPaymentUnionHeadIdentityAlias",
            "pmsPaymentUnionHeadIdentity",
            "pmsPaymentUnionHeadSourceImage",
            "pmsPaymentUnionTailIdentity",
            "pmsPaymentUnionTailSourceImage",
            "pmsRecordPropertyJoinHead",
            "crmGuestJoinSource",
            "pmsSettlementSourceKeyHead",
            "pmsSettledProjectionHead",
            "pmsPostingsProjection",
            "pmsInvoiceIdentityHead",
            "pmsSourcesProjection",
            "pmsScheduledFeatureExists",
            "pmsScheduledFeatureEngWrap",
            "pmsScheduledActiveRollout",
            "pmsDeniedSourceSql",
            "pmsSourceIdsHead",
            "pmsSourcesTransferArm",
            "pmsSourcesCorrectionArm",
        ] {
            assert!(object.contains_key(key), "contract must carry {key}");
        }
        assert!(!object.contains_key("pmsUnknown"));
    }

    #[test]
    fn typescript_adapters_carry_no_statement_token() {
        for (file, content) in [
            (
                "pms-read-tail-r20-sql.ts",
                include_str!("pms-read-tail-r20-sql.ts"),
            ),
            (
                "pms-read-tail-r22-sql.ts",
                include_str!("pms-read-tail-r22-sql.ts"),
            ),
            (
                "pms-read-tail-r27-sql.ts",
                include_str!("pms-read-tail-r27-sql.ts"),
            ),
            (
                "pms-read-tail-r31-sql.ts",
                include_str!("pms-read-tail-r31-sql.ts"),
            ),
            (
                "pms-read-tail-r39-sql.ts",
                include_str!("pms-read-tail-r39-sql.ts"),
            ),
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
        for (file, content) in [
            (
                "pms-read-tail-r44-sql.ts",
                include_str!("pms-read-tail-r44-sql.ts"),
            ),
            (
                "pms-read-tail-r45-sql.ts",
                include_str!("pms-read-tail-r45-sql.ts"),
            ),
            (
                "pms-read-tail-r49-sql.ts",
                include_str!("pms-read-tail-r49-sql.ts"),
            ),
            (
                "pms-read-tail-r50-sql.ts",
                include_str!("pms-read-tail-r50-sql.ts"),
            ),
            (
                "pms-read-tail-r53-sql.ts",
                include_str!("pms-read-tail-r53-sql.ts"),
            ),
            (
                "finance-record-sources.ts",
                include_str!("finance-record-sources.ts"),
            ),
            (
                "hospitality-owner-projection-sources.ts",
                include_str!("hospitality-owner-projection-sources.ts"),
            ),
            ("native-pms-read.ts", include_str!("native-pms-read.ts")),
            ("pms/source.ts", include_str!("pms/source.ts")),
            ("pms/source-query.ts", include_str!("pms/source-query.ts")),
        ] {
            assert!(
                !content.contains("SELECT"),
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
            "pms_payment_union_head_identity_alias",
            "pms_payment_union_head_identity",
            "pms_payment_union_head_source_image",
            "pms_payment_union_tail_identity",
            "pms_payment_union_tail_source_image",
            "pms_record_property_join_head",
            "crm_guest_join_source",
            "pms_settlement_source_key_head",
            "pms_settled_projection_head",
            "pms_postings_projection",
            "pms_invoice_identity_head",
            "pms_sources_projection",
            "pms_scheduled_feature_exists",
            "pms_scheduled_feature_eng_wrap",
            "pms_scheduled_active_rollout",
            "pms_denied_source_sql",
            "pms_source_ids_head",
            "pms_sources_transfer_arm",
            "pms_sources_correction_arm",
        ] {
            assert!(port.contains(name), "port must re-export {name}");
        }
    }
}
