//! Native-owned POS owner-projection fragments for the cross-owner read tail.
//!
//! The package-settlement, platform-projection, finance-record and
//! finance-bank-cash projection literals were the closed POS source fragments
//! embedded by Finance, Inventory, PMS and Platform-Administration readers in
//! their own caller transactions. Their exact bytes now live in this owner's
//! JSON contract, bound into Rust with `include_str!` and read by the
//! TypeScript adapters through the same contract port. No statement token
//! remains in those TypeScript adapters; each consumer still prepares its own
//! composed statement with its own guards and binds. The addon settlement
//! projections for both registered addons likewise live here as fully
//! rendered sources, pinned against `obligation_reads::settlement_sources`;
//! the PMS addon still embeds the hotel `sales` text until its own
//! owner-side settlement port lands (see `addon-package-obligations.ts`).

/// Native-owned SQL contract for the twenty-five POS owner-projection fragments.
pub const OWNER_PROJECTION_FRAGMENTS_JSON: &str = include_str!("owner-projection-fragments.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionFragments {
    #[serde(rename = "packageSettlementPostings")]
    package_settlement_postings: String,
    #[serde(rename = "packageSettlementPayments")]
    package_settlement_payments: String,
    #[serde(rename = "packageSettlementSettings")]
    package_settlement_settings: String,
    #[serde(rename = "packageSettlementReservations")]
    package_settlement_reservations: String,
    #[serde(rename = "platformPosSettings")]
    platform_pos_settings: String,
    #[serde(rename = "financeRecordInvoice")]
    finance_record_invoice: String,
    #[serde(rename = "financeRecordJournal")]
    finance_record_journal: String,
    #[serde(rename = "financeRecordPaymentHead")]
    finance_record_payment_head: String,
    #[serde(rename = "financeRecordPaymentSource")]
    finance_record_payment_source: String,
    #[serde(rename = "financeBankPosCashAvailable")]
    finance_bank_pos_cash_available: String,
    #[serde(rename = "addonRestaurantSalesSource")]
    addon_restaurant_sales_source: String,
    #[serde(rename = "addonRestaurantPaymentsSource")]
    addon_restaurant_payments_source: String,
    #[serde(rename = "addonRestaurantFulfillmentsSource")]
    addon_restaurant_fulfillments_source: String,
    #[serde(rename = "addonRestaurantReservationsSource")]
    addon_restaurant_reservations_source: String,
    #[serde(rename = "addonRestaurantStockMovesSource")]
    addon_restaurant_stock_moves_source: String,
    #[serde(rename = "addonRestaurantRequiredPostingsSource")]
    addon_restaurant_required_postings_source: String,
    #[serde(rename = "addonRestaurantPostingsSource")]
    addon_restaurant_postings_source: String,
    #[serde(rename = "addonHotelSalesSource")]
    addon_hotel_sales_source: String,
    #[serde(rename = "addonHotelPaymentsSource")]
    addon_hotel_payments_source: String,
    #[serde(rename = "addonHotelFulfillmentsSource")]
    addon_hotel_fulfillments_source: String,
    #[serde(rename = "addonHotelReservationsSource")]
    addon_hotel_reservations_source: String,
    #[serde(rename = "addonHotelStockMovesSource")]
    addon_hotel_stock_moves_source: String,
    #[serde(rename = "addonHotelRequiredPostingsSource")]
    addon_hotel_required_postings_source: String,
    #[serde(rename = "addonHotelPostingsSource")]
    addon_hotel_postings_source: String,
    #[serde(rename = "recordSourceIdsDenied")]
    record_source_ids_denied: String,
}

static FRAGMENTS: std::sync::OnceLock<OwnerProjectionFragments> = std::sync::OnceLock::new();

fn fragments() -> &'static OwnerProjectionFragments {
    FRAGMENTS.get_or_init(|| {
        serde_json::from_str(OWNER_PROJECTION_FRAGMENTS_JSON)
            .expect("pos owner projection fragments SQL contract must be valid JSON")
    })
}

/// Frozen `pos_postings` package-settlement projection.
pub fn package_settlement_postings() -> &'static str {
    &fragments().package_settlement_postings
}

/// Frozen `pos_payments` package-settlement projection.
pub fn package_settlement_payments() -> &'static str {
    &fragments().package_settlement_payments
}

/// Frozen `pos_settings` package-settlement projection.
pub fn package_settlement_settings() -> &'static str {
    &fragments().package_settlement_settings
}

/// Frozen reservations-to-fulfillments package-settlement projection.
pub fn package_settlement_reservations() -> &'static str {
    &fragments().package_settlement_reservations
}

/// Frozen platform `pos_settings` currency projection.
pub fn platform_pos_settings() -> &'static str {
    &fragments().platform_pos_settings
}

/// Frozen finance-record invoice identity projection.
pub fn finance_record_invoice() -> &'static str {
    &fragments().finance_record_invoice
}

/// Frozen finance-record journal identity projection.
pub fn finance_record_journal() -> &'static str {
    &fragments().finance_record_journal
}

/// Frozen finance-record payment identity head.
pub fn finance_record_payment_head() -> &'static str {
    &fragments().finance_record_payment_head
}

/// Frozen finance-record payment identity source (head plus the
/// `pos_payments` tail formerly composed in TypeScript).
pub fn finance_record_payment_source() -> &'static str {
    &fragments().finance_record_payment_source
}

/// Frozen finance bank-cash availability fragment.
pub fn finance_bank_pos_cash_available() -> &'static str {
    &fragments().finance_bank_pos_cash_available
}

/// Frozen denied record-source-ids sentinel (table-free; callers skip it).
pub fn record_source_ids_denied() -> &'static str {
    &fragments().record_source_ids_denied
}

/// Frozen rendered restaurant-addon settlement sales source.
pub fn addon_restaurant_sales_source() -> &'static str {
    &fragments().addon_restaurant_sales_source
}

/// Frozen rendered restaurant-addon settlement payments source.
pub fn addon_restaurant_payments_source() -> &'static str {
    &fragments().addon_restaurant_payments_source
}

/// Frozen rendered restaurant-addon settlement fulfillments source.
pub fn addon_restaurant_fulfillments_source() -> &'static str {
    &fragments().addon_restaurant_fulfillments_source
}

/// Frozen rendered restaurant-addon settlement reservations source.
pub fn addon_restaurant_reservations_source() -> &'static str {
    &fragments().addon_restaurant_reservations_source
}

/// Frozen rendered restaurant-addon settlement stock-moves source.
pub fn addon_restaurant_stock_moves_source() -> &'static str {
    &fragments().addon_restaurant_stock_moves_source
}

/// Frozen rendered restaurant-addon required-postings source.
pub fn addon_restaurant_required_postings_source() -> &'static str {
    &fragments().addon_restaurant_required_postings_source
}

/// Frozen rendered restaurant-addon postings source.
pub fn addon_restaurant_postings_source() -> &'static str {
    &fragments().addon_restaurant_postings_source
}

/// Frozen rendered hotel-addon settlement sales source.
pub fn addon_hotel_sales_source() -> &'static str {
    &fragments().addon_hotel_sales_source
}

/// Frozen rendered hotel-addon settlement payments source.
pub fn addon_hotel_payments_source() -> &'static str {
    &fragments().addon_hotel_payments_source
}

/// Frozen rendered hotel-addon settlement fulfillments source.
pub fn addon_hotel_fulfillments_source() -> &'static str {
    &fragments().addon_hotel_fulfillments_source
}

/// Frozen rendered hotel-addon settlement reservations source.
pub fn addon_hotel_reservations_source() -> &'static str {
    &fragments().addon_hotel_reservations_source
}

/// Frozen rendered hotel-addon settlement stock-moves source.
pub fn addon_hotel_stock_moves_source() -> &'static str {
    &fragments().addon_hotel_stock_moves_source
}

/// Frozen rendered hotel-addon required-postings source.
pub fn addon_hotel_required_postings_source() -> &'static str {
    &fragments().addon_hotel_required_postings_source
}

/// Frozen rendered hotel-addon postings source.
pub fn addon_hotel_postings_source() -> &'static str {
    &fragments().addon_hotel_postings_source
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
                package_settlement_postings(),
                "67eadb5926cd0c738109a4982b4eadace9147fe0dc9d6ed6ce20e42348e9035e",
                57,
            ),
            (
                package_settlement_payments(),
                "5adc7b7bc979fdb63a7fc20f9412c276b59177a3c986a0df2c03743c2dbfb3f5",
                71,
            ),
            (
                package_settlement_settings(),
                "8504a22d2e02c58c2d1f1b20a9f2c40a946ec67931363a26850bf005e042bfbb",
                49,
            ),
            (
                package_settlement_reservations(),
                "bba37199ae78be3efd4a1fb708a5a907ca91d8e8ff0177fa68468aaaa3fb2875",
                164,
            ),
            (
                platform_pos_settings(),
                "5ec8c0b4562d7ee7f54da50308003c38edd421bf4f59fc999ce0548ea4994fab",
                48,
            ),
            (
                finance_record_invoice(),
                "71b6b234e0e97fed3ff22164c2a7a6d807b365b4ae176dd4677ca1b4431683d2",
                75,
            ),
            (
                finance_record_journal(),
                "b107991e1b3855db2f3a79003d21b89b047c1e37b23f1f72f80632c800d927b7",
                163,
            ),
            (
                finance_record_payment_head(),
                "b152c819bf5e8b8e126389e7666a0460da82f17825031dd1b805f34dfee7935b",
                39,
            ),
            (
                finance_record_payment_source(),
                "ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e",
                94,
            ),
            (
                finance_bank_pos_cash_available(),
                "ebeee99ac5eba8a0a4d3e9359602f3da46345b5b844c4e1c956b4ea437a2f223",
                97,
            ),
            (
                record_source_ids_denied(),
                "bc32bafc497951614c7a714cee3058ab9a8c9021f9e9b61defdab9641ddb57f2",
                32,
            ),
        ] {
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert!(!sql.contains("INSERT INTO"));
            assert!(!sql.contains("DELETE FROM"));
            assert!(!sql.contains("FOR UPDATE"));
            assert!(!sql.contains("FOR SHARE"));
            assert!(!sql.contains("LOCK TABLE"));
            assert!(!sql.contains(';'));
        }
        assert_eq!(
            finance_record_payment_source(),
            format!(
                "{} FROM pos_payments WHERE finance_payment_id IS NOT NULL",
                finance_record_payment_head()
            )
        );
        assert_eq!(finance_record_journal().matches("SELECT ").count(), 2);
        assert_eq!(package_settlement_postings().matches("SELECT ").count(), 1);
        assert!(
            finance_bank_pos_cash_available()
                .starts_with("NOT EXISTS(SELECT 1 FROM pos_settlements")
        );
    }

    #[test]
    fn typescript_adapters_carry_no_statement_token() {
        for (file, content) in [
            (
                "platform-owner-projection-sources.ts",
                include_str!("platform-owner-projection-sources.ts"),
            ),
            (
                "finance-record-sources.ts",
                include_str!("finance-record-sources.ts"),
            ),
            (
                "finance-bank-cash-source.ts",
                include_str!("finance-bank-cash-source.ts"),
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
    fn addon_settlement_contract_matches_the_rust_registry_byte_identically() {
        use crate::adapters::obligation_reads;
        for (package, actual) in [
            (
                obligation_reads::POS_RESTAURANT,
                (
                    addon_restaurant_sales_source(),
                    addon_restaurant_payments_source(),
                    addon_restaurant_fulfillments_source(),
                    addon_restaurant_reservations_source(),
                    addon_restaurant_stock_moves_source(),
                    addon_restaurant_required_postings_source(),
                    addon_restaurant_postings_source(),
                ),
            ),
            (
                obligation_reads::POS_HOTEL_CHARGE,
                (
                    addon_hotel_sales_source(),
                    addon_hotel_payments_source(),
                    addon_hotel_fulfillments_source(),
                    addon_hotel_reservations_source(),
                    addon_hotel_stock_moves_source(),
                    addon_hotel_required_postings_source(),
                    addon_hotel_postings_source(),
                ),
            ),
        ] {
            let expected = obligation_reads::settlement_sources(package)
                .unwrap_or_else(|| panic!("registered addon: {package}"));
            assert_eq!(actual.0, expected.sales, "{package} sales");
            assert_eq!(actual.1, expected.payments, "{package} payments");
            assert_eq!(actual.2, expected.fulfillments, "{package} fulfillments");
            assert_eq!(actual.3, expected.reservations, "{package} reservations");
            assert_eq!(actual.4, expected.stock_moves, "{package} stock moves");
            assert_eq!(
                actual.5, expected.required_postings,
                "{package} required postings"
            );
            assert_eq!(actual.6, expected.postings, "{package} postings");
            for source in [
                actual.0, actual.1, actual.2, actual.3, actual.4, actual.5, actual.6,
            ] {
                assert!(
                    source.starts_with("SELECT "),
                    "{package} source must be a read"
                );
                assert!(!source.contains("INSERT INTO"), "{package} must not mutate");
                assert!(!source.contains("DELETE FROM"), "{package} must not mutate");
                assert!(
                    !source.contains("FOR UPDATE"),
                    "{package} must stay lock-free"
                );
                assert!(
                    !source.contains("FOR SHARE"),
                    "{package} must stay lock-free"
                );
                assert!(
                    !source.contains("LOCK TABLE"),
                    "{package} must stay lock-free"
                );
            }
        }
        assert!(obligation_reads::settlement_sources("pos").is_none());
        assert!(addon_hotel_sales_source().contains(obligation_reads::PMS_ROOM_CHARGES));
        assert!(addon_hotel_sales_source().contains(obligation_reads::PMS_PROPERTIES));
    }

    #[test]
    fn native_port_reexports_the_frozen_fragments() {
        let port = include_str!("../public/owner_projection_fragments.rs");
        assert!(port.contains("pub use crate::adapters::owner_projection_fragments::"));
        for name in [
            "package_settlement_postings",
            "platform_pos_settings",
            "finance_record_payment_head",
            "finance_record_payment_source",
            "finance_bank_pos_cash_available",
            "record_source_ids_denied",
            "addon_restaurant_postings_source",
            "addon_hotel_postings_source",
        ] {
            assert!(port.contains(name), "port must re-export {name}");
        }
    }
}
