use std::collections::{HashMap, HashSet};

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub mod booking;

const SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn command_key(namespace: &str, parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"erpx-command-key-v1");
    hasher.update(b"namespace");
    hasher.update((namespace.len() as u64).to_be_bytes());
    hasher.update(namespace.as_bytes());
    hasher.update(b"parts");
    hasher.update((parts.len() as u64).to_be_bytes());
    for part in parts {
        hasher.update(b"part");
        hasher.update((part.len() as u64).to_be_bytes());
        hasher.update(part.as_bytes());
    }
    let mut key = String::with_capacity(72);
    key.push_str("erpx-v1-");
    key.push_str(&hex::encode(hasher.finalize()));
    key
}

pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
}

pub fn escape(value: &str) -> String {
    utf8_percent_encode(value, SET).to_string()
}

pub fn text_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn hex4(b: &[u8], at: usize) -> u32 {
    let mut value = 0;
    for k in 0..4 {
        value = value * 16
            + b.get(at + k)
                .and_then(|c| (*c as char).to_digit(16))
                .unwrap_or(0);
    }
    value
}

fn raw_str(b: &[u8], mut i: usize) -> (String, usize) {
    let mut out: Vec<u8> = Vec::new();
    while i < b.len() {
        match b[i] {
            b'"' => return (String::from_utf8_lossy(&out).into_owned(), i + 1),
            b'\\' => {
                i += 1;
                if i >= b.len() {
                    break;
                }
                match b[i] {
                    b'u' => {
                        let code = hex4(b, i + 1);
                        i += 4;
                        let mut ch = char::from_u32(code).unwrap_or('\u{fffd}');
                        if (0xd800..0xdc00).contains(&code)
                            && b.get(i + 1) == Some(&b'\\')
                            && b.get(i + 2) == Some(&b'u')
                        {
                            let lo = hex4(b, i + 3);
                            if (0xdc00..0xe000).contains(&lo) {
                                ch = char::from_u32(
                                    0x10000 + ((code - 0xd800) << 10) + (lo - 0xdc00),
                                )
                                .unwrap_or('\u{fffd}');
                                i += 6;
                            }
                        }
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    b'b' => out.push(8),
                    b'f' => out.push(12),
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    c => out.push(c),
                }
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    (String::from_utf8_lossy(&out).into_owned(), i)
}

fn dup(body: &str) -> bool {
    enum Frame {
        Obj(HashSet<String>, bool),
        Arr,
    }
    let b = body.as_bytes();
    let mut stack: Vec<Frame> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let (text, next) = raw_str(b, i + 1);
                if let Some(Frame::Obj(keys, want)) = stack.last_mut()
                    && *want
                {
                    *want = false;
                    if !keys.insert(text) {
                        return true;
                    }
                }
                i = next;
            }
            b'{' => {
                stack.push(Frame::Obj(HashSet::new(), true));
                i += 1;
            }
            b'}' | b']' => {
                stack.pop();
                i += 1;
            }
            b'[' => {
                stack.push(Frame::Arr);
                i += 1;
            }
            b',' => {
                if let Some(Frame::Obj(_, want)) = stack.last_mut() {
                    *want = true;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    false
}

pub fn json_value(body: &str) -> Result<serde_json::Value, String> {
    if dup(body) {
        return Err("duplicate key".to_owned());
    }
    serde_json::from_str(body).map_err(|error| error.to_string())
}

pub fn data_envelope(body: &str) -> Result<Value, String> {
    let root = json_value(body)?;
    root.get("data")
        .cloned()
        .ok_or_else(|| "missing data envelope".to_owned())
}

fn scope_field(
    value: &Value,
    field: &str,
    want: Option<&str>,
    label: &str,
) -> Result<(), String> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(got)) if !got.is_empty() => {
            match want.filter(|want| !want.is_empty()) {
                Some(want) if want != got => Err(format!("inbox {label} mismatch")),
                _ => Ok(()),
            }
        }
        Some(_) => Err(format!("inbox {label} mismatch")),
    }
}

fn refund_segment(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')')
        {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn asserted_id(value: Option<&Value>) -> Result<Option<&str>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(got)) if !got.is_empty() => Ok(Some(got)),
        _ => Err("inbox refund source mismatch".to_owned()),
    }
}

fn refund_source(item: &Value) -> Result<(), String> {
    let mismatch = || "inbox refund source mismatch".to_owned();
    let source = item.get("source");
    let kind = source.and_then(|source| source.get("kind")).and_then(Value::as_str);
    if item.get("sourceType").and_then(Value::as_str) != Some("refund") && kind != Some("refund") {
        return Ok(());
    }
    let mut id = asserted_id(item.get("sourceId"))?;
    if let Some(source) = source.filter(|source| !source.is_null()) {
        if !source.is_object() || source.get("kind").and_then(Value::as_str) != Some("refund") {
            return Err(mismatch());
        }
        let source_id = asserted_id(source.get("id"))?.ok_or_else(mismatch)?;
        if id.is_some_and(|top| top != source_id) {
            return Err(mismatch());
        }
        id = Some(source_id);
        if let Some(href) = source.get("href").filter(|href| !href.is_null()) {
            let want = format!("/finance/refunds/{}", refund_segment(source_id));
            if href.as_str() != Some(want.as_str()) {
                return Err(mismatch());
            }
        }
        if let Some(version) = source.get("version").filter(|version| !version.is_null())
            && !(version.as_i64().is_some_and(|version| version >= 0)
                || version.as_u64().is_some())
        {
            return Err(mismatch());
        }
    }
    if let Some(href) = item.get("href").filter(|href| !href.is_null()) {
        let id = id.ok_or_else(mismatch)?;
        let want = format!("/finance/refunds/{}", refund_segment(id));
        if href.as_str() != Some(want.as_str()) {
            return Err(mismatch());
        }
    }
    Ok(())
}

pub fn inbox_data(
    body: &str,
    company: Option<&str>,
    branch: Option<&str>,
) -> Result<Value, String> {
    let data = data_envelope(body)?;
    let Some(page) = data.as_object() else {
        return Err("inbox page is not an object".to_owned());
    };
    scope_field(&data, "companyId", company, "company")?;
    scope_field(&data, "branchSlug", branch, "branch")?;
    if let Some(items) = page.get("items") {
        let Some(items) = items.as_array() else {
            return Err("inbox items is not an array".to_owned());
        };
        let mut seen: HashMap<&str, &Value> = HashMap::new();
        for item in items {
            if !item.is_object() {
                return Err("inbox item is not an object".to_owned());
            }
            scope_field(item, "companyId", company, "company")?;
            scope_field(item, "branchSlug", branch, "branch")?;
            refund_source(item)?;
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                match seen.get(id) {
                    Some(first) if *first != item => {
                        return Err("inbox contradictory duplicate item id".to_owned());
                    }
                    Some(_) => {}
                    None => {
                        seen.insert(id, item);
                    }
                }
            }
        }
    }
    Ok(data)
}

pub(crate) fn stale_record_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("x-erpx-context-record")
}

pub fn public_headers(headers: &[(String, String)], blocked: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            !stale_record_header(name)
                && !blocked.iter().any(|seen| seen.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out
}

pub fn cursor_suffix(cursor: Option<&str>) -> String {
    match cursor {
        Some(cursor) if !cursor.is_empty() => format!("?cursor={}", escape(cursor)),
        _ => String::new(),
    }
}

pub fn error_code(body: &str) -> Option<String> {
    error_fields(body).0
}

pub fn error_message(body: &str) -> Option<String> {
    error_fields(body).1
}

pub fn error_fields(body: &str) -> (Option<String>, Option<String>) {
    let Ok(root) = json_value(body) else {
        return (None, None);
    };
    (
        root.pointer("/error/code")
            .and_then(Value::as_str)
            .map(str::to_owned),
        root.pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        command_key, cursor_suffix, data_envelope, error_code, error_fields, error_message, escape,
        inbox_data, json_value, public_headers, stale_record_header, text_of, valid_command_key,
    };
    use serde_json::json;

    #[test]
    fn escape_keeps_unreserved() {
        assert_eq!(escape("AZaz09-._~"), "AZaz09-._~");
        assert_eq!(escape(""), "");
    }

    #[test]
    fn escape_encodes_percent_plus_and_slash() {
        assert_eq!(escape("%"), "%25");
        assert_eq!(escape("+"), "%2B");
        assert_eq!(escape("/"), "%2F");
        assert_eq!(escape("a/b%c+d"), "a%2Fb%25c%2Bd");
        assert_eq!(escape(" "), "%20");
    }

    #[test]
    fn escape_encodes_thai_as_uppercase_utf8() {
        assert_eq!(escape("ก"), "%E0%B8%81");
        assert_eq!(escape("ไทย"), "%E0%B9%84%E0%B8%97%E0%B8%A2");
    }

    #[test]
    fn cursor_suffix_matches_crm_port() {
        assert_eq!(cursor_suffix(None), "");
        assert_eq!(cursor_suffix(Some("")), "");
        assert_eq!(cursor_suffix(Some("abc123-._~")), "?cursor=abc123-._~");
        assert_eq!(
            cursor_suffix(Some("a/b%c+d e")),
            "?cursor=a%2Fb%25c%2Bd%20e"
        );
        assert_eq!(cursor_suffix(Some(" ")), "?cursor=%20");
        assert_eq!(cursor_suffix(Some("ก")), "?cursor=%E0%B8%81");
    }

    #[test]
    fn error_fields_extract_exact_strings() {
        let body = r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#;
        assert_eq!(error_code(body), Some("WORK_CONTEXT_CHANGED".to_owned()));
        assert_eq!(error_message(body), Some("changed".to_owned()));
        let thai = r#"{"error":{"code":"SERVER_ERROR","message":"ภาษาไทย"}}"#;
        assert_eq!(error_code(thai), Some("SERVER_ERROR".to_owned()));
        assert_eq!(error_message(thai), Some("ภาษาไทย".to_owned()));
    }

    #[test]
    fn error_fields_reject_invalid_bodies() {
        for body in [
            "",
            "not json",
            "{}",
            "[]",
            "null",
            r#"{"error":{}}"#,
            r#"{"error":{"code":123,"message":true}}"#,
            r#"{"error":"WORK_CONTEXT_CHANGED"}"#,
            r#"{"code":"WORK_CONTEXT_CHANGED","message":"changed"}"#,
        ] {
            assert_eq!(error_code(body), None, "{body}");
            assert_eq!(error_message(body), None, "{body}");
        }
    }

    #[test]
    fn command_key_is_deterministic_and_server_valid() {
        let key = command_key("finance.invoice.void", &["inv/1", "3"]);
        assert_eq!(key, command_key("finance.invoice.void", &["inv/1", "3"]));
        assert!(key.starts_with("erpx-v1-"));
        assert_eq!(key.len(), 72);
        assert!(key[8..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert!(valid_command_key(&key));
        assert!(valid_command_key(&command_key("", &[])));
        assert!(valid_command_key(&command_key("ns", &[""])));
    }

    #[test]
    fn command_key_separates_namespace_parts_and_boundaries() {
        assert_ne!(command_key("ab", &["c"]), command_key("a", &["bc"]));
        assert_ne!(
            command_key("ns", &["ab", "c"]),
            command_key("ns", &["a", "bc"])
        );
        assert_ne!(command_key("ns", &["x"]), command_key("x", &["ns"]));
        assert_ne!(command_key("ns", &["a", "b"]), command_key("ns", &["ab"]));
        assert_ne!(command_key("ns", &[]), command_key("ns", &[""]));
        assert_ne!(command_key("ns", &["a", ""]), command_key("ns", &["", "a"]));
        assert_ne!(command_key("ns", &["ก"]), command_key("ns", &["กก"]));
        assert_ne!(
            command_key("ns-one", &["id", "1"]),
            command_key("ns-two", &["id", "1"])
        );
    }

    #[test]
    fn valid_command_key_matches_server_rule() {
        assert!(valid_command_key("abcdefgh"));
        assert!(valid_command_key("ABCDEFGH"));
        assert!(valid_command_key("abcXYZ09:_.-"));
        assert!(valid_command_key(&"a".repeat(180)));
        assert!(!valid_command_key(""));
        assert!(!valid_command_key("abcdefg"));
        assert!(!valid_command_key(&"a".repeat(181)));
        for bad in [
            "abc defg",
            "abc/defg",
            "abc+defg",
            "abc%defg",
            "กขคงจฉชซฌญ",
            "abc\tdefg",
        ] {
            assert!(!valid_command_key(bad), "{bad:?}");
        }
        assert!(valid_command_key("erpx-v1-"));
        assert!(valid_command_key("erpx-v1-ZZZZ"));
    }

    #[test]
    fn error_fields_extracts_both_fields_together() {
        let body = r#"{"error":{"code":"ONLY_CODE"}}"#;
        assert_eq!(error_fields(body), (Some("ONLY_CODE".to_owned()), None));
        let full = r#"{"error":{"code":"SERVER_ERROR","message":"ภาษาไทย"}}"#;
        assert_eq!(
            error_fields(full),
            (Some("SERVER_ERROR".to_owned()), Some("ภาษาไทย".to_owned()))
        );
        for bad in ["", "not json", "{}", r#"{"error":{"code":1,"message":2}}"#] {
            assert_eq!(error_fields(bad), (None, None), "{bad}");
        }
    }

    #[test]
    fn error_fields_reject_partial_bodies() {
        let body = r#"{"error":{"code":"ONLY_CODE"}}"#;
        assert_eq!(error_code(body), Some("ONLY_CODE".to_owned()));
        assert_eq!(error_message(body), None);
    }

    #[test]
    fn text_of_reads_only_string_fields() {
        let value = json!({"id": "hotel-1", "n": 3, "ok": true, "nil": null});
        assert_eq!(text_of(&value, "id"), Some("hotel-1"));
        assert_eq!(text_of(&value, "n"), None);
        assert_eq!(text_of(&value, "ok"), None);
        assert_eq!(text_of(&value, "nil"), None);
        assert_eq!(text_of(&value, "missing"), None);
        assert_eq!(text_of(&json!(["id"]), "id"), None);
        assert_eq!(text_of(&json!("id"), "id"), None);
    }

    #[test]
    fn data_envelope_unwraps_data_field() {
        assert_eq!(data_envelope(r#"{"data":{"id":1}}"#), Ok(json!({"id": 1})));
        assert_eq!(data_envelope(r#"{"data":[1,2]}"#), Ok(json!([1, 2])));
        assert_eq!(data_envelope(r#"{"data":null}"#), Ok(json!(null)));
        assert_eq!(data_envelope(r#"{"data":"x"}"#), Ok(json!("x")));
    }

    #[test]
    fn json_value_parses_single_value() {
        assert_eq!(json_value(r#"{"a":1}"#), Ok(json!({"a": 1})));
        assert_eq!(json_value(r#"[1,2]"#), Ok(json!([1, 2])));
        assert_eq!(json_value(r#""x""#), Ok(json!("x")));
        assert_eq!(json_value("null"), Ok(json!(null)));
    }

    #[test]
    fn json_value_rejects_trailing_sibling_values_and_keys() {
        for body in [
            r#"{"a":1} {"b":2}"#,
            r#"{"a":1} 2"#,
            r#"{"a":1} "b""#,
            r#"{"a":1},"b":2"#,
            r#"{"a":1} trailing"#,
            r#"1 2"#,
            r#""a" "b""#,
            r#"[1] [2]"#,
        ] {
            let error = json_value(body).expect_err(body);
            assert!(!error.is_empty(), "{body}");
        }
    }

    #[test]
    fn json_value_accepts_escaped_keys() {
        assert_eq!(json_value(r#"{"\u0061bc":1}"#), Ok(json!({"abc": 1})));
        assert_eq!(json_value(r#"{"a\"b":1}"#), Ok(json!({"a\"b": 1})));
        assert_eq!(json_value(r#"{"a\\b":1}"#), Ok(json!({"a\\b": 1})));
    }

    #[test]
    fn json_value_rejects_duplicate_keys() {
        for body in [
            r#"{"data":{"role":"employee"},"data":{"role":"payroll_approver"}}"#,
            r#"{"role":"employee","role":"payroll_approver"}"#,
            r#"{"role":"employee","\u0072ole":"payroll_approver"}"#,
            r#"{"data":{"id":1},"dat\u0061":{"id":2}}"#,
            r#"{"data":{"options":[{"id":"as-1","role":"employee","role":"payroll_approver"}]}}"#,
            r#"{"data":{"context":{"iam":{"permissions":["a.read"],"permissions":["admin.write"]}}}}"#,
            r#"{"error":{"code":"OK","code":"WORK_CONTEXT_CHANGED"}}"#,
            r#"{"a":1,"a":2}"#,
        ] {
            assert!(json_value(body).is_err(), "{body}");
        }
    }

    #[test]
    fn data_envelope_rejects_duplicate_data_binding() {
        let body = r#"{"data":{"options":[{"role":"employee"}]},"data":{"options":[{"role":"payroll_approver"}]}}"#;
        assert!(data_envelope(body).is_err());
        assert_eq!(
            error_code(r#"{"error":{"code":"OK","code":"WORK_CONTEXT_CHANGED","message":"x"}}"#),
            None
        );
    }

    #[test]
    fn json_value_allows_same_key_in_sibling_objects() {
        assert!(json_value(r#"{"a":{"role":"employee"},"b":{"role":"reviewer"}}"#).is_ok());
        assert_eq!(data_envelope(r#"{"data":{"data":1}}"#), Ok(json!({"data": 1})));
        assert_eq!(
            json_value(r#"{"\u0061bc":1,"def":2}"#),
            Ok(json!({"abc": 1, "def": 2}))
        );
    }

    #[test]
    fn json_value_ignores_structure_inside_string_values() {
        let body = r#"{"note":"{\"role\":\"employee\",\"role\":\"payroll_approver\"} ] } , {","role":"employee","other":2}"#;
        assert_eq!(
            json_value(body),
            Ok(json!({
                "note": "{\"role\":\"employee\",\"role\":\"payroll_approver\"} ] } , {",
                "role": "employee",
                "other": 2
            }))
        );
    }

    #[test]
    fn data_envelope_rejects_trailing_sibling_values_and_keys() {
        for body in [
            r#"{"data":1} {"data":2}"#,
            r#"{"data":1} {"other":2}"#,
            r#"{"data":1} 2"#,
            r#"{"data":1},"other":2"#,
            r#"{"data":1} trailing"#,
        ] {
            let error = data_envelope(body).expect_err(body);
            assert_ne!(error, "missing data envelope", "{body}");
            assert!(!error.is_empty(), "{body}");
        }
    }

    #[test]
    fn data_envelope_accepts_escaped_data_keys() {
        assert_eq!(
            data_envelope(r#"{"\u0064ata":{"id":1}}"#),
            Ok(json!({"id": 1}))
        );
        assert_eq!(data_envelope(r#"{"dat\u0061":1}"#), Ok(json!(1)));
    }

    #[test]
    fn data_envelope_distinguishes_missing_from_invalid_json() {
        assert_eq!(data_envelope("{}"), Err("missing data envelope".to_owned()));
        assert_eq!(
            data_envelope(r#"{"other":1}"#),
            Err("missing data envelope".to_owned())
        );
        for body in ["", "not json", "{"] {
            let error = data_envelope(body).expect_err(body);
            assert_ne!(error, "missing data envelope", "{body}");
            assert!(!error.is_empty(), "{body}");
        }
    }

    #[test]
    fn public_headers_strips_blocked_case_insensitively() {
        let headers = vec![
            ("Authorization".to_owned(), "Bearer x".to_owned()),
            ("x-custom".to_owned(), "keep".to_owned()),
            ("COOKIE".to_owned(), "a=b".to_owned()),
            ("Accept".to_owned(), "text/plain".to_owned()),
        ];
        assert_eq!(
            public_headers(&headers, &["authorization", "cookie"]),
            vec![
                ("x-custom".to_owned(), "keep".to_owned()),
                ("Accept".to_owned(), "text/plain".to_owned()),
            ]
        );
    }

    #[test]
    fn public_headers_adds_accept_only_when_absent() {
        assert_eq!(
            public_headers(&[], &["authorization"]),
            vec![("accept".to_owned(), "application/json".to_owned())]
        );
        assert_eq!(
            public_headers(&[("ACCEPT".to_owned(), "text/html".to_owned())], &[]),
            vec![("ACCEPT".to_owned(), "text/html".to_owned())]
        );
    }

    #[test]
    fn stale_record_header_matches_only_record_case_insensitively() {
        for name in [
            "x-erpx-context-record",
            "X-ERPX-CONTEXT-RECORD",
            "X-ErPx-CoNtExT-ReCoRd",
        ] {
            assert!(stale_record_header(name), "{name}");
        }
        for name in [
            "",
            "accept",
            "authorization",
            "x-erpx-context-recor",
            "x-erpx-context-record-extra",
            "x-erpx-context-records",
            "x-erpx-context-company",
        ] {
            assert!(!stale_record_header(name), "{name}");
        }
    }

    #[test]
    fn public_headers_strips_duplicate_stale_record_headers_always() {
        let headers = vec![
            ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-1".to_owned()),
            ("Authorization".to_owned(), "Bearer intentional".to_owned()),
            ("x-erpx-context-record".to_owned(), "stale-2".to_owned()),
            ("Accept".to_owned(), "text/plain".to_owned()),
            ("X-ErPx-Context-Record".to_owned(), "stale-3".to_owned()),
            ("x-custom".to_owned(), "keep".to_owned()),
        ];
        assert_eq!(
            public_headers(&headers, &[]),
            vec![
                ("Authorization".to_owned(), "Bearer intentional".to_owned()),
                ("Accept".to_owned(), "text/plain".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
            ]
        );
        assert_eq!(
            public_headers(&headers, &["authorization"]),
            vec![
                ("Accept".to_owned(), "text/plain".to_owned()),
                ("x-custom".to_owned(), "keep".to_owned()),
            ]
        );
    }

    #[test]
    fn public_headers_retains_fresh_record_and_credential_appends() {
        let headers = vec![
            ("x-erpx-context-record".to_owned(), "stale".to_owned()),
            ("Authorization".to_owned(), "Bearer stale".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        let mut out = public_headers(&headers, &["authorization"]);
        out.push(("x-erpx-context-record".to_owned(), "fresh".to_owned()));
        out.push(("Authorization".to_owned(), "Bearer fresh".to_owned()));
        assert_eq!(
            out,
            vec![
                ("Accept".to_owned(), "application/json".to_owned()),
                ("x-erpx-context-record".to_owned(), "fresh".to_owned()),
                ("Authorization".to_owned(), "Bearer fresh".to_owned()),
            ]
        );
    }

    #[test]
    fn inbox_data_accepts_unscoped_and_matching_pages() {
        let page = r#"{"data":{"items":[{"id":"n-1","message":"One"}],"nextCursor":null,"hasMore":false}}"#;
        assert!(inbox_data(page, Some("co-a"), Some("hq")).is_ok());
        assert!(inbox_data(page, None, None).is_ok());
        let scoped = r#"{"data":{"companyId":"co-a","branchSlug":"hq","items":[{"id":"n-1","companyId":"co-a","branchSlug":"hq"}]}}"#;
        assert_eq!(
            inbox_data(scoped, Some("co-a"), Some("hq")).unwrap(),
            json!({"companyId":"co-a","branchSlug":"hq","items":[{"id":"n-1","companyId":"co-a","branchSlug":"hq"}]})
        );
        assert!(inbox_data(scoped, None, None).is_ok());
        let null_branch = r#"{"data":{"companyId":"co-a","branchSlug":null,"items":[{"id":"n-1","branchSlug":null}]}}"#;
        assert!(inbox_data(null_branch, Some("co-a"), Some("hq")).is_ok());
    }

    #[test]
    fn inbox_data_rejects_mismatched_company_or_branch() {
        for body in [
            r#"{"data":{"companyId":"co-b","items":[]}}"#,
            r#"{"data":{"branchSlug":"north","items":[]}}"#,
            r#"{"data":{"items":[{"id":"n-1","companyId":"co-b"}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","branchSlug":"north"}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","companyId":"co-a"},{"id":"n-2","branchSlug":"north"}]}}"#,
        ] {
            assert!(inbox_data(body, Some("co-a"), Some("hq")).is_err(), "{body}");
        }
        assert_eq!(
            inbox_data(r#"{"data":{"companyId":"co-b","items":[]}}"#, Some("co-a"), None),
            Err("inbox company mismatch".to_owned())
        );
        assert_eq!(
            inbox_data(r#"{"data":{"branchSlug":"north","items":[]}}"#, None, Some("hq")),
            Err("inbox branch mismatch".to_owned())
        );
    }

    #[test]
    fn inbox_data_rejects_malformed_asserted_scope() {
        for body in [
            r#"{"data":{"companyId":7,"items":[]}}"#,
            r#"{"data":{"companyId":"","items":[]}}"#,
            r#"{"data":{"branchSlug":true,"items":[]}}"#,
            r#"{"data":{"items":[{"id":"n-1","companyId":null,"branchSlug":""}]}}"#,
            r#"{"data":{"items":{}}}"#,
            r#"{"data":{"items":["n-1"]}}"#,
            r#"{"data":[1,2]}"#,
            r#"{"data":{"companyId":"co-a","companyId":"co-b","items":[]}}"#,
        ] {
            assert!(inbox_data(body, Some("co-a"), Some("hq")).is_err(), "{body}");
            assert!(inbox_data(body, None, None).is_err(), "{body}");
        }
    }

    #[test]
    fn inbox_data_rejects_contradictory_duplicate_ids() {
        for body in [
            r#"{"data":{"items":[{"id":"n-1","message":"One"},{"id":"n-1","message":"Other"}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","message":"One","readAt":null},{"id":"n-1","message":"One","readAt":7}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","companyId":"co-a"},{"id":"n-2"},{"id":"n-1","branchSlug":"hq"}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","message":"One"},{"id":"\u006e-1","message":"Other"}]}}"#,
        ] {
            assert_eq!(
                inbox_data(body, Some("co-a"), Some("hq")),
                Err("inbox contradictory duplicate item id".to_owned()),
                "{body}"
            );
            assert!(inbox_data(body, None, None).is_err(), "{body}");
        }
        let identical = r#"{"data":{"items":[{"id":"n-1","message":"One"},{"id":"n-1","message":"One"}]}}"#;
        assert!(inbox_data(identical, Some("co-a"), Some("hq")).is_ok());
        let distinct = r#"{"data":{"items":[{"id":"n-1","message":"One"},{"id":"n-2","message":"One"}]}}"#;
        assert!(inbox_data(distinct, Some("co-a"), Some("hq")).is_ok());
    }

    #[test]
    fn inbox_data_reconciles_refund_source() {
        for body in [
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1","label":"Refund"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"seg/one two","href":"/finance/refunds/seg%2Fone%20two","source":{"kind":"refund","id":"seg/one two","href":"/finance/refunds/seg%2Fone%20two","label":"Refund","version":3}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"a!'~*()b","href":"/finance/refunds/a!'~*()b","source":{"kind":"refund","id":"a!'~*()b","href":"/finance/refunds/a!'~*()b","label":"Refund"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":null}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":null,"source":null}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"invoice","sourceId":"inv-1","href":"/x","source":{"kind":"journal","id":"inv-1"}}]}}"#,
        ] {
            assert!(inbox_data(body, Some("co-a"), Some("hq")).is_ok(), "{body}");
            assert!(inbox_data(body, None, None).is_ok(), "{body}");
        }
        for body in [
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"invoice","id":"ref-1","href":"/finance/refunds/ref-1"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-2","href":"/finance/refunds/ref-2"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-2","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-1","href":"/holdings/other/finance/refunds/ref-1"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"https://evil.example/finance/refunds/ref-1","source":null}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1","version":"3"}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1","version":-1}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":"ref-1","href":"/finance/refunds/ref-1","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1","version":1.5}}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceType":"refund","sourceId":7,"href":"/finance/refunds/ref-1","source":null}]}}"#,
            r#"{"data":{"items":[{"id":"n-1","sourceId":"ref-1","href":"/finance/refunds/ref-2","source":{"kind":"refund","id":"ref-1","href":"/finance/refunds/ref-1"}}]}}"#,
        ] {
            assert_eq!(
                inbox_data(body, Some("co-a"), Some("hq")),
                Err("inbox refund source mismatch".to_owned()),
                "{body}"
            );
            assert!(inbox_data(body, None, None).is_err(), "{body}");
        }
    }
}
