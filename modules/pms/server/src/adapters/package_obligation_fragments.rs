//! Native-owned PMS package-obligation settlement fragments.
//!
//! The closed core projections and the two addon settlement sources were
//! composed as TypeScript literals in `package-obligations.ts` and
//! `addon-package-obligations.ts`. Their exact rendered bytes now live in
//! this owner's JSON contract, bound into Rust with `include_str!` and read
//! by the TypeScript adapters through the same contract file. No statement
//! token remains in those TypeScript adapters; each consumer still prepares
//! its own composed statement with its own guards and binds. The executed
//! facts reads stay on their native kinds and are unchanged.

/// Native-owned SQL contract for the sixteen PMS package-obligation fragments.
pub const PACKAGE_OBLIGATION_FRAGMENTS_JSON: &str =
    include_str!("package-obligation-fragments.json");

#[derive(serde::Deserialize)]
struct PackageObligationFragments {
    #[serde(rename = "pmsPackageProperties")]
    pms_package_properties: String,
    #[serde(rename = "pmsPackagePostings")]
    pms_package_postings: String,
    #[serde(rename = "pmsPackagePayments")]
    pms_package_payments: String,
    #[serde(rename = "pmsPackageStockMoves")]
    pms_package_stock_moves: String,
    #[serde(rename = "pmsPackageRoomCharges")]
    pms_package_room_charges: String,
    #[serde(rename = "pmsPackageClearing")]
    pms_package_clearing: String,
    #[serde(rename = "pmsAddonPosAccounts")]
    pms_addon_pos_accounts: String,
    #[serde(rename = "pmsAddonPosPostings")]
    pms_addon_pos_postings: String,
    #[serde(rename = "pmsAddonPosRequiredPostings")]
    pms_addon_pos_required_postings: String,
    #[serde(rename = "pmsAddonPosPayments")]
    pms_addon_pos_payments: String,
    #[serde(rename = "pmsAddonPosStockMoves")]
    pms_addon_pos_stock_moves: String,
    #[serde(rename = "pmsAddonLinenAccounts")]
    pms_addon_linen_accounts: String,
    #[serde(rename = "pmsAddonLinenPostings")]
    pms_addon_linen_postings: String,
    #[serde(rename = "pmsAddonLinenRequiredPostings")]
    pms_addon_linen_required_postings: String,
    #[serde(rename = "pmsAddonLinenPayments")]
    pms_addon_linen_payments: String,
    #[serde(rename = "pmsAddonLinenStockMoves")]
    pms_addon_linen_stock_moves: String,
}

static FRAGMENTS: std::sync::OnceLock<PackageObligationFragments> = std::sync::OnceLock::new();

fn fragments() -> &'static PackageObligationFragments {
    FRAGMENTS.get_or_init(|| {
        serde_json::from_str(PACKAGE_OBLIGATION_FRAGMENTS_JSON)
            .expect("pms package obligation fragments SQL contract must be valid JSON")
    })
}

/// Frozen core `properties` settlement projection.
pub fn pms_package_properties() -> &'static str {
    &fragments().pms_package_properties
}

/// Frozen core `postings` settlement projection.
pub fn pms_package_postings() -> &'static str {
    &fragments().pms_package_postings
}

/// Frozen core `payments` settlement projection (identity variant).
pub fn pms_package_payments() -> &'static str {
    &fragments().pms_package_payments
}

/// Frozen core `stockMoves` settlement projection.
pub fn pms_package_stock_moves() -> &'static str {
    &fragments().pms_package_stock_moves
}

/// Frozen core `roomCharges` settlement projection.
pub fn pms_package_room_charges() -> &'static str {
    &fragments().pms_package_room_charges
}

/// Frozen core `clearing` settlement projection.
pub fn pms_package_clearing() -> &'static str {
    &fragments().pms_package_clearing
}

/// Frozen rendered `pos-hotel-charge` addon accounts source.
pub fn pms_addon_pos_accounts() -> &'static str {
    &fragments().pms_addon_pos_accounts
}

/// Frozen rendered `pos-hotel-charge` addon postings source.
pub fn pms_addon_pos_postings() -> &'static str {
    &fragments().pms_addon_pos_postings
}

/// Frozen rendered `pos-hotel-charge` addon required-postings source.
pub fn pms_addon_pos_required_postings() -> &'static str {
    &fragments().pms_addon_pos_required_postings
}

/// Frozen rendered `pos-hotel-charge` addon payments source.
pub fn pms_addon_pos_payments() -> &'static str {
    &fragments().pms_addon_pos_payments
}

/// Frozen rendered `pos-hotel-charge` addon stock-moves source.
pub fn pms_addon_pos_stock_moves() -> &'static str {
    &fragments().pms_addon_pos_stock_moves
}

/// Frozen rendered `pms-minibar-linen` addon accounts source.
pub fn pms_addon_linen_accounts() -> &'static str {
    &fragments().pms_addon_linen_accounts
}

/// Frozen rendered `pms-minibar-linen` addon postings source.
pub fn pms_addon_linen_postings() -> &'static str {
    &fragments().pms_addon_linen_postings
}

/// Frozen rendered `pms-minibar-linen` addon required-postings source.
pub fn pms_addon_linen_required_postings() -> &'static str {
    &fragments().pms_addon_linen_required_postings
}

/// Frozen rendered `pms-minibar-linen` addon payments source.
pub fn pms_addon_linen_payments() -> &'static str {
    &fragments().pms_addon_linen_payments
}

/// Frozen rendered `pms-minibar-linen` addon stock-moves source.
pub fn pms_addon_linen_stock_moves() -> &'static str {
    &fragments().pms_addon_linen_stock_moves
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
        for (sql, hash, len, selects) in [
            (
                pms_package_properties(),
                "5e9af34307cdef6348a8cd379d7ceb71081fcd317a815b2925a35e5481f478b2",
                62,
                1,
            ),
            (
                pms_package_postings(),
                "cc83e4fa52ca47924cc8d8a6e2d362dfa1da413fa93154b27ee9192aaac686db",
                271,
                2,
            ),
            (
                pms_package_payments(),
                "086927f6f07bad2f95889a953daddc9bfd8bdc6e0eaa08f7ed10bbc09de07575",
                427,
                3,
            ),
            (
                pms_package_stock_moves(),
                "f14757205a524c708b4c285cd9aebaa31b35cf35fbbeca378e2648053b6fe875",
                90,
                1,
            ),
            (
                pms_package_room_charges(),
                "b32b056710410d9514c53d529764215ee892e0fdbaf2469d8006cf1a15e53418",
                141,
                1,
            ),
            (
                pms_package_clearing(),
                "0caf746e7dfcc16cae057ff783bba2fedfa43d43a8f04661ebe9f7fa193b5b18",
                652,
                3,
            ),
            (
                pms_addon_pos_accounts(),
                "00e9b8413ac71016a3e54e8cb8d6a6040b2405191c2a73c36151916de5e43e41",
                3425,
                17,
            ),
            (
                pms_addon_pos_postings(),
                "b8dadaefff7e18d4e0bdc168489a51f329f10dae85a2c85ffdfbd873427ff8d6",
                3780,
                19,
            ),
            (
                pms_addon_pos_required_postings(),
                "430ef11ce916b125598df8c9d69b58564a997a650a5fc026a916efe78460eeb3",
                4598,
                21,
            ),
            (
                pms_addon_pos_payments(),
                "da8e4c9f1bf89ef50fc28306052ab7a9e097ce003c9156c05a3458d76ea3f590",
                5486,
                19,
            ),
            (
                pms_addon_pos_stock_moves(),
                "f59aa289ae401b69ce57ca32b152c8a9ee95e0897945fadda48371af5bab8675",
                3657,
                17,
            ),
            (
                pms_addon_linen_accounts(),
                "ae42e0c60e170f5630d36b4b9a3c445ad8d1c30cbfc6e39fbec1852265549636",
                2711,
                11,
            ),
            (
                pms_addon_linen_postings(),
                "3912b698c64bc16e75cc4c04b9fe4bdd041f7b82cbc9171d60922b02235cf36d",
                3066,
                13,
            ),
            (
                pms_addon_linen_required_postings(),
                "4052d8104001a8821c60fb47b81938ef1bc675db30b321a511679fb95a2f9f15",
                3884,
                15,
            ),
            (
                pms_addon_linen_payments(),
                "1319e098759b5fde0c9d4212bd308efe2d6ab2453eaadba15a797a9a0891c10b",
                4772,
                13,
            ),
            (
                pms_addon_linen_stock_moves(),
                "29e99d3bafcd278457b361ff5366a0c69842b45e58206c7d3e77b0b78f9f53a2",
                2943,
                11,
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
    }

    #[test]
    fn contract_carries_exactly_the_sixteen_keys() {
        let value: serde_json::Value =
            serde_json::from_str(PACKAGE_OBLIGATION_FRAGMENTS_JSON).expect("valid JSON");
        let object = value.as_object().expect("contract is an object");
        assert_eq!(object.len(), 16);
        for key in [
            "pmsPackageProperties",
            "pmsPackagePostings",
            "pmsPackagePayments",
            "pmsPackageStockMoves",
            "pmsPackageRoomCharges",
            "pmsPackageClearing",
            "pmsAddonPosAccounts",
            "pmsAddonPosPostings",
            "pmsAddonPosRequiredPostings",
            "pmsAddonPosPayments",
            "pmsAddonPosStockMoves",
            "pmsAddonLinenAccounts",
            "pmsAddonLinenPostings",
            "pmsAddonLinenRequiredPostings",
            "pmsAddonLinenPayments",
            "pmsAddonLinenStockMoves",
        ] {
            assert!(object.contains_key(key), "contract must carry {key}");
        }
        assert!(!object.contains_key("pmsPackageUnknown"));
        assert!(!object.contains_key("pos-hotel-charge"));
    }

    #[test]
    fn typescript_adapters_carry_no_statement_token() {
        for (file, content) in [
            (
                "package-obligations.ts",
                include_str!("package-obligations.ts"),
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
                content.contains("package-obligation-fragments.json"),
                "{file} must read the contract"
            );
        }
    }

    #[test]
    fn native_port_reexports_the_frozen_fragments() {
        let port = include_str!("../public/package_obligation_fragments.rs");
        assert!(port.contains("pub use crate::adapters::package_obligation_fragments::"));
        for name in [
            "pms_package_properties",
            "pms_package_payments",
            "pms_package_clearing",
            "pms_addon_pos_postings",
            "pms_addon_linen_payments",
        ] {
            assert!(port.contains(name), "port must re-export {name}");
        }
    }
}

