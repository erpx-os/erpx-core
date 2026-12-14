//! Shared positional plan representation for caller-unit Commercial writes.
//! The owner adapter supplies fixed SQL; the caller executes each statement on
//! its already-open transaction. No SQL is accepted from the wire.
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize)]
pub struct PlannedSql {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Convert positional `$n` owner SQL into driver `?` placeholders, expanding
/// repeated parameters in occurrence order.
pub fn planned(sql: &str, values: &[Value]) -> PlannedSql {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut expanded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'$' {
            let mut end = index + 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > index + 1 {
                let number = std::str::from_utf8(&bytes[index + 1..end])
                    .ok()
                    .and_then(|text| text.parse::<usize>().ok())
                    .unwrap_or(0);
                if number > 0 && number <= values.len() {
                    out.push('?');
                    expanded.push(values[number - 1].clone());
                    index = end;
                    continue;
                }
            }
        }
        out.push(bytes[index] as char);
        index += 1;
    }
    PlannedSql {
        sql: out,
        values: expanded,
    }
}

pub fn hash_identity(identity: &str) -> String {
    format!("{:x}", Sha256::digest(identity.as_bytes()))
}
