//! Native-owned Legal read-tail r21/r29 purchase-clock contract.
//!
//! The purchased-capability clock CTE and its `EXISTS` wrapper were the last
//! TypeScript statement tokens in the r21/r29 fragment family. The exact
//! text now lives in this owner's JSON contract, bound into Rust with
//! `include_str!` and imported by the TypeScript shim. Callers supply only
//! the fixed clock name, its composed predicate and the original separator;
//! no caller SQL is invented.
use serde::Deserialize;
use std::sync::OnceLock;

/// Native-owned r21/r29 purchase-clock contract.
pub const LEGAL_READ_TAIL_R29_SOURCES_JSON: &str = include_str!("legal-read-tail-r29-sources.json");

#[derive(Clone, Debug, Deserialize)]
pub struct LegalReadTailR29Sources {
    #[serde(rename = "purchaseClockCte")]
    pub purchase_clock_cte: String,
    #[serde(rename = "purchaseClockExists")]
    pub purchase_clock_exists: String,
}

static SOURCES: OnceLock<LegalReadTailR29Sources> = OnceLock::new();

pub fn legal_read_tail_r29_sources() -> &'static LegalReadTailR29Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(LEGAL_READ_TAIL_R29_SOURCES_JSON)
            .expect("legal read-tail r29 SQL contract must be valid JSON")
    })
}

/// The shared purchased-capability clock CTE (r21).
pub fn legal_purchase_clock_cte() -> &'static str {
    &legal_read_tail_r29_sources().purchase_clock_cte
}

/// Render the purchase-clock `EXISTS` wrapper (r29) with the caller's
/// separator between `MATERIALIZED` and the clock CTE.
pub fn render_legal_purchase_clock_exists_with_separator(
    clock: &str,
    predicate: &str,
    separator: &str,
) -> String {
    let sources = legal_read_tail_r29_sources();
    sources
        .purchase_clock_exists
        .replace("{purchaseClockCte}", &sources.purchase_clock_cte)
        .replace("{clock}", clock)
        .replace("{separator}", separator)
        .replace("{predicate}", predicate)
}

/// Render the purchase-clock `EXISTS` wrapper with the default single-space
/// separator.
pub fn render_legal_purchase_clock_exists(clock: &str, predicate: &str) -> String {
    render_legal_purchase_clock_exists_with_separator(clock, predicate, " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    #[test]
    fn contract_is_byte_exact_and_read_only() {
        assert_eq!(
            digest(LEGAL_READ_TAIL_R29_SOURCES_JSON),
            "4f59863ae29546386518e3e281ceb824b623c697c0d39a3a2bc399864c5b563b"
        );
        assert_eq!(
            legal_purchase_clock_cte(),
            "(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)"
        );
        let sources = legal_read_tail_r29_sources();
        assert_eq!(sources.purchase_clock_exists.matches("{clock}").count(), 2);
        assert_eq!(
            sources.purchase_clock_exists.matches("{separator}").count(),
            1
        );
        assert_eq!(
            sources
                .purchase_clock_exists
                .matches("{purchaseClockCte}")
                .count(),
            1
        );
        assert_eq!(
            sources.purchase_clock_exists.matches("{predicate}").count(),
            1
        );
        for template in [&sources.purchase_clock_cte, &sources.purchase_clock_exists] {
            assert!(!template.contains("INSERT INTO"));
            assert!(!template.contains("DELETE FROM"));
            assert!(!template.contains("UPDATE "));
            assert!(!template.contains("FOR UPDATE"));
            assert!(!template.contains("FOR SHARE"));
            assert!(!template.contains("LOCK TABLE"));
            assert!(!template.contains("pg_advisory"));
        }
    }

    #[test]
    fn renders_byte_identical_wrappers_for_all_three_callers() {
        let cte = legal_purchase_clock_cte();
        assert_eq!(
            render_legal_purchase_clock_exists("legal_purchase_clock", "P"),
            format!(
                "EXISTS(WITH legal_purchase_clock AS MATERIALIZED {cte} SELECT 1 FROM legal_purchase_clock WHERE P)"
            )
        );
        assert_eq!(
            render_legal_purchase_clock_exists("legal_portal_purchase_clock", "P"),
            format!(
                "EXISTS(WITH legal_portal_purchase_clock AS MATERIALIZED {cte} SELECT 1 FROM legal_portal_purchase_clock WHERE P)"
            )
        );
        assert_eq!(
            render_legal_purchase_clock_exists_with_separator("legal_queued_clock", "P", ""),
            format!(
                "EXISTS(WITH legal_queued_clock AS MATERIALIZED{cte} SELECT 1 FROM legal_queued_clock WHERE P)"
            )
        );
    }

    #[test]
    fn predicate_is_substituted_last_without_resubstitution() {
        let rendered = render_legal_purchase_clock_exists("legal_purchase_clock", "{clock} {?}");
        assert!(rendered.ends_with("WHERE {clock} {?})"));
        assert_eq!(rendered.matches('?').count(), 1);
        assert!(rendered.contains("SELECT 1 FROM legal_purchase_clock"));
    }
}
