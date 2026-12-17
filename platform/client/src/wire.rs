use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;
use sha2::{Digest, Sha256};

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
        command_key, cursor_suffix, error_code, error_fields, error_message, escape,
        valid_command_key,
    };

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
}
