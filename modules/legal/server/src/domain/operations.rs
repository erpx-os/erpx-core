//! Pure owner rules for the retained Legal operations POST actions that this
//! slice ports: `view.save` and `import.preview` (TS sources
//! `application/operations.ts` `saveView`/`importPreview` and
//! `domain/operations.ts` `previewLegalImport` over `domain/model.ts`
//! `parseItem`). No I/O: the application layer and PostgreSQL adapter own
//! permissions, replay and persistence.
use crate::domain::{auxiliary::LEGAL_REGISTER_TABLES, legal_records::sha256_hex};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

/// Receipt operation for a saved-view write, exactly as the retained
/// TypeScript `commit` call records it.
pub const VIEW_SAVE_OPERATION: &str = "legal.view.save";
/// `import.preview` requires record creation authority.
pub const IMPORT_PERMISSION: &str = "legal.create";
/// Retained rows bound for one import preview.
pub const IMPORT_ROWS_MAX: usize = 100;
/// JavaScript safe-integer ceiling for the retained item schema.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn cp_len(value: &str) -> usize {
    value.chars().count()
}

/// JavaScript `String.prototype.trim()` parity, as in `legal_records`.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{0085}'))
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let mut out = 0_i64;
        for byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            out = out * 10 + i64::from(*byte - b'0');
        }
        Some(out)
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        _ => 28,
    };
    day <= max
}

fn valid_timezone(value: &str) -> bool {
    // The retained schema delegates to `Intl.DateTimeFormat`; the owner has no
    // IANA database, so it enforces the same accepted shape conservatively:
    // `UTC`/`GMT` or slash-separated IANA-style segments.
    if value == "UTC" || value == "GMT" {
        return true;
    }
    let mut segments = value.split('/');
    let first = segments.next().unwrap_or_default();
    !first.is_empty()
        && first.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')
        && segments.all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-'))
        })
        && value.contains('/')
}

/// One retained `fields[kind]` entry: key, label, type (`0` text, `1` number,
/// `2` date) and whether a non-blank value is required.
type FieldSpec = (&'static str, &'static str, u8, bool);

const FIELDS: &[(&str, &[FieldSpec])] = &[
    (
        "request",
        &[
            ("requestType", "Request type", 0, true),
            ("question", "Question / advice requested", 0, true),
            ("advice", "Legal advice", 0, false),
        ],
    ),
    (
        "matter",
        &[
            ("caseNumber", "Case number", 0, false),
            ("authority", "Court / authority", 0, false),
            ("parties", "Parties", 0, true),
            ("claim", "Claim and relief", 0, false),
            ("exposure", "Exposure (minor currency units)", 1, false),
            ("strategy", "Strategy / orders / appeal", 0, false),
            ("counsel", "Counsel", 0, false),
            ("outcome", "Settlement / enforcement", 0, false),
        ],
    ),
    (
        "contract",
        &[
            ("contractType", "Contract type", 0, true),
            ("parties", "Parties and signatory authority", 0, true),
            ("value", "Value (minor currency units)", 1, false),
            ("effectiveDate", "Effective date", 2, false),
            ("endDate", "Expiry date", 2, false),
            ("renewalTerms", "Renewal / termination terms", 0, false),
        ],
    ),
    (
        "obligation",
        &[
            (
                "obligationType",
                "Delivery / payment / guarantee / insurance",
                0,
                true,
            ),
            ("requirement", "Requirement", 0, true),
            ("completionEvidence", "Completion evidence", 0, false),
            ("escalationOwner", "Escalation owner user ID", 0, false),
        ],
    ),
    (
        "compliance",
        &[
            ("source", "Official source URL", 0, true),
            ("applicability", "Applicability assessment", 0, true),
            ("control", "Control and evidence", 0, false),
            ("finding", "Finding / corrective action", 0, false),
        ],
    ),
    (
        "license",
        &[
            ("licenseNumber", "License number", 0, false),
            ("issuer", "Issuing authority", 0, true),
            ("conditions", "Conditions", 0, false),
            ("issuedDate", "Issued date", 2, false),
            ("renewalEvidence", "Renewal evidence", 0, false),
        ],
    ),
    (
        "corporate",
        &[
            (
                "recordType",
                "Resolution / minutes / power of attorney",
                0,
                true,
            ),
            ("authority", "Authorized person and limits", 0, false),
            ("meetingDate", "Meeting date", 2, false),
            ("resolution", "Resolution", 0, false),
        ],
    ),
    (
        "ip",
        &[
            (
                "assetType",
                "Trademark / copyright / patent / domain",
                0,
                true,
            ),
            ("rightsOwner", "Rights owner", 0, true),
            (
                "applicationNumber",
                "Application / registration number",
                0,
                false,
            ),
            ("classes", "Goods / services classes", 0, false),
            ("licenseTerms", "Licensing / infringement", 0, false),
        ],
    ),
    (
        "privacy",
        &[
            (
                "recordType",
                "Processing / subject request / breach",
                0,
                true,
            ),
            ("purpose", "Purpose and lawful basis", 0, true),
            ("dataCategories", "Data categories / subjects", 0, false),
            ("recipients", "Recipients / transfers", 0, false),
            ("response", "Assessment / response evidence", 0, false),
        ],
    ),
    (
        "counsel",
        &[
            ("firm", "Firm / lawyer", 0, true),
            ("conflicts", "Conflict check and outcome", 0, true),
            ("budget", "Budget (minor currency units)", 1, false),
            ("minutes", "Time worked (minutes)", 1, false),
            ("fees", "Fees (minor currency units)", 1, false),
            ("financeReference", "Finance request reference", 0, false),
        ],
    ),
    (
        "template",
        &[
            ("templateType", "Template / clause", 0, true),
            ("variables", "Variables (one per line)", 0, false),
            ("body", "Document / clause text", 0, true),
            ("alternative", "Alternative wording", 0, false),
        ],
    ),
    (
        "rule",
        &[
            ("source", "Official source URL", 0, true),
            (
                "effectiveDate",
                "Effective date (required before activation)",
                2,
                false,
            ),
            ("applicability", "Applicability", 0, true),
            (
                "procedure",
                "Procedure / calculation specification",
                0,
                true,
            ),
            ("reviewNote", "Review evidence", 0, false),
        ],
    ),
];

fn field_specs(kind: &str) -> &'static [FieldSpec] {
    FIELDS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, specs)| *specs)
        .unwrap_or(&[])
}

const ITEM_KEYS: [&str; 13] = [
    "kind",
    "title",
    "description",
    "classification",
    "country",
    "jurisdiction",
    "language",
    "currency",
    "timezone",
    "priority",
    "dueDate",
    "ownerId",
    "data",
];

fn string_field<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    error: &'static str,
) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| error.to_owned())
}

fn defaulted<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    default: &'static str,
) -> Result<&'a str, String> {
    match object.get(key) {
        None => Ok(default),
        Some(value) => value.as_str().ok_or_else(|| format!("{key} must be text.")),
    }
}

fn safe_nonnegative(value: &Value) -> bool {
    value
        .as_i64()
        .is_some_and(|number| (0..=MAX_SAFE).contains(&number))
        || value
            .as_u64()
            .is_some_and(|number| number <= MAX_SAFE as u64)
}

/// The retained `parseItem`: strict schema with defaults, then the per-kind
/// field rules. Returns the normalized item in schema key order on success.
pub fn parse_item_input(raw: &Value) -> Result<Value, String> {
    let object = raw
        .as_object()
        .ok_or_else(|| "Record must be an object.".to_owned())?;
    for key in object.keys() {
        if !ITEM_KEYS.contains(&key.as_str()) {
            return Err(format!("Unrecognized key: {key}"));
        }
    }
    let kind = string_field(object, "kind", "Choose a record kind.")?;
    if !LEGAL_REGISTER_TABLES.iter().any(|(name, _)| *name == kind) {
        return Err("Choose a record kind.".to_owned());
    }
    let title = js_trim(string_field(object, "title", "Title is required.")?);
    if !(2..=240).contains(&cp_len(title)) {
        return Err("Title must be between 2 and 240 characters.".to_owned());
    }
    let description = defaulted(object, "description", "")?;
    if cp_len(description) > 20_000 {
        return Err("Description is too long.".to_owned());
    }
    let classification = defaulted(object, "classification", "confidential")?;
    if !matches!(classification, "internal" | "confidential" | "restricted") {
        return Err("Choose a classification.".to_owned());
    }
    let country = defaulted(object, "country", "TH")?;
    if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Country must be a two-letter code.".to_owned());
    }
    let jurisdiction = defaulted(object, "jurisdiction", "Thailand")?;
    if cp_len(jurisdiction) > 200 {
        return Err("Jurisdiction is too long.".to_owned());
    }
    let language = defaulted(object, "language", "th")?;
    if !(2..=40).contains(&cp_len(language)) {
        return Err("Choose a language.".to_owned());
    }
    let currency = defaulted(object, "currency", "THB")?;
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Currency must be a three-letter code.".to_owned());
    }
    let timezone = defaulted(object, "timezone", "Asia/Bangkok")?;
    if !valid_timezone(timezone) {
        return Err("Invalid timezone.".to_owned());
    }
    let priority = defaulted(object, "priority", "normal")?;
    if !matches!(priority, "normal" | "high" | "urgent") {
        return Err("Choose a priority.".to_owned());
    }
    let due_date = match object.get("dueDate") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if valid_date(value) => Some(value.clone()),
        _ => return Err("Use a valid calendar date.".to_owned()),
    };
    let owner_id = string_field(object, "ownerId", "Choose an owner.")?;
    if !(1..=200).contains(&cp_len(owner_id)) {
        return Err("Choose an owner.".to_owned());
    }
    let data = match object.get("data") {
        None => Map::new(),
        Some(Value::Object(data)) => data.clone(),
        _ => return Err("Record data must be an object.".to_owned()),
    };
    for (key, value) in &data {
        let valid = match value {
            Value::String(text) => cp_len(text) <= 50_000,
            number => safe_nonnegative(number),
        };
        if !valid {
            return Err(format!("Invalid value for field: {key}"));
        }
    }
    let specs = field_specs(kind);
    for key in data.keys() {
        if !specs.iter().any(|(name, _, _, _)| *name == key) {
            return Err(format!("Unknown {kind} field: {key}"));
        }
    }
    for (key, label, ty, required) in specs {
        let value = data.get(*key);
        let blank = match value {
            None => true,
            Some(Value::String(text)) => js_trim(text).is_empty(),
            Some(Value::Number(number)) => number.to_string().trim().is_empty(),
            Some(_) => false,
        };
        if *required && blank {
            return Err(format!("{label} is required."));
        }
        if let Some(value) = value {
            if !matches!(value, Value::String(text) if text.is_empty()) {
                let type_ok = match ty {
                    1 => safe_nonnegative(value),
                    _ => value.is_string(),
                };
                if !type_ok {
                    return Err(format!("{label} has the wrong type."));
                }
                if *ty == 2 && !valid_date(value.as_str().unwrap_or_default()) {
                    return Err("Use a valid calendar date.".to_owned());
                }
            }
        }
    }
    let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
    if kind == "contract" {
        if let (Some(start), Some(end)) = (text("effectiveDate"), text("endDate")) {
            if end < start {
                return Err("Expiry must follow the effective date.".to_owned());
            }
        }
    }
    if matches!(kind, "rule" | "compliance") {
        let source = text("source").unwrap_or_default();
        let https = url::Url::parse(&source).is_ok_and(|url| url.scheme() == "https");
        if !https {
            return Err("Use an HTTPS source URL.".to_owned());
        }
    }
    let mut item = Map::new();
    let mut put = |key: &str, value: Value| {
        item.insert(key.to_owned(), value);
    };
    put("kind", Value::String(kind.to_owned()));
    put("title", Value::String(title.to_owned()));
    put("description", Value::String(description.to_owned()));
    put("classification", Value::String(classification.to_owned()));
    put("country", Value::String(country.to_owned()));
    put("jurisdiction", Value::String(jurisdiction.to_owned()));
    put("language", Value::String(language.to_owned()));
    put("currency", Value::String(currency.to_owned()));
    put("timezone", Value::String(timezone.to_owned()));
    put("priority", Value::String(priority.to_owned()));
    put("dueDate", due_date.map_or(Value::Null, Value::String));
    put("ownerId", Value::String(owner_id.to_owned()));
    put("data", Value::Object(data));
    Ok(Value::Object(item))
}

fn item_json(item: &Value) -> String {
    // `JSON.stringify` of the parsed item in schema order, as the retained
    // digest computes it. `data` keys keep the owner map order.
    let object = item.as_object().cloned().unwrap_or_default();
    let mut out = String::from("{");
    for (index, key) in ITEM_KEYS.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(key).unwrap_or_default());
        out.push(':');
        out.push_str(
            &serde_json::to_string(object.get(*key).unwrap_or(&Value::Null))
                .unwrap_or_else(|_| "null".to_owned()),
        );
    }
    out.push('}');
    out
}

/// The retained `previewLegalImport`: classify every row, never fail the batch
/// for one bad row. The digest covers only the valid rows.
pub fn preview_import(rows: &Value) -> Result<Value, BusinessError> {
    let rows = rows
        .as_array()
        .ok_or_else(|| invalid("LEGAL_REQUEST_INVALID", "Import between 1 and 100 records."))?;
    if rows.is_empty() || rows.len() > IMPORT_ROWS_MAX {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Import between 1 and 100 records.",
        ));
    }
    let mut valid = Vec::new();
    let mut errors = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        match parse_item_input(row) {
            Ok(item) => valid.push(item),
            Err(message) => errors.push(serde_json::json!({
                "row": index + 1,
                "message": message,
            })),
        }
    }
    let digest_source = format!(
        "[{}]",
        valid.iter().map(item_json).collect::<Vec<_>>().join(",")
    );
    Ok(serde_json::json!({
        "rows": valid,
        "errors": errors,
        "digest": sha256_hex(digest_source.as_bytes()),
        "count": rows.len(),
    }))
}

/// The retained `view.save` input after its zod schema: trimmed name and the
/// exact register query triple.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedViewInput {
    pub name: String,
    pub kind: String,
    pub search: String,
    pub state: String,
}

impl SavedViewInput {
    /// `JSON.stringify(x.query)` in schema order, as the retained write stores.
    pub fn query_json(&self) -> String {
        format!(
            "{{\"kind\":{},\"search\":{},\"state\":{}}}",
            serde_json::to_string(&self.kind).unwrap_or_default(),
            serde_json::to_string(&self.search).unwrap_or_default(),
            serde_json::to_string(&self.state).unwrap_or_default(),
        )
    }
}

/// Parse `{name, query:{kind, search, state}}` exactly as the retained
/// `saveView` schema does (unknown query keys are dropped by zod).
pub fn parse_saved_view(raw: &Value) -> Result<SavedViewInput, BusinessError> {
    let bad = || {
        invalid(
            "LEGAL_REQUEST_INVALID",
            "Name the view and choose a register query.",
        )
    };
    let object = raw.as_object().ok_or_else(bad)?;
    let name = js_trim(object.get("name").and_then(Value::as_str).ok_or_else(bad)?);
    if name.is_empty() || cp_len(name) > 80 {
        return Err(bad());
    }
    let query = object
        .get("query")
        .and_then(Value::as_object)
        .ok_or_else(bad)?;
    let kind = query.get("kind").and_then(Value::as_str).ok_or_else(bad)?;
    if !LEGAL_REGISTER_TABLES.iter().any(|(name, _)| *name == kind) {
        return Err(bad());
    }
    let search = query
        .get("search")
        .and_then(Value::as_str)
        .ok_or_else(bad)?;
    if cp_len(search) > 200 {
        return Err(bad());
    }
    let state = query.get("state").and_then(Value::as_str).ok_or_else(bad)?;
    if cp_len(state) > 40 {
        return Err(bad());
    }
    Ok(SavedViewInput {
        name: name.to_owned(),
        kind: kind.to_owned(),
        search: search.to_owned(),
        state: state.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item() -> Value {
        json!({
            "kind": "contract",
            "title": "  Supply agreement  ",
            "ownerId": "user-one",
            "data": {"contractType": "MSA", "parties": "Acme and Beta", "value": 1500}
        })
    }

    #[test]
    fn item_defaults_fill_and_trim_title() {
        let parsed = parse_item_input(&item()).unwrap();
        assert_eq!(parsed["title"], "Supply agreement");
        assert_eq!(parsed["classification"], "confidential");
        assert_eq!(parsed["country"], "TH");
        assert_eq!(parsed["timezone"], "Asia/Bangkok");
        assert_eq!(parsed["dueDate"], Value::Null);
    }

    #[test]
    fn item_rejects_unknown_field_and_missing_required() {
        let mut bad = item();
        bad["data"]["bogus"] = json!("x");
        assert_eq!(
            parse_item_input(&bad).unwrap_err(),
            "Unknown contract field: bogus"
        );
        let mut bad = item();
        bad["data"].as_object_mut().unwrap().remove("parties");
        assert_eq!(
            parse_item_input(&bad).unwrap_err(),
            "Parties and signatory authority is required."
        );
    }

    #[test]
    fn item_rejects_bad_date_order_number_and_source() {
        let mut bad = item();
        bad["data"]["effectiveDate"] = json!("2026-02-01");
        bad["data"]["endDate"] = json!("2026-01-01");
        assert_eq!(
            parse_item_input(&bad).unwrap_err(),
            "Expiry must follow the effective date."
        );
        let mut bad = item();
        bad["data"]["value"] = json!(-1);
        assert!(parse_item_input(&bad).is_err());
        let rule = json!({
            "kind": "rule", "title": "Labour rule", "ownerId": "user-one",
            "data": {"source": "http://example.test/law", "applicability": "All", "procedure": "Steps"}
        });
        assert_eq!(
            parse_item_input(&rule).unwrap_err(),
            "Use an HTTPS source URL."
        );
    }

    #[test]
    fn preview_collects_row_errors_and_digests_valid_rows() {
        let out = preview_import(&json!([item(), {"kind": "matter", "title": "x"}])).unwrap();
        assert_eq!(out["count"], 2);
        assert_eq!(out["rows"].as_array().unwrap().len(), 1);
        assert_eq!(out["errors"][0]["row"], 2);
        let again = preview_import(&json!([item()])).unwrap();
        assert_eq!(out["digest"], again["digest"]);
        assert!(preview_import(&json!([])).is_err());
        assert!(preview_import(&json!({"rows": []})).is_err());
    }

    #[test]
    fn saved_view_trims_name_and_bounds_query() {
        let parsed = parse_saved_view(&json!({
            "name": "  Open contracts  ",
            "query": {"kind": "contract", "search": "acme", "state": "open", "extra": 1}
        }))
        .unwrap();
        assert_eq!(parsed.name, "Open contracts");
        assert_eq!(
            parsed.query_json(),
            "{\"kind\":\"contract\",\"search\":\"acme\",\"state\":\"open\"}"
        );
        assert!(
            parse_saved_view(&json!({
                "name": "x".repeat(81),
                "query": {"kind": "contract", "search": "", "state": ""}
            }))
            .is_err()
        );
        assert!(
            parse_saved_view(&json!({
                "name": "ok", "query": {"kind": "bogus", "search": "", "state": ""}
            }))
            .is_err()
        );
    }
}
