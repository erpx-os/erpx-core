//! Native-owned read-tail R32 sources (pp-read-tail-r32-sources).
//! Exact template bytes live in `pp-read-tail-r32-sources.json`, bound with
//! `include_str!`; the TypeScript adapter carries no statement token for the
//! template and keeps its export shape. `render_pp_rd32_two_col_projection`
//! substitutes the caller's fixed owner fragments (`cols`, `table`, `c1`,
//! `c2`) in that order, byte-identically to the former TS builder. Pure
//! read: no INSERT, UPDATE, DELETE, LOCK TABLE, FOR UPDATE/SHARE or
//! advisory lock.
pub const PP_READ_TAIL_R32_SOURCES_JSON: &str = include_str!("pp-read-tail-r32-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR32Sources {
    #[serde(rename = "ppRd32TwoColProjection")]
    pp_rd32_two_col_projection: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR32Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR32Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R32_SOURCES_JSON)
            .expect("pp read-tail r32 sources SQL contract must be valid JSON")
    })
}

/// Render one two-predicate projection byte-identically to the former TS
/// builder: `SELECT {cols} FROM {table} WHERE {c1}=? AND {c2}=?`.
/// Substitution is literal (no `$` expansion), in cols/table/c1/c2 order,
/// matching the TS adapter's split/join rendering. The `?` binds stay with
/// the caller in c1/c2-fixed order.
pub fn render_pp_rd32_two_col_projection(cols: &str, table: &str, c1: &str, c2: &str) -> String {
    sources()
        .pp_rd32_two_col_projection
        .replace("{cols}", cols)
        .replace("{table}", table)
        .replace("{c1}", c1)
        .replace("{c2}", c2)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn template_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R32_SOURCES_JSON).expect("valid JSON contract");
        let template = parsed["ppRd32TwoColProjection"].as_str().expect("string");
        assert_eq!(
            template,
            "SELECT {cols} FROM {table} WHERE {c1}=? AND {c2}=?"
        );
        assert_eq!(template.len(), 50);
        assert_eq!(template.matches("SELECT ").count(), 1);
        for placeholder in ["{cols}", "{table}", "{c1}", "{c2}"] {
            assert_eq!(template.matches(placeholder).count(), 1, "{placeholder}");
        }
    }
    #[test]
    fn render_is_byte_identical_to_the_ts_oracles() {
        assert_eq!(
            render_pp_rd32_two_col_projection(
                "pay_group_id,period_end",
                "hr_payroll_runs",
                "id",
                "company_id"
            ),
            "SELECT pay_group_id,period_end FROM hr_payroll_runs WHERE id=? AND company_id=?"
        );
        assert_eq!(
            render_pp_rd32_two_col_projection(
                "status,workflow_stage",
                "finance_expenses",
                "company_id",
                "id"
            ),
            "SELECT status,workflow_stage FROM finance_expenses WHERE company_id=? AND id=?"
        );
        // Literal substitution: `$&` in a fragment is never expanded.
        assert_eq!(
            render_pp_rd32_two_col_projection("$&", "t", "a", "b"),
            "SELECT $& FROM t WHERE a=? AND b=?"
        );
    }
    #[test]
    fn rendered_fragments_are_read_only_and_lock_free() {
        let rendered = render_pp_rd32_two_col_projection("x,y", "t", "a", "b");
        let upper = rendered.to_uppercase();
        for forbidden in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "PG_ADVISORY",
        ] {
            assert!(!upper.contains(forbidden), "found {forbidden}");
        }
        assert_eq!(rendered.matches('?').count(), 2);
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r32-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("ppRd32TwoColProjection"), "export shape");
        assert!(ts.contains("pp-read-tail-r32-sources.json"), "contract import");
    }
    #[test]
    fn native_port_reexports_the_contract_and_render() {
        let port = include_str!("../public/pp_read_tail_r32_sources.rs");
        assert!(port.contains("render_pp_rd32_two_col_projection"), "port");
        assert!(port.contains("PP_READ_TAIL_R32_SOURCES_JSON"), "port");
    }
}
