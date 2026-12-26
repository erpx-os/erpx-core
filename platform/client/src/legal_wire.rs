use serde_json::Value;

use crate::Context;
use crate::wire::{escape, stale_record_header};

pub const SAFE_INT: i64 = 9_007_199_254_740_991;

const MAX_TEXT_BYTES: usize = 1024;
const MAX_SHARES: usize = 100;
const MAX_PINS: usize = 6;
const MAX_PIN_UNITS: usize = 240;

const SHARE_KEYS: [&str; 7] = [
    "checksum",
    "document_id",
    "expires_at",
    "id",
    "name",
    "user_id",
    "version",
];

const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub fn portal_url(base: &str, slug: &str, suffix: &str) -> String {
    format!("{}/api/legal-portal/{}{}", base, escape(slug), suffix)
}

pub fn enroll_url(base: &str) -> String {
    format!("{}/api/legal-portal/enroll", base)
}

pub fn scoped_headers(
    headers: &[(String, String)],
    context: Option<&Context>,
    user_id: Option<&str>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            !stale_record_header(name)
                && !name.eq_ignore_ascii_case("x-erpx-context-user")
                && !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    if let Some(context) = context {
        out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
        out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
        out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
        out.push((
            CTX_HEADERS[3].to_owned(),
            context.assignment_version().to_string(),
        ));
        if let Some(branch) = context.branch() {
            out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
        }
        if let Some(department) = context.department() {
            out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
        }
    }
    if let Some(user_id) = user_id {
        out.push(("x-erpx-context-user".to_owned(), user_id.to_owned()));
    }
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out
}

pub fn data_of(body: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
    root.get("data")
        .cloned()
        .ok_or_else(|| "missing data envelope".to_owned())
}

pub fn exact_keys(row: &Value, want: &[&str]) -> bool {
    let Some(object) = row.as_object() else {
        return false;
    };
    if object.len() != want.len() {
        return false;
    }
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    let mut want_sorted: Vec<&str> = want.to_vec();
    got.sort_unstable();
    want_sorted.sort_unstable();
    got == want_sorted
}

pub fn safe_int(value: &Value) -> Option<i64> {
    value.as_i64().filter(|number| number.abs() <= SAFE_INT)
}

pub fn bounded_text_value(value: &str, reject_control: bool) -> bool {
    !value.is_empty()
        && value.len() <= MAX_TEXT_BYTES
        && (!reject_control || !value.chars().any(char::is_control))
}

pub fn valid_command_scope(scope: &str) -> bool {
    scope.len() == 64
        && scope
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub fn snapshot_head(data: &Value, selected: Option<&str>) -> Option<String> {
    let object = data.as_object()?;
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    if !keys.iter().all(|key| {
        matches!(
            *key,
            "initial" | "initialDetail" | "preferences" | "commandScope"
        )
    }) || !keys.contains(&"initial")
        || !keys.contains(&"preferences")
        || !keys.contains(&"commandScope")
    {
        return None;
    }
    if keys.contains(&"initialDetail") != selected.is_some() {
        return None;
    }
    let scope = data.get("commandScope")?.as_str()?;
    valid_command_scope(scope).then(|| scope.to_owned())
}

pub struct ShareWire {
    pub id: String,
    pub document_id: String,
    pub expires_at: i64,
    pub user_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub checksum: String,
}

pub fn share_wire(row: &Value, reject_control: bool) -> Option<ShareWire> {
    if !exact_keys(row, &SHARE_KEYS) {
        return None;
    }
    let text = |key: &str| {
        row.get(key)?
            .as_str()
            .filter(|value| bounded_text_value(value, reject_control))
            .map(str::to_owned)
    };
    let user_id = match row.get("user_id")? {
        Value::Null => None,
        value => Some(
            value
                .as_str()
                .filter(|text| bounded_text_value(text, reject_control))?
                .to_owned(),
        ),
    };
    Some(ShareWire {
        id: text("id")?,
        document_id: text("document_id")?,
        expires_at: safe_int(row.get("expires_at")?).filter(|value| *value >= 1)?,
        user_id,
        name: text("name")?,
        version: safe_int(row.get("version")?).filter(|value| *value >= 0)?,
        checksum: text("checksum")?,
    })
}

pub fn shares_wire(data: &Value, reject_control: bool) -> Option<Vec<ShareWire>> {
    let rows = data.as_array()?;
    if rows.len() > MAX_SHARES {
        return None;
    }
    rows.iter()
        .map(|row| share_wire(row, reject_control))
        .collect()
}

pub struct PreferenceWire {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

pub fn preference_wire(data: &Value) -> Option<PreferenceWire> {
    if !exact_keys(data, &["pinnedIds", "version"]) {
        return None;
    }
    let version = safe_int(data.get("version")?).filter(|value| *value >= 0)?;
    let pinned_ids = match data.get("pinnedIds")? {
        Value::Null => None,
        Value::Array(rows) => {
            if rows.len() > MAX_PINS {
                return None;
            }
            let mut pins: Vec<String> = Vec::with_capacity(rows.len());
            for row in rows {
                let pin = row.as_str()?;
                if pin.encode_utf16().count() == 0
                    || pin.encode_utf16().count() > MAX_PIN_UNITS
                    || pins.iter().any(|seen| seen == pin)
                {
                    return None;
                }
                pins.push(pin.to_owned());
            }
            Some(pins)
        }
        _ => return None,
    };
    Some(PreferenceWire {
        pinned_ids,
        version,
    })
}

pub struct PurchaseWire {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

pub fn purchase_wire(value: &Value, reject_control: bool) -> Option<PurchaseWire> {
    if !exact_keys(value, &["history", "revision", "settleExisting"]) {
        return None;
    }
    Some(PurchaseWire {
        settle_existing: value.get("settleExisting")?.as_bool()?,
        history: value.get("history")?.as_bool()?,
        revision: value
            .get("revision")?
            .as_str()
            .filter(|text| bounded_text_value(text, reject_control))?
            .to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{
        SAFE_INT, bounded_text_value, data_of, enroll_url, exact_keys, portal_url, preference_wire,
        purchase_wire, safe_int, scoped_headers, share_wire, shares_wire, snapshot_head,
        valid_command_scope,
    };
    use crate::Context;
    use serde_json::json;

    fn values<'a>(out: &'a [(String, String)], want: &str) -> Vec<&'a str> {
        out.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(want))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
    }

    fn share_row() -> serde_json::Value {
        json!({
            "checksum": "sum",
            "document_id": "doc-1",
            "expires_at": 10,
            "id": "s1",
            "name": "Doc",
            "user_id": null,
            "version": 2
        })
    }

    #[test]
    fn urls_match_portal_shape() {
        assert_eq!(
            portal_url("https://x.test", "acme", "/s1"),
            "https://x.test/api/legal-portal/acme/s1"
        );
        assert_eq!(
            portal_url("https://x.test", "ac me", ""),
            "https://x.test/api/legal-portal/ac%20me"
        );
        assert_eq!(
            enroll_url("https://x.test"),
            "https://x.test/api/legal-portal/enroll"
        );
    }

    #[test]
    fn data_of_unwraps_envelope() {
        assert_eq!(data_of(r#"{"data":[1]}"#).unwrap(), json!([1]));
        assert_eq!(
            data_of(r#"{"other":1}"#),
            Err("missing data envelope".to_owned())
        );
        assert!(data_of("not json").is_err());
    }

    #[test]
    fn exact_keys_and_safe_int_bounds() {
        assert!(exact_keys(&json!({"b": 1, "a": 2}), &["a", "b"]));
        assert!(!exact_keys(&json!({"a": 2}), &["a", "b"]));
        assert!(!exact_keys(&json!({"a": 2, "b": 3, "c": 4}), &["a", "b"]));
        assert!(!exact_keys(&json!([1]), &["a"]));
        assert_eq!(safe_int(&json!(SAFE_INT)), Some(SAFE_INT));
        assert_eq!(safe_int(&json!(-SAFE_INT)), Some(-SAFE_INT));
        assert_eq!(safe_int(&json!(SAFE_INT + 1)), None);
        assert_eq!(safe_int(&json!(1.5)), None);
        assert_eq!(safe_int(&json!("3")), None);
    }

    #[test]
    fn bounded_text_flag_pins_control_difference() {
        assert!(bounded_text_value("abc", true));
        assert!(!bounded_text_value("a\u{0001}b", true));
        assert!(bounded_text_value("a\u{0001}b", false));
        assert!(!bounded_text_value("", false));
        assert!(!bounded_text_value(&"x".repeat(1025), false));
        assert!(bounded_text_value(&"x".repeat(1024), false));
    }

    #[test]
    fn command_scope_requires_lowercase_hex() {
        assert!(valid_command_scope(&"0".repeat(64)));
        assert!(valid_command_scope(&"a".repeat(64)));
        assert!(!valid_command_scope(&"A".repeat(64)));
        assert!(!valid_command_scope(&"0".repeat(63)));
        assert!(!valid_command_scope(&"g".repeat(64)));
    }

    #[test]
    fn share_wire_honors_strictness_and_field_rules() {
        let wire = share_wire(&share_row(), true).unwrap();
        assert_eq!(wire.id, "s1");
        assert_eq!(wire.user_id, None);
        assert_eq!(wire.expires_at, 10);
        let mut row = share_row();
        row["name"] = json!("a\u{0001}b");
        assert!(share_wire(&row, true).is_none());
        assert!(share_wire(&row, false).is_some());
        let mut row = share_row();
        row["user_id"] = json!(42);
        assert!(share_wire(&row, false).is_none());
        let mut row = share_row();
        row["user_id"] = json!("user-1");
        assert_eq!(
            share_wire(&row, true).unwrap().user_id,
            Some("user-1".to_owned())
        );
        let mut row = share_row();
        row["expires_at"] = json!(0);
        assert!(share_wire(&row, true).is_none());
        let mut row = share_row();
        row["version"] = json!(-1);
        assert!(share_wire(&row, true).is_none());
        let mut row = share_row();
        row["extra"] = json!(true);
        assert!(share_wire(&row, true).is_none());
    }

    #[test]
    fn shares_wire_caps_rows_and_rejects_non_arrays() {
        assert_eq!(shares_wire(&json!([]), true).unwrap().len(), 0);
        assert!(shares_wire(&json!({}), true).is_none());
        let many: Vec<_> = (0..101).map(|_| share_row()).collect();
        assert!(shares_wire(&json!(many), true).is_none());
    }

    #[test]
    fn preference_wire_pins_limits() {
        let wire = preference_wire(&json!({"pinnedIds": null, "version": 3})).unwrap();
        assert_eq!(wire.pinned_ids, None);
        assert_eq!(wire.version, 3);
        let wire = preference_wire(&json!({"pinnedIds": ["share:s1"], "version": 0})).unwrap();
        assert_eq!(wire.pinned_ids, Some(vec!["share:s1".to_owned()]));
        assert!(preference_wire(&json!({"pinnedIds": ["a", "a"], "version": 0})).is_none());
        assert!(preference_wire(&json!({"pinnedIds": [], "version": -1})).is_none());
        let seven: Vec<String> = (0..7).map(|index| format!("p{index}")).collect();
        assert!(preference_wire(&json!({"pinnedIds": seven, "version": 0})).is_none());
        assert!(preference_wire(&json!({"pinnedIds": [""], "version": 0})).is_none());
        let long = "x".repeat(241);
        assert!(preference_wire(&json!({"pinnedIds": [long], "version": 0})).is_none());
        assert!(preference_wire(&json!({"pinnedIds": [], "version": 0, "x": 1})).is_none());
    }

    #[test]
    fn purchase_wire_honors_strictness() {
        let wire = purchase_wire(
            &json!({"history": true, "revision": "r1", "settleExisting": false}),
            true,
        )
        .unwrap();
        assert!(wire.history);
        assert!(!wire.settle_existing);
        assert_eq!(wire.revision, "r1");
        assert!(
            purchase_wire(
                &json!({"history": true, "revision": "r\u{0001}1", "settleExisting": false}),
                true,
            )
            .is_none()
        );
        assert!(
            purchase_wire(
                &json!({"history": true, "revision": "r\u{0001}1", "settleExisting": false}),
                false,
            )
            .is_some()
        );
        assert!(purchase_wire(&json!({"history": true, "revision": "r1"}), true).is_none());
    }

    #[test]
    fn snapshot_head_pins_container_rules() {
        let scope = "0".repeat(64);
        let plain = json!({
            "commandScope": scope.clone(),
            "initial": [],
            "preferences": {"pinnedIds": null, "version": 0}
        });
        assert_eq!(snapshot_head(&plain, None), Some(scope.clone()));
        assert_eq!(snapshot_head(&plain, Some("s1")), None);
        let mut detailed = plain.clone();
        detailed["initialDetail"] = json!({});
        assert_eq!(snapshot_head(&detailed, None), None);
        assert_eq!(snapshot_head(&detailed, Some("s1")), Some(scope.clone()));
        let mut bad_scope = plain.clone();
        bad_scope["commandScope"] = json!("A".repeat(64));
        assert_eq!(snapshot_head(&bad_scope, None), None);
        let mut numeric_scope = plain.clone();
        numeric_scope["commandScope"] = json!(7);
        assert_eq!(snapshot_head(&numeric_scope, None), None);
        let mut extra = plain.clone();
        extra["other"] = json!(true);
        assert_eq!(snapshot_head(&extra, None), None);
        let mut missing = plain.clone();
        missing.as_object_mut().unwrap().remove("initial");
        assert_eq!(snapshot_head(&missing, None), None);
    }

    #[test]
    fn scoped_headers_replaces_context_and_user() {
        let context = Context::new("c1", "a1", 3, 2, Some("main".to_owned()), None)
            .unwrap()
            .with_module("sales");
        let headers = vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-context-user".to_owned(), "old".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        let out = scoped_headers(&headers, Some(&context), Some("user-1"));
        assert!(
            out.iter()
                .any(|(name, value)| name == "x-erpx-context-company" && value == "c1")
        );
        assert!(
            !out.iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-module"))
        );
        assert_eq!(
            out.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["user-1"]
        );
        assert!(
            out.iter()
                .any(|(name, value)| name == "accept" && value == "application/json")
        );
        assert!(
            out.iter()
                .any(|(name, value)| name == "x-custom" && value == "kept")
        );
        let with_accept = vec![("accept".to_owned(), "text/plain".to_owned())];
        let out = scoped_headers(&with_accept, None, None);
        assert_eq!(
            out.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("accept"))
                .count(),
            1
        );
    }

    #[test]
    fn scoped_headers_rejects_stale_user() {
        let context =
            Context::new("c1", "a1", 3, 2, Some("main".to_owned()), None).unwrap();
        let headers = vec![
            ("X-ERPX-CONTEXT-USER".to_owned(), "stale-1".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-2".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        assert_eq!(
            values(&scoped_headers(&headers, Some(&context), None), "x-erpx-context-user"),
            Vec::<&str>::new()
        );
        assert_eq!(
            values(&scoped_headers(&headers, None, None), "x-erpx-context-user"),
            Vec::<&str>::new()
        );
        assert_eq!(
            values(&scoped_headers(&headers, Some(&context), Some("user-9")), "x-erpx-context-user"),
            vec!["user-9"]
        );
        assert!(
            scoped_headers(&headers, None, None)
                .iter()
                .any(|(name, value)| name == "x-custom" && value == "kept")
        );
    }

    #[test]
    fn scoped_headers_strips_stale_record_on_context_switch() {
        let first =
            Context::new("c1", "a1", 3, 2, Some("main".to_owned()), None).unwrap();
        let second = Context::new("c2", "a2", 4, 1, None, None).unwrap();
        let headers = vec![
            ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
            ("Authorization".to_owned(), "Bearer intentional".to_owned()),
            ("Cookie".to_owned(), "session=kept".to_owned()),
            ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
            ("X-ErPx-CoNtExT-ReCoRd".to_owned(), "stale-3".to_owned()),
            ("x-custom".to_owned(), "kept".to_owned()),
        ];
        let held = scoped_headers(&headers, Some(&first), Some("user-1"));
        assert_eq!(values(&held, "x-erpx-context-record"), Vec::<&str>::new());
        assert_eq!(values(&held, "Authorization"), vec!["Bearer intentional"]);
        assert_eq!(values(&held, "Cookie"), vec!["session=kept"]);
        assert_eq!(values(&held, "x-erpx-context-company"), vec!["c1"]);
        assert_eq!(values(&held, "x-custom"), vec!["kept"]);
        assert_eq!(
            values(&scoped_headers(&headers, None, None), "x-erpx-context-record"),
            Vec::<&str>::new()
        );
        let switched = scoped_headers(&held, Some(&second), Some("user-2"));
        assert_eq!(values(&switched, "x-erpx-context-record"), Vec::<&str>::new());
        assert_eq!(values(&switched, "x-erpx-context-company"), vec!["c2"]);
        assert_eq!(values(&switched, "x-erpx-context-user"), vec!["user-2"]);
        assert_eq!(values(&switched, "x-erpx-workspace-branch"), Vec::<&str>::new());
        assert_eq!(values(&switched, "Authorization"), vec!["Bearer intentional"]);
        assert_eq!(values(&switched, "Cookie"), vec!["session=kept"]);
    }
}
