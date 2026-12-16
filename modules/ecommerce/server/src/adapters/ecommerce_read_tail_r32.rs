//! Native-owned Ecommerce read-tail r32 statement contract.
//!
//! The attachment-owner listing version step lives here as an inline owner
//! const. The target is a closed owner discriminator, never caller-supplied
//! SQL or a caller-supplied relation name. TypeScript consumers obtain the
//! planned statement from the owner command-plan route.
use std::sync::OnceLock;

/// Frozen listing version step (3 binds).
pub const LISTING_VERSION_STEP: &str =
    "UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?";

/// Native-owned r32 statement contract as JSON text. The parse test below
/// pins this rendering byte-identically to the inline const above.
pub const ECOMMERCE_READ_TAIL_R32_SOURCES_JSON: &str = "{\"ecommerceListingVersionStep\":\"UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?\"}";

#[derive(Clone, Debug)]
pub struct EcommerceReadTailR32Sources {
    pub ecommerce_listing_version_step: String,
}

static SOURCES: OnceLock<EcommerceReadTailR32Sources> = OnceLock::new();

pub fn ecommerce_read_tail_r32_sources() -> &'static EcommerceReadTailR32Sources {
    SOURCES.get_or_init(|| EcommerceReadTailR32Sources {
        ecommerce_listing_version_step: LISTING_VERSION_STEP.to_string(),
    })
}

/// Exact fixed statement of one retired attachment-owner version step. The
/// target type is a closed discriminator; unknown targets stay unsupported.
pub fn attachment_version_step(target_type: &str) -> Option<&'static str> {
    match target_type {
        "ecommerce_listing" => Some(
            ecommerce_read_tail_r32_sources()
                .ecommerce_listing_version_step
                .as_str(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RETIRED: &str =
        "UPDATE ecommerce_listings SET version=version+1,updated_at=? WHERE id=? AND version=?";

    #[test]
    fn retired_version_step_is_byte_identical_and_bound_three_times() {
        let sql = attachment_version_step("ecommerce_listing").expect("closed listing target");
        assert_eq!(sql, RETIRED);
        assert_eq!(sql.matches('?').count(), 3);
        assert_eq!(sql.matches(" SET ").count(), 1);
        assert!(sql.starts_with("UPDATE ecommerce_listings SET version=version+1,updated_at=?"));
        assert!(sql.ends_with(" WHERE id=? AND version=?"));
        assert!(!sql.contains(';'));
    }

    #[test]
    fn contract_is_a_single_cas_update_without_other_statement_tokens() {
        let parsed: serde_json::Value =
            serde_json::from_str(ECOMMERCE_READ_TAIL_R32_SOURCES_JSON).unwrap();
        assert_eq!(parsed["ecommerceListingVersionStep"], LISTING_VERSION_STEP);
        let sources = ecommerce_read_tail_r32_sources();
        assert_eq!(sources.ecommerce_listing_version_step, RETIRED);
        assert_eq!(
            ECOMMERCE_READ_TAIL_R32_SOURCES_JSON
                .matches("\"ecommerceListingVersionStep\"")
                .count(),
            1
        );
        let upper = ECOMMERCE_READ_TAIL_R32_SOURCES_JSON.to_uppercase();
        assert!(!upper.contains("SELECT "));
        assert!(!upper.contains("INSERT "));
        assert!(!upper.contains("DELETE "));
        assert!(!upper.contains("FOR UPDATE"));
        assert!(!upper.contains("FOR SHARE"));
        assert!(!upper.contains("LOCK TABLE"));
        assert!(!upper.contains("PG_ADVISORY"));
        assert!(!ECOMMERCE_READ_TAIL_R32_SOURCES_JSON.contains(';'));
    }

    #[test]
    fn target_discriminator_is_closed_and_never_accepts_caller_sql() {
        assert!(attachment_version_step("ecommerce_channel").is_none());
        assert!(attachment_version_step("ecommerce_listings").is_none());
        assert!(attachment_version_step("ecommerce_listings SET status='active'").is_none());
        assert!(attachment_version_step("").is_none());
    }
}
