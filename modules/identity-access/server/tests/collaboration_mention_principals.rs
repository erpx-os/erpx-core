//! Pinned proofs for the collaboration-mention-principals port: bind
//! encoding and validation go through the public read-plan boundary,
//! and the sqlx `$n` statement matches the byte-pinned plan statement
//! with `?` placeholders renumbered in order.
use erpx_identity_access_server::public::collaboration_mention_principals::{
    PRINCIPALS_SQL, principals_bind,
};
use erpx_identity_access_server::public::control_read_plan::plan;
use serde_json::json;

fn normalized(sql: &str) -> String {
    let mut out = String::new();
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

#[test]
fn sql_matches_pinned_plan_statement() {
    let principals = plan(
        "pc_principal_display_ids",
        &[json!(principals_bind(&["u1".to_owned()]).unwrap())],
    )
    .unwrap();
    assert_eq!(PRINCIPALS_SQL, normalized(principals.sql));
}

#[test]
fn bind_keeps_retained_ts_encoding() {
    assert_eq!(
        principals_bind(&["a".into(), "b".into()]).unwrap(),
        r#"["a","b"]"#
    );
    assert_eq!(principals_bind(&[]).unwrap(), "[]");
}

#[test]
fn invalid_inputs_are_rejected_by_the_plan_boundary() {
    assert!(principals_bind(&vec!["x".repeat(5000)]).is_err());
}
