//! Native-owned Marketing selection-head contract.
//!
//! The shared selection head was the last `SELECT ` literal in the
//! Marketing owner (`adapters/select-head-sql.ts`, r46). Its exact bytes
//! now live in this owner's JSON contract, bound into Rust with
//! `include_str!` and imported by the TypeScript adapter. Callers supply
//! only their closed-variant head and tail fragments; binds, ORDER and
//! lock tails stay at the call sites. The render is a single-pass split
//! around the two tokens, so fragment bytes are never rescanned and every
//! admitted pair emits its original statement byte for byte.
use serde::Deserialize;
use std::sync::OnceLock;

/// Native-owned Marketing selection-head contract.
pub const MARKETING_SELECT_HEAD_JSON: &str = include_str!("marketing-select-head.json");

#[derive(Clone, Debug, Deserialize)]
pub struct MarketingSelectHead {
    #[serde(rename = "selectHead")]
    pub select_head: String,
}

static HEAD: OnceLock<MarketingSelectHead> = OnceLock::new();

pub fn marketing_select_head() -> &'static MarketingSelectHead {
    HEAD.get_or_init(|| {
        serde_json::from_str(MARKETING_SELECT_HEAD_JSON)
            .expect("marketing select-head SQL contract must be valid JSON")
    })
}

fn fill(template: &str, head: &str, tail: &str) -> String {
    let mut parts = template.split("{head}");
    let before = parts.next().unwrap_or_default();
    let after_head = parts
        .next()
        .expect("marketing select-head contract lost {head}");
    assert!(
        parts.next().is_none(),
        "marketing select-head contract duplicates {head}"
    );
    let mut tail_parts = after_head.split("{tail}");
    let middle = tail_parts.next().unwrap_or_default();
    let after = tail_parts
        .next()
        .expect("marketing select-head contract lost {tail}");
    assert!(
        tail_parts.next().is_none(),
        "marketing select-head contract duplicates {tail}"
    );
    format!("{before}{head}{middle}{tail}{after}")
}

/// Render the shared selection head for one closed-variant head/tail pair.
/// An empty tail renders the head alone, exactly as the retired template
/// literal did.
pub fn render_marketing_select_head(head: &str, tail: &str) -> String {
    fill(&marketing_select_head().select_head, head, tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_is_byte_exact_and_read_only() {
        assert_eq!(MARKETING_SELECT_HEAD_JSON.len(), 42);
        assert_eq!(marketing_select_head().select_head, "SELECT {head}{tail}");
        let template = &marketing_select_head().select_head;
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "pg_advisory",
        ] {
            assert!(!template.contains(write), "{write}");
        }
        assert_eq!(template.matches('?').count(), 0);
    }

    /// Byte oracles migrated from the retired TypeScript template literal
    /// in `adapters/select-head-sql.ts`. Renders must keep the exact
    /// pre-move bytes, including the empty-head and empty-tail edges.
    #[test]
    fn renders_the_retired_head_byte_for_byte() {
        assert_eq!(render_marketing_select_head("t", ""), "SELECT t");
        assert_eq!(
            render_marketing_select_head("t", " FROM s WHERE id=?"),
            "SELECT t FROM s WHERE id=?"
        );
        assert_eq!(render_marketing_select_head("", ""), "SELECT ");
        assert_eq!(
            render_marketing_select_head("", " FROM s"),
            "SELECT  FROM s"
        );
        assert_eq!(
            render_marketing_select_head("1", " FROM t WHERE id=?"),
            "SELECT 1 FROM t WHERE id=?"
        );
        assert_eq!(
            render_marketing_select_head("a,b", " FROM t"),
            "SELECT a,b FROM t"
        );
    }

    /// Fragment bytes are substituted once and never rescanned: a token
    /// spelled inside a fragment stays literal, matching the retired
    /// template literal for every input.
    #[test]
    fn fragments_are_never_rescanned() {
        assert_eq!(
            render_marketing_select_head("{tail}", "X"),
            "SELECT {tail}X"
        );
        assert_eq!(
            render_marketing_select_head("a{head}b", "{head}"),
            "SELECT a{head}b{head}"
        );
        assert_eq!(
            render_marketing_select_head("{head}{tail}", ""),
            "SELECT {head}{tail}"
        );
    }

    #[test]
    fn renders_leave_no_placeholder_tokens() {
        for sql in [
            render_marketing_select_head("t", ""),
            render_marketing_select_head("t", " FROM s WHERE id=?"),
            render_marketing_select_head("1", " FROM t WHERE id=?"),
        ] {
            assert!(!sql.contains('{'), "{sql}");
            assert!(!sql.contains('}'), "{sql}");
            assert!(sql.starts_with("SELECT "));
        }
    }
}
