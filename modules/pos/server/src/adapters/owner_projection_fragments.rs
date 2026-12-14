//! Native-owned POS owner-projection fragments for the cross-owner read tail.
//!
//! The platform `pos_settings` projection and the addon settlement
//! projections for both registered addons live in this owner's JSON contract,
//! bound into Rust with `include_str!` and read by the TypeScript adapters
//! through the same contract port. No statement token remains in those
//! TypeScript adapters; each consumer still prepares its own composed
//! statement with its own guards and binds. The addon sources are pinned
//! against `obligation_reads::settlement_sources`; the PMS addon still
//! embeds the hotel `sales` text until its own owner-side settlement port
//! lands (see `addon-package-obligations.ts`). The package-settlement,
//! finance-record, finance-bank-cash and denied fragments were retired in
//! retire.pos.next-read-family-8 (G1-G4, G6): their consumers now run
//! through native owner kinds and the denied shape carries empty sql.

/// Native-owned SQL contract for the fifteen POS owner-projection fragments.
pub const OWNER_PROJECTION_FRAGMENTS_JSON: &str = include_str!("owner-projection-fragments.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionFragments {
    #[serde(rename = "platformPosSettings")]
    platform_pos_settings: String,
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
        // Fam8 (retire.pos.next-read-family-8): the package-settlement,
        // finance-record, finance-bank-cash and denied entries retired
        // with their consumers (G1-G4, G6); the platform settings entry
        // remains until its async owner-kind cutover (G5) is stamped.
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
        for (file, content) in [
            (
                "platform-owner-projection-sources.ts",
                include_str!("platform-owner-projection-sources.ts"),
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
            (
                "finance-record-sources.ts",
                include_str!("finance-record-sources.ts"),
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
            "platform_pos_settings",
            "addon_restaurant_postings_source",
            "addon_hotel_postings_source",
        ] {
            assert!(port.contains(name), "port must re-export {name}");
        }
    }
}
