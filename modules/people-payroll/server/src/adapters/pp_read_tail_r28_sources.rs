//! Native-owned read-tail R28 sources (pp-read-tail-r28-sources).
//! Exact template bytes live in `pp-read-tail-r28-sources.json`, bound with
//! `include_str!`; the TypeScript adapter carries no statement token for the
//! template and keeps its export shape. `render_pp_rd28_source_exists_by_id`
//! substitutes the caller's fixed owner fragments (`table`, `idSql`, `extra`)
//! in that order, byte-identically to the former TS builder. Pure read: no
//! INSERT, UPDATE, DELETE, LOCK TABLE, FOR UPDATE/SHARE or advisory lock.
pub const PP_READ_TAIL_R28_SOURCES_JSON: &str = include_str!("pp-read-tail-r28-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR28Sources {
    #[serde(rename = "ppRd28SourceExistsById")]
    pp_rd28_source_exists_by_id: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR28Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR28Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R28_SOURCES_JSON)
            .expect("pp read-tail r28 sources SQL contract must be valid JSON")
    })
}

/// Render one source-owner existence witness byte-identically to the former
/// TS builder: `EXISTS(SELECT 1 FROM {table} s WHERE s.id={idSql}{extra})`.
/// Substitution is literal (no `$` expansion), in table/idSql/extra order,
/// matching the TS adapter's split/join rendering.
pub fn render_pp_rd28_source_exists_by_id(table: &str, id_sql: &str, extra: &str) -> String {
    sources()
        .pp_rd28_source_exists_by_id
        .replace("{table}", table)
        .replace("{idSql}", id_sql)
        .replace("{extra}", extra)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn template_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R28_SOURCES_JSON).expect("valid JSON contract");
        let template = parsed["ppRd28SourceExistsById"].as_str().expect("string");
        assert_eq!(
            template,
            "EXISTS(SELECT 1 FROM {table} s WHERE s.id={idSql}{extra})"
        );
        assert_eq!(template.len(), 57);
        assert_eq!(template.matches("SELECT ").count(), 1);
        for placeholder in ["{table}", "{idSql}", "{extra}"] {
            assert_eq!(template.matches(placeholder).count(), 1, "{placeholder}");
        }
    }
    #[test]
    fn render_is_byte_identical_to_the_ts_oracles() {
        assert_eq!(
            render_pp_rd28_source_exists_by_id("hr_people", "workspace_records.id", ""),
            "EXISTS(SELECT 1 FROM hr_people s WHERE s.id=workspace_records.id)"
        );
        assert_eq!(
            render_pp_rd28_source_exists_by_id(
                "hr_people",
                "payroll_input.id",
                " AND s.clearance_type IS NOT NULL"
            ),
            "EXISTS(SELECT 1 FROM hr_people s WHERE s.id=payroll_input.id AND s.clearance_type IS NOT NULL)"
        );
        assert_eq!(
            render_pp_rd28_source_exists_by_id("hr_payroll_advances", "a.id", " AND s.source_type='payroll'"),
            "EXISTS(SELECT 1 FROM hr_payroll_advances s WHERE s.id=a.id AND s.source_type='payroll')"
        );
        // Literal substitution: `$&` in a fragment is never expanded.
        assert_eq!(
            render_pp_rd28_source_exists_by_id("hr_people", "$&.id", ""),
            "EXISTS(SELECT 1 FROM hr_people s WHERE s.id=$&.id)"
        );
    }
    #[test]
    fn rendered_fragments_are_read_only_and_lock_free() {
        let rendered = render_pp_rd28_source_exists_by_id("hr_people", "x.id", " AND s.ok=1");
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
        assert!(!rendered.contains('?'));
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r28-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("ppRd28SourceExistsByIdSql"), "export shape");
        assert!(ts.contains("pp-read-tail-r28-sources.json"), "contract import");
    }
    #[test]
    fn native_port_reexports_the_contract_and_render() {
        let port = include_str!("../public/pp_read_tail_r28_sources.rs");
        assert!(port.contains("render_pp_rd28_source_exists_by_id"), "port");
        assert!(port.contains("PP_READ_TAIL_R28_SOURCES_JSON"), "port");
    }
}
