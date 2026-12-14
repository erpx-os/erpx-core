//! Native-owned statement heads for the Customer Authority read tail.
//!
//! Six owner-local TypeScript read-tail builders opened the same universal
//! projection head. Its exact template now lives in this owner's JSON
//! contract, bound into Rust with `include_str!` and read by the TypeScript
//! adapter through the same contract file. The two frozen last-audit
//! projections live beside the head in the same contract and render through
//! it. Callers keep their own projection/FROM/WHERE tails, binds, locks and
//! transactions; no statement token remains in the TypeScript read tail and
//! no caller supplies SQL.

/// Native-owned SQL contract for the universal read-tail projection head.
pub const CA_READ_HEAD_SOURCES_JSON: &str = include_str!("read-head-sources.json");

#[derive(serde::Deserialize)]
struct ReadHeadSources {
    #[serde(rename = "selectHead")]
    select_head: String,
    #[serde(rename = "customerAccessBindings")]
    customer_access_bindings: String,
    #[serde(rename = "customerAccessIdentities")]
    customer_access_identities: String,
}

static SOURCES: std::sync::OnceLock<ReadHeadSources> = std::sync::OnceLock::new();

fn sources() -> &'static ReadHeadSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(CA_READ_HEAD_SOURCES_JSON)
            .expect("customer authority read-head SQL contract must be valid JSON")
    })
}

/// Frozen `SELECT <projection><tail>` statement head.
pub fn select_head() -> &'static str {
    &sources().select_head
}

/// Render the retired universal head from the owner contract.
pub fn render_select(projection: &str, tail: &str) -> String {
    select_head()
        .replace("{projection}", projection)
        .replace("{tail}", tail)
}

/// Frozen last-audit projection over `customer_access_bindings`.
pub fn customer_access_bindings_projection() -> &'static str {
    &sources().customer_access_bindings
}

/// Frozen last-audit projection over `customer_access_identities`.
pub fn customer_access_identities_projection() -> &'static str {
    &sources().customer_access_identities
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_head() {
        assert_eq!(select_head(), "SELECT {projection}{tail}");
        assert_eq!(select_head().len(), 25);
        assert_eq!(select_head().matches("SELECT").count(), 1);
        for banned in [
            "INSERT",
            "DELETE",
            "UPDATE ",
            "FOR UPDATE",
            "LOCK ",
            "pg_advisory",
        ] {
            assert!(!select_head().contains(banned), "contains {banned}");
        }
        assert_eq!(CA_READ_HEAD_SOURCES_JSON.matches("SELECT").count(), 3);
    }

    #[test]
    fn frozen_projections_are_byte_exact_and_render_through_the_head() {
        let bindings_cols = "\"id\",\"company_id\",\"order_id\",\"customer_id\",\"email\",\"expires_at\",\"status\",\"reason\",\"created_by\",\"approved_by\",\"reviewed_at\",\"version\",\"created_at\",\"updated_at\"";
        let identities_cols = "\"binding_id\",\"user_id\",\"email\",\"bound_at\"";
        assert_eq!(
            customer_access_bindings_projection(),
            render_select(bindings_cols, " FROM customer_access_bindings")
        );
        assert_eq!(
            customer_access_identities_projection(),
            render_select(identities_cols, " FROM customer_access_identities")
        );
        assert_eq!(customer_access_bindings_projection().len(), 195);
        assert_eq!(customer_access_identities_projection().len(), 80);
        for (sql, table) in [
            (customer_access_bindings_projection(), "customer_access_bindings"),
            (customer_access_identities_projection(), "customer_access_identities"),
        ] {
            assert_eq!(sql.matches("SELECT ").count(), 1);
            assert!(sql.starts_with("SELECT \""));
            assert!(sql.ends_with(&format!(" FROM {table}")));
            for banned in ["INSERT", "DELETE", "UPDATE ", "FOR UPDATE", "LOCK "] {
                assert!(!sql.contains(banned), "contains {banned}");
            }
        }
    }

    #[test]
    fn renderers_reproduce_every_retired_builder_head() {
        assert_eq!(render_select("id", ""), "SELECT id");
        assert_eq!(
            render_select("1 ", "FROM bindings b WHERE b.id=?"),
            "SELECT 1 FROM bindings b WHERE b.id=?"
        );
        assert_eq!(
            render_select(
                "'binding-event',event.id,to_jsonb(event),false",
                " FROM customer_access_events event JOIN bindings binding ON binding.id=event.binding_id",
            ),
            "SELECT 'binding-event',event.id,to_jsonb(event),false FROM customer_access_events event JOIN bindings binding ON binding.id=event.binding_id"
        );
        assert_eq!(
            render_select(
                "b.*,o.number,o.state order_state,o.branch_id,o.department_id",
                " FROM customer_access_bindings b JOIN (commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=? AND o.company_id=?",
            ),
            "SELECT b.*,o.number,o.state order_state,o.branch_id,o.department_id FROM customer_access_bindings b JOIN (commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id WHERE b.id=? AND o.company_id=?"
        );
        assert_eq!(
            render_select(
                "c.*,p.name customer_name,CASE WHEN mgr THEN 1 ELSE 0 END actor_eligible",
                " FROM customer_identity_changes c JOIN (parties) p ON p.id=c.customer_id WHERE c.company_id=? ORDER BY c.updated_at DESC,c.id",
            ),
            "SELECT c.*,p.name customer_name,CASE WHEN mgr THEN 1 ELSE 0 END actor_eligible FROM customer_identity_changes c JOIN (parties) p ON p.id=c.customer_id WHERE c.company_id=? ORDER BY c.updated_at DESC,c.id"
        );
        let aggregate = format!(
            "({}",
            render_select("jsonb_agg(to_jsonb(b) ORDER BY b.id)", "")
        );
        assert_eq!(aggregate, "(SELECT jsonb_agg(to_jsonb(b) ORDER BY b.id)");
    }

    #[test]
    fn typescript_read_tail_heads_carry_no_statement_token() {
        let tail = include_str!("last-audit-owner-projection-sources.ts");
        for token in ["SELECT", "INSERT", "DELETE", "UPDATE "] {
            assert!(!tail.contains(token), "last-audit tail contains {token}");
        }
        assert!(tail.contains("from './read-head-sources.json' with { type: 'json' }"));
        assert!(!tail.contains("ownerColumnProjection"), "last-audit tail assembles SQL");
        assert!(!tail.contains(".replace("), "last-audit tail assembles SQL");
        assert!(tail.contains("heads.customerAccessBindings"));
        assert!(tail.contains("heads.customerAccessIdentities"));
    }

    #[test]
    fn public_facade_exposes_the_native_head_contract() {
        let port = include_str!("../public/owner_read.rs");
        for symbol in [
            "CA_READ_HEAD_SOURCES_JSON",
            "select_head",
            "render_select",
            "customer_access_bindings_projection",
            "customer_access_identities_projection",
        ] {
            assert!(port.contains(symbol), "{symbol}");
        }
    }
}
