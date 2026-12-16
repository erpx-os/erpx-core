//! Native-owned Ecommerce read-tail r3 statement contract.
//!
//! The fixed cart/checkout/source-identity reads and caller-unit source locks
//! that remained in TypeScript now live in this owner JSON contract, bound into
//! Rust with `include_str!` and imported by the TypeScript plan adapter. A kind
//! is a closed owner discriminator; no caller-supplied SQL or relation name is
//! accepted. The platform helpers execute the planned statement on the caller's
//! open unit so binds, lock order and transaction scope stay unchanged.
use serde::Deserialize;
use std::sync::OnceLock;

/// Native-owned r3 statement contract.
pub const ECOMMERCE_READ_TAIL_R3_SOURCES_JSON: &str =
    include_str!("ecommerce-read-tail-r3-sources.json");

#[derive(Clone, Debug, Deserialize)]
pub struct EcommerceReadTailR3Sources {
    #[serde(rename = "ecommerceCartRead")]
    pub ecommerce_cart_read: String,
    #[serde(rename = "ecommerceCartLock")]
    pub ecommerce_cart_lock: String,
    #[serde(rename = "ecommerceCheckoutLock")]
    pub ecommerce_checkout_lock: String,
    #[serde(rename = "ecommerceSourceChannelRead")]
    pub ecommerce_source_channel_read: String,
    #[serde(rename = "ecommerceSourceListingRead")]
    pub ecommerce_source_listing_read: String,
    #[serde(rename = "ecommerceSourceCartRead")]
    pub ecommerce_source_cart_read: String,
    #[serde(rename = "ecommerceSourceCheckoutRead")]
    pub ecommerce_source_checkout_read: String,
    #[serde(rename = "ecommerceCommerceProductsLock")]
    pub ecommerce_commerce_products_lock: String,
    #[serde(rename = "ecommerceEcommerceSourcesLock")]
    pub ecommerce_ecommerce_sources_lock: String,
    #[serde(rename = "ecommercePackageSourcesLock")]
    pub ecommerce_package_sources_lock: String,
    #[serde(rename = "ecommerceListingRead")]
    pub ecommerce_listing_read: String,
    #[serde(rename = "ecommerceCartLinesRead")]
    pub ecommerce_cart_lines_read: String,
    #[serde(rename = "ecommerceChannelReviewRead")]
    pub ecommerce_channel_review_read: String,
    #[serde(rename = "ecommerceListingReviewRead")]
    pub ecommerce_listing_review_read: String,
    #[serde(rename = "ecommerceCheckoutDetailRead")]
    pub ecommerce_checkout_detail_read: String,
}

static SOURCES: OnceLock<EcommerceReadTailR3Sources> = OnceLock::new();

pub fn ecommerce_read_tail_r3_sources() -> &'static EcommerceReadTailR3Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(ECOMMERCE_READ_TAIL_R3_SOURCES_JSON)
            .expect("ecommerce read-tail r3 SQL contract must be valid JSON")
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanCategory {
    Read,
    Lock,
}

/// A planned owner statement. `sql` is the exact statement the retired owner
/// literal prepared; `bind_count` is the positional argument count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePlanStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub category: PlanCategory,
}

pub const RD_CART: &str = "ecommerce_rd_cart";
pub const RD_SOURCE_CHANNEL: &str = "ecommerce_rd_source_channel";
pub const RD_SOURCE_LISTING: &str = "ecommerce_rd_source_listing";
pub const RD_SOURCE_CART: &str = "ecommerce_rd_source_cart";
pub const RD_SOURCE_CHECKOUT: &str = "ecommerce_rd_source_checkout";
pub const LOCK_CART: &str = "ecommerce_lock_cart";
pub const LOCK_CHECKOUT: &str = "ecommerce_lock_checkout";
pub const LOCK_COMMERCE_PRODUCTS: &str = "ecommerce_lock_commerce_products";
pub const LOCK_ECOMMERCE_SOURCES: &str = "ecommerce_lock_ecommerce_sources";
pub const LOCK_PACKAGE_SOURCES: &str = "ecommerce_lock_package_sources";
pub const RD_LISTING: &str = "ecommerce_rd_listing";
pub const RD_CART_LINES: &str = "ecommerce_rd_cart_lines";
pub const RD_CHANNEL_REVIEW: &str = "ecommerce_rd_channel_review";
pub const RD_LISTING_REVIEW: &str = "ecommerce_rd_listing_review";
pub const RD_CHECKOUT_DETAIL: &str = "ecommerce_rd_checkout_detail";

/// Resolve one allow-listed plan. Unknown or caller-shaped kinds stay
/// unsupported; the contract carries no dynamic SQL.
pub fn plan(kind: &str) -> Option<NativePlanStatement> {
    let sources = ecommerce_read_tail_r3_sources();
    Some(match kind {
        RD_CART => NativePlanStatement {
            kind: RD_CART,
            sql: &sources.ecommerce_cart_read,
            bind_count: 6,
            category: PlanCategory::Read,
        },
        RD_SOURCE_CHANNEL => NativePlanStatement {
            kind: RD_SOURCE_CHANNEL,
            sql: &sources.ecommerce_source_channel_read,
            bind_count: 1,
            category: PlanCategory::Read,
        },
        RD_SOURCE_LISTING => NativePlanStatement {
            kind: RD_SOURCE_LISTING,
            sql: &sources.ecommerce_source_listing_read,
            bind_count: 1,
            category: PlanCategory::Read,
        },
        RD_SOURCE_CART => NativePlanStatement {
            kind: RD_SOURCE_CART,
            sql: &sources.ecommerce_source_cart_read,
            bind_count: 1,
            category: PlanCategory::Read,
        },
        RD_SOURCE_CHECKOUT => NativePlanStatement {
            kind: RD_SOURCE_CHECKOUT,
            sql: &sources.ecommerce_source_checkout_read,
            bind_count: 1,
            category: PlanCategory::Read,
        },
        LOCK_CART => NativePlanStatement {
            kind: LOCK_CART,
            sql: &sources.ecommerce_cart_lock,
            bind_count: 6,
            category: PlanCategory::Lock,
        },
        LOCK_CHECKOUT => NativePlanStatement {
            kind: LOCK_CHECKOUT,
            sql: &sources.ecommerce_checkout_lock,
            bind_count: 6,
            category: PlanCategory::Lock,
        },
        LOCK_COMMERCE_PRODUCTS => NativePlanStatement {
            kind: LOCK_COMMERCE_PRODUCTS,
            sql: &sources.ecommerce_commerce_products_lock,
            bind_count: 0,
            category: PlanCategory::Lock,
        },
        LOCK_ECOMMERCE_SOURCES => NativePlanStatement {
            kind: LOCK_ECOMMERCE_SOURCES,
            sql: &sources.ecommerce_ecommerce_sources_lock,
            bind_count: 0,
            category: PlanCategory::Lock,
        },
        LOCK_PACKAGE_SOURCES => NativePlanStatement {
            kind: LOCK_PACKAGE_SOURCES,
            sql: &sources.ecommerce_package_sources_lock,
            bind_count: 0,
            category: PlanCategory::Lock,
        },
        RD_LISTING => NativePlanStatement {
            kind: RD_LISTING,
            sql: &sources.ecommerce_listing_read,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        RD_CART_LINES => NativePlanStatement {
            kind: RD_CART_LINES,
            sql: &sources.ecommerce_cart_lines_read,
            bind_count: 1,
            category: PlanCategory::Read,
        },
        RD_CHANNEL_REVIEW => NativePlanStatement {
            kind: RD_CHANNEL_REVIEW,
            sql: &sources.ecommerce_channel_review_read,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        RD_LISTING_REVIEW => NativePlanStatement {
            kind: RD_LISTING_REVIEW,
            sql: &sources.ecommerce_listing_review_read,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        RD_CHECKOUT_DETAIL => NativePlanStatement {
            kind: RD_CHECKOUT_DETAIL,
            sql: &sources.ecommerce_checkout_detail_read,
            bind_count: 6,
            category: PlanCategory::Read,
        },
        _ => return None,
    })
}

pub fn is_lock(kind: &str) -> bool {
    matches!(
        kind,
        LOCK_CART
            | LOCK_CHECKOUT
            | LOCK_COMMERCE_PRODUCTS
            | LOCK_ECOMMERCE_SOURCES
            | LOCK_PACKAGE_SOURCES
    )
}

pub fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        RD_CART
            | RD_SOURCE_CHANNEL
            | RD_SOURCE_LISTING
            | RD_SOURCE_CART
            | RD_SOURCE_CHECKOUT
            | RD_LISTING
            | RD_CART_LINES
            | RD_CHANNEL_REVIEW
            | RD_LISTING_REVIEW
            | RD_CHECKOUT_DETAIL
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const CART_SCOPE: &str = "c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)";
    const CART_READ: &str = "SELECT c.* FROM ecommerce_carts c WHERE c.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)";

    fn fixed(kind: &str) -> &'static str {
        plan(kind).expect("closed r3 plan").sql
    }

    #[test]
    fn retired_statements_are_byte_identical_and_bound_once() {
        assert_eq!(fixed(RD_CART), CART_READ);
        assert_eq!(fixed(LOCK_CART), format!("{CART_READ} FOR UPDATE"));
        assert_eq!(
            fixed(LOCK_COMMERCE_PRODUCTS),
            "LOCK TABLE commerce_products IN SHARE MODE"
        );
        assert_eq!(
            fixed(LOCK_ECOMMERCE_SOURCES),
            "LOCK TABLE ecommerce_channels,ecommerce_listings,ecommerce_carts,ecommerce_cart_lines,ecommerce_checkouts,ecommerce_fulfillment_links,ecommerce_return_links IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            fixed(LOCK_PACKAGE_SOURCES),
            "LOCK TABLE command_receipts,audit_events,money_transaction_snapshots IN SHARE MODE"
        );
        let checkout = fixed(LOCK_CHECKOUT);
        assert!(checkout.starts_with(
            "SELECT x.*,c.branch_id,c.department_id,o.version current_order_version,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN ("
        ));
        assert!(checkout.contains(" FROM commerce_orders) o ON o.id=x.sales_order_id"));
        assert!(checkout.ends_with(&format!("x.id=? AND {CART_SCOPE} FOR UPDATE OF x,c,o")));
    }

    #[test]
    fn source_identity_reads_are_byte_identical_with_one_bind() {
        let channel = fixed(RD_SOURCE_CHANNEL);
        assert_eq!(
            channel,
            "SELECT x.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.company_id)::text identity,to_jsonb(x)::text image FROM ecommerce_channels x WHERE x.id=?"
        );
        let listing = fixed(RD_SOURCE_LISTING);
        assert_eq!(listing.len(), 499);
        assert!(listing.starts_with(
            "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,x.version,jsonb_build_array(x.id,x.channel_id,x.product_id,c.company_id)::text identity,jsonb_build_array(to_jsonb(x),to_jsonb(c),p.id,p.company_id)::text image FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id JOIN ("
        ));
        assert!(listing.contains("FROM commerce_products"));
        assert!(
            listing.ends_with("p ON p.id=x.product_id AND p.company_id=c.company_id WHERE x.id=?")
        );
        let cart = fixed(RD_SOURCE_CART);
        assert_eq!(cart.len(), 1241);
        assert!(cart.starts_with(
            "SELECT c.company_id,c.branch_id,c.department_id,c.version,jsonb_build_array(c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,"
        ));
        assert!(cart.contains("FROM finance_parties"));
        assert!(cart.ends_with("WHERE c.id=?"));
        let checkout = fixed(RD_SOURCE_CHECKOUT);
        assert_eq!(checkout.len(), 2396);
        assert!(checkout.starts_with(
            "SELECT c.company_id,c.branch_id,c.department_id,x.version,jsonb_build_array(x.id,x.cart_id,x.sales_order_id,c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency)::text identity,"
        ));
        assert!(checkout.contains("FROM commerce_orders"));
        assert!(checkout.ends_with("WHERE x.id=?"));
        for kind in [
            RD_SOURCE_CHANNEL,
            RD_SOURCE_LISTING,
            RD_SOURCE_CART,
            RD_SOURCE_CHECKOUT,
        ] {
            let statement = plan(kind).expect("closed source read");
            assert_eq!(statement.bind_count, 1, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), 1, "{kind}");
        }
    }

    #[test]
    fn repository_single_row_reads_are_byte_identical() {
        assert_eq!(
            fixed(RD_LISTING),
            "SELECT l.*,c.company_id,c.status channel_status FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?"
        );
        assert_eq!(
            fixed(RD_CART_LINES),
            "SELECT * FROM ecommerce_cart_lines WHERE cart_id=? ORDER BY ordinal"
        );
        // The channel-review frame keeps its retired double space byte-for-byte.
        assert_eq!(
            fixed(RD_CHANNEL_REVIEW),
            "SELECT x.* FROM ecommerce_channels x  WHERE x.id=? AND x.company_id=?"
        );
        assert_eq!(
            fixed(RD_LISTING_REVIEW),
            "SELECT x.*,c.company_id FROM ecommerce_listings x JOIN ecommerce_channels c ON c.id=x.channel_id WHERE x.id=? AND c.company_id=?"
        );
        let detail = fixed(RD_CHECKOUT_DETAIL);
        assert_eq!(detail.len(), 722);
        assert!(detail.starts_with(
            "SELECT x.*,c.channel_id,c.party_id,c.warehouse_id,c.branch_id,c.department_id,o.number,o.state order_state FROM ecommerce_checkouts x JOIN ecommerce_carts c ON c.id=x.cart_id JOIN (SELECT \"id\",\"company_id\""
        ));
        assert!(detail.contains(" FROM commerce_orders) o ON o.id=x.sales_order_id"));
        assert!(detail.ends_with(&format!("WHERE x.id=? AND {CART_SCOPE}")));
        for (kind, binds) in [
            (RD_LISTING, 2),
            (RD_CART_LINES, 1),
            (RD_CHANNEL_REVIEW, 2),
            (RD_LISTING_REVIEW, 2),
            (RD_CHECKOUT_DETAIL, 6),
        ] {
            let statement = plan(kind).expect("closed repository read");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(statement.category, PlanCategory::Read, "{kind}");
        }
    }

    #[test]
    fn bind_counts_match_the_positional_placeholders() {
        for kind in [
            RD_CART,
            RD_SOURCE_CHANNEL,
            RD_SOURCE_LISTING,
            RD_SOURCE_CART,
            RD_SOURCE_CHECKOUT,
            LOCK_CART,
            LOCK_CHECKOUT,
            LOCK_COMMERCE_PRODUCTS,
            LOCK_ECOMMERCE_SOURCES,
            LOCK_PACKAGE_SOURCES,
            RD_LISTING,
            RD_CART_LINES,
            RD_CHANNEL_REVIEW,
            RD_LISTING_REVIEW,
            RD_CHECKOUT_DETAIL,
        ] {
            let statement = plan(kind).expect("closed kind");
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.bind_count,
                "{kind}"
            );
            assert!(!statement.sql.contains(';'), "{kind}");
            assert!(!statement.sql.trim().is_empty(), "{kind}");
        }
    }

    #[test]
    fn lock_kinds_are_caller_unit_locks_and_reads_stay_lock_free() {
        for kind in [
            LOCK_CART,
            LOCK_CHECKOUT,
            LOCK_COMMERCE_PRODUCTS,
            LOCK_ECOMMERCE_SOURCES,
            LOCK_PACKAGE_SOURCES,
        ] {
            let statement = plan(kind).expect("closed lock");
            assert_eq!(statement.category, PlanCategory::Lock);
            assert!(is_lock(kind));
            let upper = statement.sql.to_ascii_uppercase();
            assert!(
                upper.contains("FOR UPDATE") || upper.contains("LOCK TABLE"),
                "{kind}"
            );
        }
        for kind in [
            RD_CART,
            RD_SOURCE_CHANNEL,
            RD_SOURCE_LISTING,
            RD_SOURCE_CART,
            RD_SOURCE_CHECKOUT,
            RD_LISTING,
            RD_CART_LINES,
            RD_CHANNEL_REVIEW,
            RD_LISTING_REVIEW,
            RD_CHECKOUT_DETAIL,
        ] {
            let read = plan(kind).expect("closed read");
            assert_eq!(read.category, PlanCategory::Read);
            assert!(is_read(kind));
            assert!(!is_lock(kind));
            assert!(!read.sql.to_ascii_uppercase().contains("FOR UPDATE"));
        }
    }

    #[test]
    fn kind_discriminator_is_closed_and_never_accepts_caller_sql() {
        for bad in [
            "",
            "ecommerce_rd_carts",
            "ecommerce_lock_ecommerce_sources IN SHARE MODE",
            "ecommerce_lock_checkout FOR UPDATE",
            "ecommerce_rd_source_cart FOR UPDATE",
            "SELECT * FROM ecommerce_carts",
            "commerce_rd_settings_by_company",
        ] {
            assert!(plan(bad).is_none(), "{bad}");
            assert!(!is_lock(bad));
            assert!(!is_read(bad));
        }
        for kind in [
            RD_CART,
            RD_SOURCE_CHANNEL,
            RD_SOURCE_LISTING,
            RD_SOURCE_CART,
            RD_SOURCE_CHECKOUT,
            LOCK_CART,
            LOCK_CHECKOUT,
            LOCK_COMMERCE_PRODUCTS,
            LOCK_ECOMMERCE_SOURCES,
            LOCK_PACKAGE_SOURCES,
            RD_LISTING,
            RD_CART_LINES,
            RD_CHANNEL_REVIEW,
            RD_LISTING_REVIEW,
            RD_CHECKOUT_DETAIL,
        ] {
            assert!(plan(kind).is_some(), "{kind}");
        }
        for key in [
            "ecommerceCartRead",
            "ecommerceCartLock",
            "ecommerceCheckoutLock",
            "ecommerceSourceChannelRead",
            "ecommerceSourceListingRead",
            "ecommerceSourceCartRead",
            "ecommerceSourceCheckoutRead",
            "ecommerceCommerceProductsLock",
            "ecommerceEcommerceSourcesLock",
            "ecommercePackageSourcesLock",
            "ecommerceListingRead",
            "ecommerceCartLinesRead",
            "ecommerceChannelReviewRead",
            "ecommerceListingReviewRead",
            "ecommerceCheckoutDetailRead",
        ] {
            assert_eq!(
                ECOMMERCE_READ_TAIL_R3_SOURCES_JSON
                    .matches(&format!("\"{key}\""))
                    .count(),
                1,
                "{key}"
            );
        }
    }
}
