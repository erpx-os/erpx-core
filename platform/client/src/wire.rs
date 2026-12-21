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

pub fn data_envelope(body: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|error| error.to_string())?;
    root.get("data")
        .cloned()
        .ok_or_else(|| "missing data envelope".to_owned())
}

pub fn public_headers(headers: &[(String, String)], blocked: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| !blocked.iter().any(|seen| seen.eq_ignore_ascii_case(name)))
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
    let Ok(root) = serde_json::from_str::<Value>(body) else {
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
        public_headers, text_of, valid_command_key,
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
}
