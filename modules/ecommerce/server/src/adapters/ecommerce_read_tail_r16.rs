//! Native-owned Ecommerce read-tail r16 statement contract.
//!
//! The listing-evidence statements (the attachment purchase witness, the
//! attachment image read, the operational listing row and its version
//! guard) live here as inline owner consts. A kind is a closed owner
//! discriminator; no caller-supplied SQL or relation name is accepted. The
//! TypeScript consumers obtain each planned statement from the owner
//! command-plan route and execute it on the caller's open unit so binds,
//! lock order and transaction scope stay unchanged.
use std::sync::OnceLock;

/// Frozen listing witness read (2 binds).
pub const LISTING_WITNESS_READ: &str = "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?";
/// Frozen listing image read (2 binds); the newline after `image` is part
/// of the retired statement bytes.
pub const LISTING_IMAGE_READ: &str = "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?";
/// Frozen operational listing channel-row read (2 binds).
pub const LISTING_CHANNEL_ROW_READ: &str = "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?";
/// Frozen listing version guard (3 binds).
pub const LISTING_VERSION_GUARD: &str = "EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)";

/// Native-owned r16 statement contract as JSON text. The parse test below
/// pins this rendering byte-identically to the inline consts above.
pub const ECOMMERCE_READ_TAIL_R16_SOURCES_JSON: &str = "{\"ecommerceListingWitnessRead\":\"SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?\",\"ecommerceListingImageRead\":\"SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?\",\"ecommerceListingChannelRowRead\":\"SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?\",\"ecommerceListingVersionGuard\":\"EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)\"}";

#[derive(Clone, Debug)]
pub struct EcommerceReadTailR16Sources {
    pub ecommerce_listing_witness_read: String,
    pub ecommerce_listing_image_read: String,
    pub ecommerce_listing_channel_row_read: String,
    pub ecommerce_listing_version_guard: String,
}

static SOURCES: OnceLock<EcommerceReadTailR16Sources> = OnceLock::new();

pub fn ecommerce_read_tail_r16_sources() -> &'static EcommerceReadTailR16Sources {
    SOURCES.get_or_init(|| EcommerceReadTailR16Sources {
        ecommerce_listing_witness_read: LISTING_WITNESS_READ.to_string(),
        ecommerce_listing_image_read: LISTING_IMAGE_READ.to_string(),
        ecommerce_listing_channel_row_read: LISTING_CHANNEL_ROW_READ.to_string(),
        ecommerce_listing_version_guard: LISTING_VERSION_GUARD.to_string(),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanCategory {
    Read,
    Guard,
}

/// A planned owner statement. `sql` is the frozen template; `bind_count` is
/// the positional argument count the bridge must supply.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePlanStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub category: PlanCategory,
}

pub const RD_LISTING_WITNESS: &str = "ecommerce_rd_listing_witness";
pub const RD_LISTING_IMAGE: &str = "ecommerce_rd_listing_image";
pub const RD_LISTING_CHANNEL_ROW: &str = "ecommerce_rd_listing_channel_row";
pub const GD_LISTING_VERSION: &str = "ecommerce_guard_listing_version";

/// Resolve one allow-listed plan. Unknown or caller-shaped kinds stay
/// unsupported; the contract carries no dynamic SQL.
pub fn plan(kind: &str) -> Option<NativePlanStatement> {
    Some(match kind {
        RD_LISTING_WITNESS => NativePlanStatement {
            kind: RD_LISTING_WITNESS,
            sql: LISTING_WITNESS_READ,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        RD_LISTING_IMAGE => NativePlanStatement {
            kind: RD_LISTING_IMAGE,
            sql: LISTING_IMAGE_READ,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        RD_LISTING_CHANNEL_ROW => NativePlanStatement {
            kind: RD_LISTING_CHANNEL_ROW,
            sql: LISTING_CHANNEL_ROW_READ,
            bind_count: 2,
            category: PlanCategory::Read,
        },
        GD_LISTING_VERSION => NativePlanStatement {
            kind: GD_LISTING_VERSION,
            sql: LISTING_VERSION_GUARD,
            bind_count: 3,
            category: PlanCategory::Guard,
        },
        _ => return None,
    })
}

pub fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        RD_LISTING_WITNESS | RD_LISTING_IMAGE | RD_LISTING_CHANNEL_ROW
    )
}

pub fn is_guard(kind: &str) -> bool {
    matches!(kind, GD_LISTING_VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(kind: &str) -> NativePlanStatement {
        plan(kind).unwrap_or_else(|| panic!("closed kind {kind}"))
    }

    #[test]
    fn json_contract_renders_the_inline_consts_byte_identically() {
        let parsed: serde_json::Value =
            serde_json::from_str(ECOMMERCE_READ_TAIL_R16_SOURCES_JSON).unwrap();
        assert_eq!(parsed["ecommerceListingWitnessRead"], LISTING_WITNESS_READ);
        assert_eq!(parsed["ecommerceListingImageRead"], LISTING_IMAGE_READ);
        assert_eq!(
            parsed["ecommerceListingChannelRowRead"],
            LISTING_CHANNEL_ROW_READ
        );
        assert_eq!(
            parsed["ecommerceListingVersionGuard"],
            LISTING_VERSION_GUARD
        );
        let sources = ecommerce_read_tail_r16_sources();
        assert_eq!(sources.ecommerce_listing_witness_read, LISTING_WITNESS_READ);
        assert_eq!(sources.ecommerce_listing_image_read, LISTING_IMAGE_READ);
        assert_eq!(
            sources.ecommerce_listing_channel_row_read,
            LISTING_CHANNEL_ROW_READ
        );
        assert_eq!(
            sources.ecommerce_listing_version_guard,
            LISTING_VERSION_GUARD
        );
    }

    #[test]
    fn retired_templates_are_byte_identical_and_bound_once() {
        assert_eq!(
            planned(RD_LISTING_WITNESS).sql,
            "SELECT jsonb_build_array(to_jsonb(listing)-'version'-'updated_at',to_jsonb(channel),product.id,product.company_id)::text witness FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id JOIN commerce_products product ON product.id=listing.product_id AND product.company_id=channel.company_id WHERE listing.id=? AND channel.company_id=?"
        );
        assert_eq!(
            planned(RD_LISTING_IMAGE).sql,
            "SELECT jsonb_build_object('listing',to_jsonb(l),'channel',to_jsonb(c),'product',to_jsonb(p))::text image\n FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id JOIN commerce_products p ON p.id=l.product_id AND p.company_id=c.company_id WHERE l.id=? AND c.company_id=?"
        );
        assert_eq!(
            planned(RD_LISTING_CHANNEL_ROW).sql,
            "SELECT c.company_id,NULL::text branch_id,NULL::text department_id,l.version FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=?"
        );
        assert_eq!(
            planned(GD_LISTING_VERSION).sql,
            "EXISTS(SELECT 1 FROM ecommerce_listings l JOIN ecommerce_channels c ON c.id=l.channel_id WHERE l.id=? AND c.company_id=? AND l.version=?)"
        );
        for (kind, binds) in [
            (RD_LISTING_WITNESS, 2),
            (RD_LISTING_IMAGE, 2),
            (RD_LISTING_CHANNEL_ROW, 2),
            (GD_LISTING_VERSION, 3),
        ] {
            let statement = planned(kind);
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
        }
    }

    #[test]
    fn kind_discriminator_is_closed_and_never_accepts_caller_sql() {
        for bad in [
            "",
            "ecommerce_rd_listing_witnesses",
            "ecommerce_guard_listing_version FOR UPDATE",
            "SELECT * FROM ecommerce_listings",
            "ecommerceListingWitnessRead",
        ] {
            assert!(plan(bad).is_none(), "{bad}");
            assert!(!is_read(bad));
            assert!(!is_guard(bad));
        }
        for kind in [
            RD_LISTING_WITNESS,
            RD_LISTING_IMAGE,
            RD_LISTING_CHANNEL_ROW,
            GD_LISTING_VERSION,
        ] {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_read(kind) != is_guard(kind), "{kind}");
        }
        for key in [
            "ecommerceListingWitnessRead",
            "ecommerceListingImageRead",
            "ecommerceListingChannelRowRead",
            "ecommerceListingVersionGuard",
        ] {
            assert_eq!(
                ECOMMERCE_READ_TAIL_R16_SOURCES_JSON
                    .matches(&format!("\"{key}\""))
                    .count(),
                1,
                "{key}"
            );
        }
    }
}
