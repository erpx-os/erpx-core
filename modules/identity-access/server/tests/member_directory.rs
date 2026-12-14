//! Pinned proofs for the member-directory port: bind order and
//! validation go through the public read-plan boundary, and the
//! sqlx `$n` statements match the byte-pinned plan statements with
//! `?` placeholders renumbered in order.
use erpx_identity_access_server::public::control_read_plan::plan;
use erpx_identity_access_server::public::member_directory::{
    ACCOUNTS_SQL, MEMBER_IDS_SQL, accounts_bind, member_ids_binds,
};
use serde_json::{Value, json};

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
fn sql_matches_pinned_plan_statements() {
    let member = plan(
        "pc_member_directory_member_ids",
        &member_ids_binds("co-1", Some("br-1"), false, 7).unwrap(),
    )
    .unwrap();
    assert_eq!(MEMBER_IDS_SQL, normalized(member.sql));
    let accounts = plan(
        "pc_user_id_name_email_json",
        &[json!(accounts_bind(&["u1".to_owned()]).unwrap())],
    )
    .unwrap();
    assert_eq!(ACCOUNTS_SQL, normalized(accounts.sql));
}

#[test]
fn binds_keep_retained_ts_order() {
    assert_eq!(
        member_ids_binds("co-1", None, true, 42).unwrap(),
        vec![
            json!("co-1"),
            json!(42_i64),
            json!(42_i64),
            json!(1_i64),
            Value::Null,
            Value::Null,
        ]
    );
    assert_eq!(
        accounts_bind(&["a".into(), "b".into()]).unwrap(),
        r#"["a","b"]"#
    );
}

#[test]
fn invalid_inputs_are_rejected_by_the_plan_boundary() {
    assert!(member_ids_binds("", None, false, 1).is_err());
    assert!(member_ids_binds("co-1", Some(""), false, 1).is_err());
    assert!(accounts_bind(&vec!["x".repeat(5000)]).is_err());
}
