//! Pure owner rules for the retained Legal operations POST actions that
//! compose the record command inside one transaction: `import.commit`,
//! `template.apply`, `request.convert` and `revision.create` (TS source
//! `application/operations.ts`). No I/O: the application layer sequences
//! access, sub-commands and commits; the PostgreSQL adapter owns effects.
use crate::domain::legal_records::LegalRecord;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Receipt operation for the outer `revision.create` commit, exactly as the
/// retained TypeScript `commit` call records it.
pub const REVISION_OPERATION: &str = "legal.revision";
/// Receipt operation of every create sub-command composed by these actions.
pub const CREATE_OPERATION: &str = "legal.create";
/// `template.apply`/`request.convert`/`revision.create` access permission.
pub const EDIT_PERMISSION: &str = "legal.edit";
/// Retained per-value bound for template substitution values.
pub const TEMPLATE_VALUE_MAX: usize = 10_000;

fn invalid(code: &'static str, message: String) -> BusinessError {
    // `BusinessError` messages are `&'static str`; the composed message is
    // leaked once per rejection, as in billing `target_period_incomplete`.
    let message: &'static str = Box::leak(message.into_boxed_str());
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn shape(message: &str) -> BusinessError {
    invalid(
        "LEGAL_REQUEST_INVALID",
        format!("{message} Choose a current Legal operation request."),
    )
}

/// JavaScript `String.prototype.trim()` parity, as in `operations`.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c == '\u{FEFF}' || (c.is_whitespace() && c != '\u{0085}'))
}

fn cp_len(value: &str) -> usize {
    value.chars().count()
}

fn int_field(object: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    let value = object
        .get(key)
        .ok_or_else(|| shape("Refresh the record."))?;
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|n| i64::try_from(n).ok()))
        .ok_or_else(|| shape("Refresh the record."))
}

fn string_field<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, BusinessError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| shape("Choose a current Legal record."))
}

/// The retained `importCommit` envelope after its zod schema. Row and digest
/// semantics stay in `preview_import` plus the application digest check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportCommitInput {
    pub rows: Value,
    pub digest: String,
}

pub fn parse_import_commit(raw: &Value) -> Result<ImportCommitInput, BusinessError> {
    let object = raw.as_object().ok_or_else(|| shape("Import records."))?;
    let rows = object
        .get("rows")
        .cloned()
        .ok_or_else(|| shape("Import between 1 and 100 records."))?;
    let count = rows
        .as_array()
        .map(Vec::len)
        .ok_or_else(|| shape("Import between 1 and 100 records."))?;
    if count == 0 || count > 100 {
        return Err(shape("Import between 1 and 100 records."));
    }
    let digest = string_field(object, "digest")?.to_owned();
    Ok(ImportCommitInput { rows, digest })
}

/// The retained `applyTemplate` input after its zod schema.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateApplyInput {
    pub id: String,
    pub expected_version: i64,
    pub template_id: String,
    pub values: BTreeMap<String, String>,
}

pub fn parse_template_apply(raw: &Value) -> Result<TemplateApplyInput, BusinessError> {
    let object = raw.as_object().ok_or_else(|| shape("Apply a template."))?;
    let id = string_field(object, "id")?.to_owned();
    let expected_version = int_field(object, "expectedVersion")?;
    let template_id = string_field(object, "templateId")?.to_owned();
    let raw_values = object
        .get("values")
        .and_then(Value::as_object)
        .ok_or_else(|| shape("Supply template values."))?;
    let mut values = BTreeMap::new();
    for (key, value) in raw_values {
        let text = value
            .as_str()
            .filter(|text| cp_len(text) <= TEMPLATE_VALUE_MAX)
            .ok_or_else(|| shape("Supply template values."))?;
        values.insert(key.clone(), text.to_owned());
    }
    Ok(TemplateApplyInput {
        id,
        expected_version,
        template_id,
        values,
    })
}

/// The retained `source.replace(/\{\{([a-zA-Z][a-zA-Z0-9_]*)\}\}/g, ...)`:
/// every placeholder must have a supplied value.
pub fn render_template(
    source: &str,
    values: &BTreeMap<String, String>,
) -> Result<String, BusinessError> {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut index = 0_usize;
    while index < bytes.len() {
        if bytes[index] == b'{' && bytes.get(index + 1) == Some(&b'{') {
            let name_start = index + 2;
            let first = bytes.get(name_start).copied();
            if first.is_some_and(|b| b.is_ascii_alphabetic()) {
                let mut end = name_start + 1;
                while bytes
                    .get(end)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'}') && bytes.get(end + 1) == Some(&b'}') {
                    let name = &source[name_start..end];
                    let value = values.get(name).ok_or_else(|| {
                        invalid(
                            "LEGAL_INVALID",
                            format!("Template variable {name} is missing."),
                        )
                    })?;
                    out.push_str(value);
                    index = end + 2;
                    continue;
                }
            }
        }
        // Copy one UTF-8 scalar so byte slicing never splits a character.
        let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&source[index..index + ch_len]);
        index += ch_len;
    }
    Ok(out)
}

/// JavaScript `String(value)` for the retained template body read
/// (`String(t.data.body ?? "")`); objects keep the JS placeholder text.
pub fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(_) => "[object Object]".to_owned(),
    }
}

/// The retained `convertRequest` input after its zod schema. The nested item
/// is validated by the application through `parse_item_input`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestConvertInput {
    pub id: String,
    pub expected_version: i64,
    pub item: Value,
}

pub fn parse_request_convert(raw: &Value) -> Result<RequestConvertInput, BusinessError> {
    let object = raw
        .as_object()
        .ok_or_else(|| shape("Convert the request."))?;
    Ok(RequestConvertInput {
        id: string_field(object, "id")?.to_owned(),
        expected_version: int_field(object, "expectedVersion")?,
        item: object
            .get("item")
            .cloned()
            .ok_or_else(|| shape("Convert the request."))?,
    })
}

/// The retained `startRevision` input after its zod schema.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevisionCreateInput {
    pub id: String,
    pub expected_version: i64,
    pub title: String,
    pub reason: String,
}

pub fn parse_revision_create(raw: &Value) -> Result<RevisionCreateInput, BusinessError> {
    let object = raw.as_object().ok_or_else(|| shape("Start a revision."))?;
    let expected_version = int_field(object, "expectedVersion")?;
    if expected_version < 1 {
        return Err(shape("Refresh the record."));
    }
    let title = js_trim(string_field(object, "title")?);
    if !(3..=240).contains(&cp_len(title)) {
        return Err(shape("Name the revision."));
    }
    let reason = js_trim(string_field(object, "reason")?);
    if !(3..=4000).contains(&cp_len(reason)) {
        return Err(shape("Record the revision reason."));
    }
    Ok(RevisionCreateInput {
        id: string_field(object, "id")?.to_owned(),
        expected_version,
        title: title.to_owned(),
        reason: reason.to_owned(),
    })
}

/// The retained revision item: the source record copied with the new title
/// and the reason as its description. `dueDate` is absent, as retained.
pub fn revision_item(original: &LegalRecord, title: &str, reason: &str) -> Value {
    serde_json::json!({
        "kind": original.kind,
        "title": title,
        "description": reason,
        "classification": original.classification,
        "country": original.country,
        "jurisdiction": original.jurisdiction,
        "language": original.language,
        "currency": original.currency,
        "timezone": original.timezone,
        "priority": original.priority,
        "ownerId": original.owner_id,
        "data": original.data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn template_render_substitutes_repeated_and_skips_non_variables() {
        let mut values = BTreeMap::new();
        values.insert("name".to_owned(), "Acme".to_owned());
        values.insert("amount1".to_owned(), "5".to_owned());
        let out = render_template(
            "Dear {{name}}, total {{amount1}} for {{name}}. {{1bad}} {{ }} {{{name}}}",
            &values,
        )
        .unwrap();
        assert_eq!(out, "Dear Acme, total 5 for Acme. {{1bad}} {{ }} {Acme}");
        let missing = render_template("Hi {{missing}}", &values).unwrap_err();
        assert_eq!(missing.code, "LEGAL_INVALID");
        assert_eq!(missing.message, "Template variable missing is missing.");
    }

    #[test]
    fn template_apply_parses_values_and_bounds_them() {
        let parsed = parse_template_apply(&json!({
            "id": "target", "expectedVersion": 2, "templateId": "tpl",
            "values": {"name": "Acme"}
        }))
        .unwrap();
        assert_eq!(parsed.expected_version, 2);
        assert_eq!(parsed.values["name"], "Acme");
        assert!(
            parse_template_apply(&json!({
                "id": "t", "expectedVersion": 1, "templateId": "tpl",
                "values": {"name": "x".repeat(10_001)}
            }))
            .is_err()
        );
        assert!(
            parse_template_apply(&json!({
                "id": "t", "expectedVersion": 1.5, "templateId": "tpl", "values": {}
            }))
            .is_err()
        );
    }

    #[test]
    fn revision_parses_trimmed_bounds_and_copies_source() {
        let parsed = parse_revision_create(&json!({
            "id": "src", "expectedVersion": 3,
            "title": "  New title ", "reason": "  Because reasons  "
        }))
        .unwrap();
        assert_eq!(parsed.title, "New title");
        assert_eq!(parsed.reason, "Because reasons");
        assert!(
            parse_revision_create(&json!({
                "id": "src", "expectedVersion": 0, "title": "New title", "reason": "abc"
            }))
            .is_err()
        );
        let original = LegalRecord {
            id: "src".into(),
            company_id: "company-a".into(),
            branch_id: None,
            department_id: None,
            kind: "contract".into(),
            title: "Old".into(),
            description: "Old description".into(),
            classification: "internal".into(),
            country: "TH".into(),
            jurisdiction: "Thailand".into(),
            language: "th".into(),
            currency: "THB".into(),
            timezone: "Asia/Bangkok".into(),
            priority: "high".into(),
            due_date: Some("2027-01-01".into()),
            owner_id: "user-one".into(),
            created_by: "user-one".into(),
            state: "active".into(),
            version: 4,
            created_at: 0,
            updated_at: 0,
            data: json!({"contractType": "MSA", "parties": "Acme"}),
        };
        let item = revision_item(&original, "New title", "Because reasons");
        assert_eq!(item["description"], "Because reasons");
        assert_eq!(item["ownerId"], "user-one");
        assert_eq!(
            item["data"],
            json!({"contractType": "MSA", "parties": "Acme"})
        );
        assert!(item.as_object().unwrap().get("dueDate").is_none());
    }

    #[test]
    fn import_commit_requires_rows_and_digest() {
        let parsed = parse_import_commit(&json!({"rows": [{}], "digest": "abc"})).unwrap();
        assert_eq!(parsed.digest, "abc");
        assert!(parse_import_commit(&json!({"rows": [], "digest": "abc"})).is_err());
        assert!(parse_import_commit(&json!({"rows": [{}]})).is_err());
    }
}
