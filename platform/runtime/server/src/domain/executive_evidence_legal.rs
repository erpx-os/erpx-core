//! Pure domain for Executive evidence Wave-1 F2 Legal search/read.
//!
//! Mirrors the retained TS truth: `legalMetrics`/`legalProviderId`
//! (`domain/executive/evidence.ts:41-43`), `commonFilters` (`:93`),
//! `legalQuerySchema` (`:105`), `filtersSchema`
//! (`platform/runtime/ui/.../canvas-domain.ts:31-34`),
//! `legalEvidenceCursor`/`encodeLegalEvidenceCursor` (`evidence.ts:215-230`)
//! and the `queryHash` inputs of `searchLegalEvidence`/`readLegalEvidence`
//! (`application/executive/evidence.ts:908,947`). No IO.
use base64::{
    Engine,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const LEGAL_PROVIDER_ID: &str = "legal-obligations-holds";
pub const OBLIGATIONS_METRIC: &str = "active-legal-obligations";
pub const HOLDS_METRIC: &str = "active-legal-holds";
pub const LEGAL_METRICS: [&str; 2] = [OBLIGATIONS_METRIC, HOLDS_METRIC];
/// Retained search/read `fields` for `active-legal-obligations`
/// (`application/executive/evidence.ts:906,945`).
pub const OBLIGATION_FIELDS: [&str; 8] = [
    "title",
    "category",
    "due_date",
    "state",
    "version",
    "legal_item.title",
    "legal_item.kind",
    "legal_item.version",
];
/// Retained search/read `fields` for `active-legal-holds` (`:907,946`).
pub const HOLD_FIELDS: [&str; 5] = [
    "state",
    "created_at",
    "legal_item.title",
    "legal_item.kind",
    "legal_item.version",
];

pub fn legal_fields(is_obligation: bool) -> &'static [&'static str] {
    if is_obligation {
        &OBLIGATION_FIELDS
    } else {
        &HOLD_FIELDS
    }
}

pub fn is_legal_metric(metric: &str) -> bool {
    LEGAL_METRICS.contains(&metric)
}

/// Retained `403 EVIDENCE_FORBIDDEN` (`evidence.ts:891,894`).
pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EVIDENCE_FORBIDDEN",
        "This source record is not available in the current role or scope.",
    )
}

/// Retained `404 EVIDENCE_NOT_FOUND` (`evidence.ts:939`).
pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "EVIDENCE_NOT_FOUND",
        "This source record is unavailable in the selected role, scope or current state.",
    )
}

/// Retained `422 EVIDENCE_CURSOR_INVALID` (`domain/executive/evidence.ts:225`).
pub fn cursor_invalid() -> BusinessError {
    BusinessError::invalid(
        "EVIDENCE_CURSOR_INVALID",
        "The source record cursor is invalid. Refresh the evidence list.",
    )
}

pub fn input_invalid() -> BusinessError {
    BusinessError::invalid(
        "EVIDENCE_INPUT_INVALID",
        "Use a valid Legal evidence query.",
    )
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Retained common `filters` (`filtersSchema`): `from`/`to` ISO dates with
/// defaults, `currency` three uppercase letters, span at most 366 days.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct LegalEvidenceFilters {
    pub from: String,
    pub to: String,
    pub currency: String,
}

impl LegalEvidenceFilters {
    pub fn defaults() -> Self {
        Self {
            from: "2026-01-01".into(),
            to: "2026-12-31".into(),
            currency: "THB".into(),
        }
    }

    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(input_invalid)?;
        if object
            .keys()
            .any(|key| !matches!(key.as_str(), "from" | "to" | "currency"))
        {
            return Err(input_invalid());
        }
        let defaults = Self::defaults();
        let from = date_field(object.get("from"), &defaults.from)?;
        let to = date_field(object.get("to"), &defaults.to)?;
        let currency = match object.get("currency") {
            None => defaults.currency,
            Some(Value::String(value))
                if value.len() == 3 && value.bytes().all(|byte| byte.is_ascii_uppercase()) =>
            {
                value.clone()
            }
            _ => return Err(input_invalid()),
        };
        let (Some(from_days), Some(to_days)) = (date_days(&from), date_days(&to)) else {
            return Err(input_invalid());
        };
        if from_days > to_days || to_days - from_days > 366 {
            return Err(input_invalid());
        }
        Ok(Self { from, to, currency })
    }
}

fn date_field(value: Option<&Value>, default: &str) -> Result<String, BusinessError> {
    match value {
        None => Ok(default.to_owned()),
        Some(Value::String(text)) if date_days(text).is_some() => Ok(text.clone()),
        _ => Err(input_invalid()),
    }
}

/// Strict `YYYY-MM-DD` calendar date to a day count (proleptic Gregorian).
fn date_days(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let mut value: i64 = 0;
        for &byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(byte - b'0');
        }
        Some(value)
    };
    let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day < 1 || day > days_in_month {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Parsed `legalQuerySchema` (`domain/executive/evidence.ts:105` over
/// `commonFilters` `:93`): strict keys, trimmed `query` (max 100, default
/// `""`), `cursor` (max 2000, optional), coerced `limit` (1..50, default 25).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalEvidenceSearchInput {
    pub metric: &'static str,
    pub filters: LegalEvidenceFilters,
    pub query: String,
    pub cursor: Option<String>,
    pub limit: i64,
}

impl LegalEvidenceSearchInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(input_invalid)?;
        if object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "metric" | "filters" | "query" | "cursor" | "limit"
            )
        }) {
            return Err(input_invalid());
        }
        let metric = match object.get("metric").and_then(Value::as_str) {
            Some(OBLIGATIONS_METRIC) => OBLIGATIONS_METRIC,
            Some(HOLDS_METRIC) => HOLDS_METRIC,
            _ => return Err(input_invalid()),
        };
        let filters = match object.get("filters") {
            Some(value) => LegalEvidenceFilters::parse(value)?,
            None => return Err(input_invalid()),
        };
        let query = match object.get("query") {
            None => String::new(),
            Some(Value::String(value)) => {
                let trimmed = value.trim();
                if utf16_len(trimmed) > 100 {
                    return Err(input_invalid());
                }
                trimmed.to_owned()
            }
            _ => return Err(input_invalid()),
        };
        let cursor = match object.get("cursor") {
            None => None,
            Some(Value::String(value)) if utf16_len(value) <= 2000 => Some(value.clone()),
            _ => return Err(input_invalid()),
        };
        let limit = match object.get("limit") {
            None => 25,
            Some(value) => coerce_limit(value)?,
        };
        Ok(Self {
            metric,
            filters,
            query,
            cursor,
            limit,
        })
    }
}

fn coerce_limit(value: &Value) -> Result<i64, BusinessError> {
    let parsed = match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|v| i64::try_from(v).ok()))
            .or_else(|| {
                let float = number.as_f64()?;
                (float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_991.0)
                    .then_some(float as i64)
            }),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    parsed
        .filter(|limit| (1..=50).contains(limit))
        .ok_or_else(input_invalid)
}

/// Decoded legal cursor (`legalEvidenceCursor`, `domain/.../evidence.ts:215`):
/// a missing or empty cursor is `None`; anything else must be base64url JSON
/// carrying an `id` of 1..200 UTF-16 units, else `EVIDENCE_CURSOR_INVALID`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalEvidenceCursor {
    pub id: String,
}

pub fn decode_cursor(cursor: Option<&str>) -> Result<Option<LegalEvidenceCursor>, BusinessError> {
    let Some(raw) = cursor.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(raw)
        .or_else(|_| URL_SAFE.decode(raw))
        .map_err(|_| cursor_invalid())?;
    let text = String::from_utf8(bytes).map_err(|_| cursor_invalid())?;
    let value: Value = serde_json::from_str(&text).map_err(|_| cursor_invalid())?;
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| (1..=200).contains(&utf16_len(id)))
        .ok_or_else(cursor_invalid)?;
    Ok(Some(LegalEvidenceCursor { id: id.to_owned() }))
}

/// `encodeLegalEvidenceCursor` (`:228`): base64url without padding.
pub fn encode_cursor(id: &str) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::json!({ "id": id }).to_string())
}

/// Retained `LegalEvidenceRow` (`domain/.../evidence.ts:194-205`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalObligationRow {
    pub id: String,
    pub item_id: String,
    pub title: String,
    pub category: String,
    pub due_date: Option<String>,
    pub state: String,
    pub version: i64,
    pub item_title: String,
    pub item_kind: String,
    pub item_version: i64,
}

/// Retained `LegalHoldEvidenceRow` (`:206-214`); `created_at` is epoch millis.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalHoldRow {
    pub id: String,
    pub item_id: String,
    pub state: String,
    pub created_at: i64,
    pub item_title: String,
    pub item_kind: String,
    pub item_version: i64,
}

/// Facts row union returned by the composition-owned facts port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegalEvidenceRow {
    Obligation(LegalObligationRow),
    Hold(LegalHoldRow),
}

impl LegalEvidenceRow {
    pub fn id(&self) -> &str {
        match self {
            Self::Obligation(row) => &row.id,
            Self::Hold(row) => &row.id,
        }
    }

    pub fn item_id(&self) -> &str {
        match self {
            Self::Obligation(row) => &row.item_id,
            Self::Hold(row) => &row.item_id,
        }
    }

    pub fn state(&self) -> &str {
        match self {
            Self::Obligation(row) => &row.state,
            Self::Hold(row) => &row.state,
        }
    }

    pub fn item_title(&self) -> &str {
        match self {
            Self::Obligation(row) => &row.item_title,
            Self::Hold(row) => &row.item_title,
        }
    }

    pub fn item_kind(&self) -> &str {
        match self {
            Self::Obligation(row) => &row.item_kind,
            Self::Hold(row) => &row.item_kind,
        }
    }

    pub fn item_version(&self) -> i64 {
        match self {
            Self::Obligation(row) => row.item_version,
            Self::Hold(row) => row.item_version,
        }
    }

    /// Retained `Number("version" in row ? row.version : row.item_version)`.
    pub fn version(&self) -> i64 {
        match self {
            Self::Obligation(row) => row.version,
            Self::Hold(row) => row.item_version,
        }
    }
}

fn js_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Exact retained search hash input (`evidence.ts:908`):
/// `JSON.stringify({providerId, metric, filters, query, cursor ?? null})`
/// in JS key order. Built by hand because `serde_json` maps sort keys.
pub fn search_hash_input(
    metric: &str,
    filters: &LegalEvidenceFilters,
    query: &str,
    cursor: Option<&str>,
) -> String {
    format!(
        "{{\"providerId\":{},\"metric\":{},\"filters\":{{\"from\":{},\"to\":{},\"currency\":{}}},\"query\":{},\"cursor\":{}}}",
        js_string(LEGAL_PROVIDER_ID),
        js_string(metric),
        js_string(&filters.from),
        js_string(&filters.to),
        js_string(&filters.currency),
        js_string(query),
        cursor.map(js_string).unwrap_or_else(|| "null".to_owned()),
    )
}

/// Exact retained read hash input (`evidence.ts:947`):
/// `JSON.stringify({providerId, metric, filters, recordId})`.
pub fn read_hash_input(metric: &str, filters: &LegalEvidenceFilters, record_id: &str) -> String {
    format!(
        "{{\"providerId\":{},\"metric\":{},\"filters\":{{\"from\":{},\"to\":{},\"currency\":{}}},\"recordId\":{}}}",
        js_string(LEGAL_PROVIDER_ID),
        js_string(metric),
        js_string(&filters.from),
        js_string(&filters.to),
        js_string(&filters.currency),
        js_string(record_id),
    )
}

/// Retained `ports.digest` (`sha256` hex of the hash input string).
pub fn query_hash(input: &str) -> String {
    hex::encode(Sha256::digest(input.as_bytes()))
}

/// JS `encodeURIComponent`: unreserved bytes pass through, all other UTF-8
/// bytes become uppercase `%XX`.
pub fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(char::from(byte)),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Retained record href `` `/legal?record=${encodeURIComponent(item_id)}` ``.
pub fn legal_href(item_id: &str) -> String {
    format!("/legal?record={}", encode_component(item_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn filters() -> LegalEvidenceFilters {
        LegalEvidenceFilters::defaults()
    }

    #[test]
    fn search_defaults_and_trim() {
        let input = LegalEvidenceSearchInput::parse(&json!({
            "metric": "active-legal-holds",
            "filters": {},
            "query": "  hold  ",
        }))
        .unwrap();
        assert_eq!(input.metric, HOLDS_METRIC);
        assert_eq!(input.query, "hold");
        assert_eq!(input.limit, 25);
        assert_eq!(input.cursor, None);
        assert_eq!(input.filters, filters());
    }

    #[test]
    fn search_rejects_bad_shapes() {
        let base = |patch: &dyn Fn(&mut serde_json::Map<String, Value>)| {
            let mut value = json!({
                "metric": "active-legal-obligations",
                "filters": {"from": "2026-01-01", "to": "2026-12-31", "currency": "THB"},
            });
            patch(value.as_object_mut().unwrap());
            LegalEvidenceSearchInput::parse(&value)
        };
        assert!(
            base(&|m| {
                m.insert("extra".into(), json!(1));
            })
            .is_err()
        );
        assert!(
            base(&|m| {
                m.insert("metric".into(), json!("legal-records"));
            })
            .is_err()
        );
        assert!(
            base(&|m| {
                m.insert("query".into(), json!("x".repeat(101)));
            })
            .is_err()
        );
        assert!(
            base(&|m| {
                m.insert("cursor".into(), json!("x".repeat(2001)));
            })
            .is_err()
        );
        for limit in [json!(0), json!(51), json!(2.5), json!(true), json!(null)] {
            assert!(
                base(&|m| {
                    m.insert("limit".into(), limit.clone());
                })
                .is_err()
            );
        }
        assert!(
            base(&|m| {
                m.remove("filters");
            })
            .is_err()
        );
        assert!(LegalEvidenceSearchInput::parse(&json!({"metric": "active-legal-holds"})).is_err());
        assert!(LegalEvidenceSearchInput::parse(&json!([])).is_err());
    }

    #[test]
    fn search_limit_coerces_strings_like_zod() {
        let input = LegalEvidenceSearchInput::parse(&json!({
            "metric": "active-legal-obligations",
            "filters": {},
            "limit": "10",
        }))
        .unwrap();
        assert_eq!(input.limit, 10);
    }

    #[test]
    fn filters_defaults_strict_and_range() {
        assert_eq!(LegalEvidenceFilters::parse(&json!({})).unwrap(), filters());
        assert!(LegalEvidenceFilters::parse(&json!({"extra": 1})).is_err());
        assert!(LegalEvidenceFilters::parse(&json!({"currency": "thb"})).is_err());
        assert!(LegalEvidenceFilters::parse(&json!({"currency": "THBX"})).is_err());
        assert!(LegalEvidenceFilters::parse(&json!({"from": "2026-02-29"})).is_err());
        assert!(LegalEvidenceFilters::parse(&json!({"from": "2026-1-01"})).is_err());
        assert!(LegalEvidenceFilters::parse(&json!({"from": "2027-01-01"})).is_err());
        // 2026-01-01..2027-01-02 spans 366 days: allowed; one more is not.
        assert!(LegalEvidenceFilters::parse(&json!({"to": "2027-01-02"})).is_ok());
        assert!(LegalEvidenceFilters::parse(&json!({"to": "2027-01-03"})).is_err());
        // 2028 is a leap year: Feb 29 is a real date.
        assert!(
            LegalEvidenceFilters::parse(&json!({
                "from": "2028-02-29", "to": "2028-03-01"
            }))
            .is_ok()
        );
    }

    #[test]
    fn cursor_roundtrip_and_empties() {
        assert_eq!(decode_cursor(None).unwrap(), None);
        assert_eq!(decode_cursor(Some("")).unwrap(), None);
        assert_eq!(encode_cursor("obl-9"), "eyJpZCI6Im9ibC05In0");
        assert_eq!(
            decode_cursor(Some("eyJpZCI6Im9ibC05In0")).unwrap(),
            Some(LegalEvidenceCursor { id: "obl-9".into() })
        );
        // Padded base64url decodes too (Node `Buffer.from(.., "base64url")`).
        assert_eq!(
            decode_cursor(Some("eyJpZCI6Im9ibC05In0="))
                .unwrap()
                .unwrap()
                .id,
            "obl-9"
        );
    }

    #[test]
    fn cursor_rejects_malformed() {
        for bad in [
            "!!!",
            // base64url of `{"id":""}`: empty id.
            "eyJpZCI6IiJ9",
            // base64url of `{"other":1}`: missing id.
            "eyJvdGhlciI6MX0",
            // base64url of `not json`.
            "bm90IGpzb24",
        ] {
            let error = decode_cursor(Some(bad)).unwrap_err();
            assert_eq!(error.code, "EVIDENCE_CURSOR_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let long = URL_SAFE_NO_PAD.encode(format!("{{\"id\":\"{}\"}}", "x".repeat(201)));
        assert_eq!(
            decode_cursor(Some(&long)).unwrap_err().code,
            "EVIDENCE_CURSOR_INVALID"
        );
    }

    #[test]
    fn hash_inputs_match_js_stringify_and_sha256() {
        let search = search_hash_input(OBLIGATIONS_METRIC, &filters(), "", None);
        assert_eq!(
            search,
            "{\"providerId\":\"legal-obligations-holds\",\"metric\":\"active-legal-obligations\",\"filters\":{\"from\":\"2026-01-01\",\"to\":\"2026-12-31\",\"currency\":\"THB\"},\"query\":\"\",\"cursor\":null}"
        );
        assert_eq!(
            query_hash(&search),
            "5cc7037d8e265d2b0447c51bcddf8971ebf1b4f5b088128dbd64a31f78d22fa8"
        );
        let read = read_hash_input(HOLDS_METRIC, &filters(), "hold-1");
        assert_eq!(
            read,
            "{\"providerId\":\"legal-obligations-holds\",\"metric\":\"active-legal-holds\",\"filters\":{\"from\":\"2026-01-01\",\"to\":\"2026-12-31\",\"currency\":\"THB\"},\"recordId\":\"hold-1\"}"
        );
        assert_eq!(
            query_hash(&read),
            "6823c026b046037c2161d5618a4de08f193e9572dd4cca4c3edd2be5ab8190c2"
        );
        // An empty-string cursor stays `""` in the hash (retained `?? null`).
        assert!(
            search_hash_input(OBLIGATIONS_METRIC, &filters(), "q", Some(""))
                .ends_with("\"cursor\":\"\"}")
        );
    }

    #[test]
    fn href_uses_encode_uri_component() {
        assert_eq!(encode_component("a b/c?d!e~f"), "a%20b%2Fc%3Fd!e~f");
        assert_eq!(legal_href("item 1"), "/legal?record=item%201");
        assert_eq!(encode_component("café"), "caf%C3%A9");
    }

    #[test]
    fn row_version_matches_retained_number_coercion() {
        let obligation = LegalEvidenceRow::Obligation(LegalObligationRow {
            id: "obl-1".into(),
            item_id: "item-1".into(),
            title: "File taxes".into(),
            category: "Tax".into(),
            due_date: None,
            state: "open".into(),
            version: 3,
            item_title: "Tax item".into(),
            item_kind: "task".into(),
            item_version: 7,
        });
        assert_eq!(obligation.version(), 3);
        let hold = LegalEvidenceRow::Hold(LegalHoldRow {
            id: "hold-1".into(),
            item_id: "item-1".into(),
            state: "active".into(),
            created_at: 42,
            item_title: "Tax item".into(),
            item_kind: "task".into(),
            item_version: 7,
        });
        assert_eq!(hold.version(), 7);
        assert_eq!(hold.item_version(), 7);
    }
}
