use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, core_reference,
};
use super::workspace_components::{
    WIDGET_REGISTRY_VERSION, WidgetPropertyKind, approved_widget, bounded_workspace_value,
    supported_widget,
};
use super::workspace_document::{
    DocumentNode, MAX_PAGES, NodePropValue, PageDocument, WorkspaceDocument,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const TEMPLATE_FORMAT_VERSION: i64 = 1;

const MAX_ID_LEN: usize = 180;
const MAX_TITLE_LEN: usize = 200;
const MAX_LABEL_LEN: usize = 120;
const MAX_TEXT_LEN: usize = 4000;
const MAX_ROUTE_LEN: usize = 180;
const FORBIDDEN_KEY_PARTS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "apikey",
    "privatekey",
    "authorization",
    "cookie",
    "accesskey",
    "tenant",
    "companyid",
    "menuid",
    "collection",
    "sourcemenu",
    "targetmenu",
    "relationid",
    "relation",
    "relatedmenu",
    "graphid",
    "nodeid",
    "pageid",
    "parentid",
    "sourceid",
    "targetid",
    "action",
    "handler",
    "command",
    "onclick",
    "onsubmit",
    "invoke",
    "execute",
    "audience",
    "default",
    "example",
    "placeholder",
    "sample",
    "role",
    "approv",
    "publish",
    "scope",
    "company",
    "owner",
    "status",
];
const SECRET_VALUE_MARKERS: &[&str] = &[
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "credential",
    "api_key",
    "api-key",
    "apikey",
    "private_key",
    "private-key",
    "privatekey",
    "authorization",
    "access_key",
    "access-key",
    "accesskey",
    "cookie",
    "bearer",
    "default",
    "defaults",
    "approved",
    "approvedby",
    "approvedat",
    "approved_at",
    "approver",
    "approval",
    "published",
    "publishedby",
    "publisher",
    "verifiedby",
    "reviewedby",
    "state",
    "status",
    "company",
    "companyid",
    "tenant",
    "tenantid",
    "organizationid",
    "branchid",
    "departmentid",
    "owner",
    "ownerid",
    "scope",
    "sourcemenu",
    "targetmenu",
    "menuid",
    "collection",
    "approved by",
    "published by",
    "reviewed by",
    "verified by",
    "api key",
    "secret key",
    "access key",
    "private key",
    "client secret",
    "company id",
    "tenant id",
    "organization id",
    "org id",
    "branch id",
    "department id",
    "owner id",
    "user id",
    "account id",
    "customer id",
    "session id",
    "document id",
    "workspace id",
    "menu id",
    "page id",
    "node id",
    "example",
    "examples",
    "sample",
    "placeholder",
    "synthetic",
    "transaction id",
    "sale id",
];
const FORBIDDEN_KEYS: &[&str] = &[
    "companyid",
    "menuid",
    "state",
    "action",
    "actions",
    "command",
    "commands",
    "handler",
    "script",
    "html",
    "session",
    "sessionid",
    "pwd",
    "bearer",
    "userid",
    "ownerid",
    "organizationid",
    "orgid",
    "branchid",
    "departmentid",
    "documentid",
    "workspaceid",
    "accountid",
    "customerid",
    "sourcefield",
    "targetkey",
    "targetkeyfield",
    "graph",
    "graphid",
    "node",
    "nodeid",
    "page",
    "pageid",
    "parentid",
    "sourceid",
    "targetid",
    "relatedmenu",
    "menu",
    "version",
    "organization",
    "org",
    "branch",
    "department",
    "source",
];
const URL_IDENTITY_KEYS: &[&str] = &[
    "company",
    "companyid",
    "tenant",
    "tenantid",
    "menu",
    "menuid",
    "collection",
    "document",
    "documentid",
    "workspace",
    "workspaceid",
    "node",
    "nodeid",
    "page",
    "pageid",
    "graph",
    "graphid",
    "relation",
    "relationid",
    "relatedmenu",
    "source",
    "target",
    "owner",
    "ownerid",
    "user",
    "userid",
    "account",
    "accountid",
    "branch",
    "branchid",
    "department",
    "departmentid",
    "organization",
    "organizationid",
    "org",
    "orgid",
    "customer",
    "customerid",
    "session",
    "sessionid",
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "credential",
];

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_TEMPLATE_INVALID", message)
}

fn unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_TEMPLATE_UNSUPPORTED",
        "Import only a supported portable workspace template format and widget registry version.",
    )
}

fn unmapped_id() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_UNMAPPED_ID",
        "Rebind every page, node, field, and route identifier in a portable workspace template explicitly.",
    )
}

fn unused_mapping() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_UNUSED_MAPPING",
        "Provide rebinding entries only for identifiers present in the portable workspace template.",
    )
}

fn forbidden_content() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
        "A portable workspace template carries allowlisted layout only, without identity, secrets, data, or active actions.",
    )
}

fn core_ref() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_DOCUMENT_CORE_REFERENCE",
        "A portable workspace template may reference only its own extension pages, components, and approved menu fields, never a Core route or binding.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !executable(value)
        && !secret_value(value)
        && !decoded_forbidden(value)
}

fn executable(value: &str) -> bool {
    let lower = value.to_lowercase();
    super::workspace_components::executable(value)
        || value
            .chars()
            .any(|character| character == '<' || character == '>')
        || value.contains("{{")
        || value.contains("}}")
        || value.contains('\\')
        || lower.contains("javascript:")
        || lower.contains("vbscript:")
        || lower.contains("data:text/html")
        || lower.contains("://")
        || value
            .chars()
            .any(|character| character.is_control() && character != '\n' && character != '\t')
}

fn jwt_like(value: &str) -> bool {
    value.split_whitespace().any(|token| {
        let token = token.trim_matches(|character: char| {
            character == '"'
                || character == '\''
                || character == ','
                || character == ';'
                || character == '('
                || character == ')'
                || character == '['
                || character == ']'
                || character == '{'
                || character == '}'
        });
        let parts: Vec<&str> = token.split('.').collect();
        parts.len() == 3
            && parts[0].starts_with("eyJ")
            && parts.iter().all(|part| {
                part.len() >= 8
                    && part
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
            })
    })
}

fn secret_value(value: &str) -> bool {
    let lower = value.to_lowercase();
    let mut collapsed = String::with_capacity(lower.len());
    for character in lower.chars() {
        if character == '-'
            || character == '_'
            || character == '.'
            || character.is_whitespace()
        {
            if !collapsed.is_empty() && !collapsed.ends_with(' ') {
                collapsed.push(' ');
            }
        } else {
            collapsed.push(character);
        }
    }
    if collapsed != lower && secret_value(&collapsed) {
        return true;
    }
    if lower.contains("-----begin") || jwt_like(value) {
        return true;
    }
    if [
        "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xoxb-", "xoxp-", "xoxa-", "xoxr-",
    ]
    .iter()
    .any(|prefix| lower.contains(prefix))
    {
        return true;
    }
    let mut from = 0;
    while from < lower.len() {
        let start = match (
            lower[from..].find("sk-").map(|at| from + at),
            lower[from..].find("sk_").map(|at| from + at),
        ) {
            (Some(dash), Some(under)) => dash.min(under),
            (Some(start), None) | (None, Some(start)) => start,
            (None, None) => break,
        };
        let tail = lower[start + 3..]
            .chars()
            .take_while(|character| {
                character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
            })
            .filter(|character| character.is_ascii_alphanumeric())
            .count();
        if tail >= 16 {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("akia") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|character| character.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("aiza") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|character| {
                character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
            })
            .count();
        if tail >= 20 {
            return true;
        }
        from = start + 4;
    }
    for marker in [
        "approved by",
        "approvedby",
        "published by",
        "publishedby",
        "reviewed by",
        "reviewedby",
        "verified by",
        "verifiedby",
    ] {
        for (start, _) in lower.match_indices(marker) {
            let after = &lower[start + marker.len()..];
            if after.starts_with(char::is_whitespace)
                && after.split_whitespace().next().is_some()
            {
                return true;
            }
        }
    }
    for marker in SECRET_VALUE_MARKERS {
        for (start, _) in lower.match_indices(marker) {
            let after = &lower[start + marker.len()..];
            if *marker == "bearer"
                && after.starts_with(char::is_whitespace)
                && after.split_whitespace().next().is_some_and(|token| {
                    token.len() >= 6
                        && token.chars().all(|character| {
                            character.is_ascii_alphanumeric()
                                || character == '-'
                                || character == '_'
                        })
                })
            {
                return true;
            }
            let rest = after.trim_start_matches(|character: char| {
                character.is_whitespace() || character == '"' || character == '\''
            });
            if rest
                .as_bytes()
                .first()
                .is_some_and(|byte| matches!(byte, b'=' | b':' | b';'))
            {
                let assigned = &rest[1..];
                if assigned
                    .trim_start_matches(|character: char| {
                        character.is_whitespace() || character == '"' || character == '\''
                    })
                    .chars()
                    .any(|character| !character.is_whitespace())
                {
                    return true;
                }
            }
        }
    }
    false
}

fn synthetic_example(value: &str) -> bool {
    let lower = value.to_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("synthetic-") {
        let start = from + at + "synthetic-".len();
        let run = lower[start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if run >= 4 {
            return true;
        }
        from = start;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("synthetic_") {
        let start = from + at + "synthetic_".len();
        let run = lower[start..]
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if run >= 4 {
            return true;
        }
        from = start;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("synthetic ") {
        let start = from + at + "synthetic ".len();
        let rest = lower[start..].as_bytes();
        let name = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_')
            .count();
        if name > 0
            && rest.get(name) == Some(&b' ')
            && rest
                .get(name + 1)
                .is_some_and(|byte| byte.is_ascii_digit())
        {
            return true;
        }
        from = start;
    }
    false
}

fn action_marked(value: &str) -> bool {
    let lower = value.to_lowercase();
    if ["on_submit", "onsubmit", "on_click", "onclick"]
        .iter()
        .any(|token| lower.contains(token))
    {
        return true;
    }
    for word in [
        "action",
        "command",
        "handler",
        "endpoint",
        "trigger",
        "operation",
        "method",
        "callback",
        "event",
        "click",
        "submit",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let start = from + at + word.len();
            let rest = lower[start..].trim_start_matches(|character| character == ' ' || character == '\t');
            if matches!(rest.chars().next(), Some('=' | ':' | '#')) {
                return true;
            }
            from = start;
        }
    }
    false
}

fn forbidden_string(value: &str) -> bool {
    executable(value) || secret_value(value) || action_marked(value) || synthetic_example(value)
}

fn safe_route(route: &str) -> bool {
    !route.is_empty()
        && route.chars().count() <= MAX_ROUTE_LEN
        && !route.starts_with('/')
        && !route.ends_with('/')
        && !route.contains("//")
        && !route.contains("..")
        && !route.contains('\\')
        && !executable(route)
        && route.split('/').all(|segment| {
            !segment.is_empty()
                && segment.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || byte == b'-'
                        || byte == b'_'
                })
        })
}

fn forbidden_key(key: &str) -> bool {
    let normalized: String = key
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    FORBIDDEN_KEYS.contains(&normalized.as_str())
        || FORBIDDEN_KEY_PARTS
            .iter()
            .any(|part| normalized.contains(part))
}

fn scan_value(value: &serde_json::Value) -> Result<(), BusinessError> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                if forbidden_key(key) || decoded_key_forbidden(key) {
                    return Err(forbidden_content());
                }
                scan_value(item)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                scan_value(item)?;
            }
            Ok(())
        }
        serde_json::Value::String(text) => {
            if forbidden_string(text) || decoded_forbidden(text) || url_identity_forbidden(text) {
                return Err(forbidden_content());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_identifiers(value: &serde_json::Value, identifiers: &[&str]) -> Result<(), BusinessError> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                scan_identifier_text(key, identifiers)?;
                scan_identifiers(item, identifiers)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                scan_identifiers(item, identifiers)?;
            }
            Ok(())
        }
        serde_json::Value::String(text) => scan_identifier_text(text, identifiers),
        _ => Ok(()),
    }
}

fn pct_decode_once(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or_default(),
                16,
            )
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn entity_char(body: &str) -> Option<char> {
    if let Some(hex) = body
        .strip_prefix("#x")
        .or_else(|| body.strip_prefix("#X"))
    {
        return u32::from_str_radix(hex, 16).ok().and_then(char::from_u32);
    }
    if let Some(decimal) = body.strip_prefix('#') {
        return decimal.parse::<u32>().ok().and_then(char::from_u32);
    }
    match body.to_ascii_lowercase().as_str() {
        "colon" => Some(':'),
        "tab" => Some('\t'),
        "newline" => Some('\n'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "sol" => Some('/'),
        "bsol" => Some('\\'),
        "lbrace" => Some('{'),
        "rbrace" => Some('}'),
        "percnt" => Some('%'),
        "semi" => Some(';'),
        _ => None,
    }
}

fn entity_decode(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut output = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '&' {
            output.push(chars[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end - index <= 10 && chars[end] != ';' {
            end += 1;
        }
        if end >= chars.len() || chars[end] != ';' || end == index + 1 {
            output.push('&');
            index += 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        match entity_char(&body) {
            Some(character) => {
                output.push(character);
                index = end + 1;
            }
            None => {
                output.push('&');
                index += 1;
            }
        }
    }
    output
}

fn decode_once(value: &str) -> String {
    entity_decode(&pct_decode_once(value))
}

fn fully_decoded_form(value: &str) -> Option<String> {
    let mut decoded = value.to_owned();
    for _ in 0..4 {
        let next = decode_once(&decoded);
        if next == decoded {
            return Some(decoded);
        }
        decoded = next;
    }
    (decode_once(&decoded) == decoded).then_some(decoded)
}

fn decoded_forbidden(value: &str) -> bool {
    fully_decoded_form(value).map_or(true, |decoded| forbidden_string(&decoded))
}

fn decoded_key_forbidden(key: &str) -> bool {
    fully_decoded_form(key).map_or(true, |decoded| forbidden_key(&decoded))
}

fn identity_key(segment: &str) -> bool {
    let normalized: String = segment
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    URL_IDENTITY_KEYS.contains(&normalized.as_str())
}

fn url_identity_forbidden(value: &str) -> bool {
    let Some(decoded) = fully_decoded_form(value) else {
        return true;
    };
    decoded.split(['/', '?', '#', '&', '=', ';']).any(identity_key)
        || decoded.split(['?', '#']).skip(1).any(|part| {
            part.split(['&', ';']).any(|token| {
                let key = token.split('=').next().unwrap_or_default();
                identity_key(key) || forbidden_key(key)
            })
        })
}

fn core_segment(segment: &str) -> bool {
    let segment = segment.to_lowercase();
    segment == "core"
        || segment.starts_with("core_")
        || segment.starts_with("core-")
        || segment.starts_with("core.")
        || segment.ends_with(".core")
        || segment.contains(".core.")
}

fn core_forbidden(value: &str) -> bool {
    let Some(decoded) = fully_decoded_form(value) else {
        return true;
    };
    core_reference(&decoded)
        || decoded.split('/').any(core_segment)
        || core_segment(&decoded)
}

fn nested_reference_forbidden(value: &str) -> bool {
    let Some(decoded) = fully_decoded_form(value) else {
        return true;
    };
    decoded.contains("://")
        || decoded.split(['?', '#']).skip(1).any(|part| {
            part.split(['&', ';']).any(|token| {
                let key = token.split('=').next().unwrap_or_default();
                identity_key(key) || forbidden_key(key)
            })
        })
        || decoded
            .split(['?', '#', '&', '=', ';'])
            .any(|token| token.starts_with("//") || token.split('/').any(core_segment))
        || decoded.split(['/', '?', '#', '&', '=', ';']).any(identity_key)
}

fn identifier_form(value: &str) -> String {
    let mut decoded = value.to_owned();
    for _ in 0..4 {
        let next = decode_once(&decoded);
        if next == decoded {
            break;
        }
        decoded = next;
    }
    decoded
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect()
}

fn scan_identifier_text(text: &str, identifiers: &[&str]) -> Result<(), BusinessError> {
    let form = identifier_form(text);
    for identifier in identifiers {
        let needle = identifier_form(identifier);
        if needle.len() >= 3 && form.contains(&needle) {
            return Err(forbidden_content());
        }
    }
    Ok(())
}

fn scan_template(template: &WorkspaceTemplate, identifiers: &[&str]) -> Result<(), BusinessError> {
    let value = serde_json::to_value(template).map_err(|_| {
        invalid("Provide a portable workspace template with allowlisted layout only.")
    })?;
    scan_value(&value)?;
    scan_identifiers(&value, identifiers)
}

fn distinctive(value: &str) -> bool {
    value.chars().any(|character| !character.is_lowercase())
}

fn canonical_number(token: &str) -> String {
    let token = token.trim_end_matches('.');
    if token.is_empty() {
        return String::new();
    }
    if let Some((whole, fraction)) = token.split_once('.') {
        if fraction.contains('.') {
            return token.to_owned();
        }
        let whole = whole.trim_start_matches('0');
        let whole = if whole.is_empty() { "0" } else { whole };
        let fraction = fraction.trim_end_matches('0');
        if fraction.is_empty() {
            return whole.to_owned();
        }
        return format!("{whole}.{fraction}");
    }
    let trimmed = token.trim_start_matches('0');
    if trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn number_needle(number: &serde_json::Number) -> Option<String> {
    if let Some(value) = number.as_i64() {
        return Some(value.unsigned_abs().to_string());
    }
    if let Some(value) = number.as_u64() {
        return Some(value.to_string());
    }
    let value = number.as_f64()?;
    if !value.is_finite() {
        return None;
    }
    if value.fract() == 0.0 {
        Some(format!("{:.0}", value.abs()))
    } else {
        Some(canonical_number(&value.abs().to_string()))
    }
}

fn collect_default(
    value: &serde_json::Value,
    texts: &mut BTreeSet<String>,
    numbers: &mut BTreeSet<String>,
) {
    match value {
        serde_json::Value::String(text) => {
            if distinctive(text) {
                let form = identifier_form(text);
                if form.len() >= 4 {
                    texts.insert(form);
                }
            }
        }
        serde_json::Value::Number(number) => {
            if let Some(needle) = number_needle(number) {
                let digits: String = needle
                    .chars()
                    .filter(|character| character.is_ascii_digit())
                    .collect();
                if digits.trim_start_matches('0').len() >= 4 {
                    numbers.insert(needle);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_default(item, texts, numbers);
            }
        }
        serde_json::Value::Object(map) => {
            for (key, entry) in map {
                if distinctive(key) {
                    let form = identifier_form(key);
                    if form.len() >= 4 {
                        texts.insert(form);
                    }
                }
                collect_default(entry, texts, numbers);
            }
        }
        _ => {}
    }
}

fn private_needles(menu: &MenuDefinition) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut texts: BTreeSet<String> = BTreeSet::new();
    let mut numbers: BTreeSet<String> = BTreeSet::new();
    for field in &menu.fields {
        for tag in field
            .audience
            .iter()
            .chain(field.read_audience.iter())
            .chain(field.export_audience.iter())
        {
            let form = identifier_form(tag);
            if form.len() >= 4 {
                texts.insert(form);
            }
        }
        if let Some(default) = field.default.as_ref() {
            collect_default(default, &mut texts, &mut numbers);
        }
    }
    (texts, numbers)
}

fn trusted_forms(menu: &MenuDefinition, extra: &[&str]) -> BTreeSet<String> {
    let mut trusted: BTreeSet<String> = BTreeSet::new();
    for field in &menu.fields {
        trusted.insert(identifier_form(&field.name));
        trusted.insert(identifier_form(&field.label));
        trusted.insert(identifier_form(&field.extension_field));
    }
    for value in extra {
        trusted.insert(identifier_form(value));
    }
    trusted
}

fn number_token_hit(text: &str, numbers: &BTreeSet<String>) -> bool {
    if numbers.is_empty() {
        return false;
    }
    let mut decoded = text.to_owned();
    for _ in 0..4 {
        let next = decode_once(&decoded);
        if next == decoded {
            break;
        }
        decoded = next;
    }
    let mut token = String::new();
    for character in decoded.chars() {
        if character.is_ascii_digit() || character == '.' {
            token.push(character);
        } else if !token.is_empty() {
            if numbers.contains(&canonical_number(&token)) {
                return true;
            }
            token.clear();
        }
    }
    !token.is_empty() && numbers.contains(&canonical_number(&token))
}

fn scan_private_text(
    text: &str,
    texts: &BTreeSet<String>,
    numbers: &BTreeSet<String>,
    trusted: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    let form = identifier_form(text);
    for needle in texts {
        if !trusted.contains(needle) && form.contains(needle.as_str()) {
            return Err(forbidden_content());
        }
    }
    if number_token_hit(text, numbers) {
        return Err(forbidden_content());
    }
    Ok(())
}

fn scan_private_value(
    value: &serde_json::Value,
    texts: &BTreeSet<String>,
    numbers: &BTreeSet<String>,
    trusted: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    match value {
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                scan_private_text(key, texts, numbers, trusted)?;
                scan_private_value(item, texts, numbers, trusted)?;
            }
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                scan_private_value(item, texts, numbers, trusted)?;
            }
            Ok(())
        }
        serde_json::Value::String(text) => {
            scan_private_text(text, texts, numbers, trusted)
        }
        serde_json::Value::Number(number) => {
            if let Some(needle) = number_needle(number) {
                if numbers.contains(&needle) {
                    return Err(forbidden_content());
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_template_private(
    template: &WorkspaceTemplate,
    menu: &MenuDefinition,
    extra_trusted: &[&str],
) -> Result<(), BusinessError> {
    let value = serde_json::to_value(template).map_err(|_| {
        invalid("Provide a portable workspace template with allowlisted layout only.")
    })?;
    let (texts, numbers) = private_needles(menu);
    let trusted = trusted_forms(menu, extra_trusted);
    scan_private_value(&value, &texts, &numbers, &trusted)
}

fn validate_components(node: &DocumentNode) -> Result<(), BusinessError> {
    if core_forbidden(&node.component) {
        return Err(core_ref());
    }
    if !supported_widget(&node.component) && node.component != "section" && node.component != "text"
    {
        return Err(invalid(
            "Provide only approved workspace components in a portable workspace template.",
        ));
    }
    if !bounded(&node.id, MAX_ID_LEN) {
        return Err(invalid(
            "Provide a bounded id for every node in a portable workspace template.",
        ));
    }
    if core_forbidden(&node.id) {
        return Err(core_ref());
    }
    if let Some(field) = &node.field {
        if field.trim().is_empty() || field.chars().count() > MAX_ID_LEN {
            return Err(invalid(
                "Provide a bounded field name for every node in a portable workspace template.",
            ));
        }
        if forbidden_string(field) || decoded_forbidden(field) {
            return Err(forbidden_content());
        }
        if core_forbidden(field) {
            return Err(core_ref());
        }
    }
    if let Some(label) = &node.label {
        if label.trim().is_empty() || label.chars().count() > MAX_LABEL_LEN {
            return Err(invalid(
                "Provide a bounded plain-text label for every node in a portable workspace template.",
            ));
        }
        if forbidden_string(label) || decoded_forbidden(label) {
            return Err(forbidden_content());
        }
    }
    if let Some(text) = &node.text {
        if text.trim().is_empty() || text.chars().count() > MAX_TEXT_LEN {
            return Err(invalid(
                "Provide bounded plain-text content for every node in a portable workspace template.",
            ));
        }
        if forbidden_string(text) || decoded_forbidden(text) {
            return Err(forbidden_content());
        }
    }
    for (name, value) in &node.props {
        if forbidden_key(name) || decoded_key_forbidden(name) {
            return Err(forbidden_content());
        }
        if core_forbidden(name) {
            return Err(core_ref());
        }
        if let NodePropValue::Text(text) = value {
            if forbidden_string(text) || decoded_forbidden(text) {
                return Err(forbidden_content());
            }
            if name == "field" && core_forbidden(text) {
                return Err(core_ref());
            }
            if approved_widget(&node.component).is_some_and(|widget| {
                widget.properties.iter().any(|spec| {
                    spec.name == name.as_str() && matches!(spec.kind, WidgetPropertyKind::Url)
                })
            }) && nested_reference_forbidden(text)
            {
                return Err(forbidden_content());
            }
        }
    }
    for child in &node.children {
        validate_components(child)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TemplatePage {
    pub id: String,
    pub title: String,
    pub route: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<DocumentNode>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkspaceTemplate {
    pub format_version: i64,
    pub registry_version: i64,
    pub title: String,
    pub pages: Vec<TemplatePage>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TemplateBinding {
    pub document_id: String,
    pub page_ids: BTreeMap<String, String>,
    pub node_ids: BTreeMap<String, String>,
    pub field_names: BTreeMap<String, String>,
    pub routes: BTreeMap<String, String>,
}

impl WorkspaceTemplate {
    pub fn parse(value: &serde_json::Value) -> Result<Self, BusinessError> {
        if !bounded_workspace_value(value) {
            return Err(invalid(
                "Provide a bounded portable workspace template without executable content or unknown fields.",
            ));
        }
        if let Some(version) = value.get("formatVersion").and_then(serde_json::Value::as_i64)
            && version != TEMPLATE_FORMAT_VERSION
        {
            return Err(unsupported());
        }
        if let Some(version) = value.get("registryVersion").and_then(serde_json::Value::as_i64)
            && version != WIDGET_REGISTRY_VERSION
        {
            return Err(unsupported());
        }
        scan_value(value)?;
        serde_json::from_value(value.clone()).map_err(|_| {
            invalid("Provide a portable workspace template with allowlisted layout only.")
        })
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.format_version != TEMPLATE_FORMAT_VERSION
            || self.registry_version != WIDGET_REGISTRY_VERSION
        {
            return Err(unsupported());
        }
        if self.title.trim().is_empty() || self.title.chars().count() > MAX_TITLE_LEN {
            return Err(invalid(
                "Provide a bounded plain-text title for a portable workspace template.",
            ));
        }
        if forbidden_string(&self.title) || decoded_forbidden(&self.title) {
            return Err(forbidden_content());
        }
        if self.pages.is_empty() || self.pages.len() > MAX_PAGES {
            return Err(invalid(
                "Provide between 1 and 20 pages in a portable workspace template.",
            ));
        }
        let mut page_ids: BTreeSet<&str> = BTreeSet::new();
        let mut routes: BTreeSet<&str> = BTreeSet::new();
        for page in &self.pages {
            if page.title.trim().is_empty() || page.title.chars().count() > MAX_TITLE_LEN {
                return Err(invalid(
                    "Provide bounded identifiers, titles, and routes for every portable workspace template page.",
                ));
            }
            if forbidden_string(&page.title) || decoded_forbidden(&page.title) {
                return Err(forbidden_content());
            }
            if !bounded(&page.id, MAX_ID_LEN)
                || !safe_route(&page.route)
                || !page_ids.insert(page.id.as_str())
                || !routes.insert(page.route.as_str())
            {
                return Err(invalid(
                    "Provide bounded identifiers, titles, and routes for every portable workspace template page.",
                ));
            }
            if core_forbidden(&page.id) || core_forbidden(&page.route) {
                return Err(core_ref());
            }
            if forbidden_string(&page.route) {
                return Err(forbidden_content());
            }
            if page.children.is_empty() {
                return Err(invalid(
                    "Provide at least one layout node for every portable workspace template page.",
                ));
            }
            for child in &page.children {
                validate_components(child)?;
            }
        }
        Ok(())
    }
}

fn map_field(
    field: &str,
    binding: &TemplateBinding,
    used_fields: &mut BTreeSet<String>,
) -> Result<String, BusinessError> {
    let target = binding.field_names.get(field).ok_or_else(unmapped_id)?;
    used_fields.insert(field.to_owned());
    Ok(target.clone())
}

fn rebound_path(path: &str, binding: &TemplateBinding) -> String {
    let end = path.find(['?', '#']).unwrap_or(path.len());
    let (head, tail) = path.split_at(end);
    let mut best: Option<(&String, &String)> = None;
    for (old, new) in &binding.routes {
        if head == old || head.strip_prefix(old.as_str()).is_some_and(|rest| rest.starts_with('/'))
        {
            if best.as_ref().is_none_or(|(known, _)| old.len() > known.len()) {
                best = Some((old, new));
            }
        }
    }
    match best {
        Some((old, new)) => format!("{new}{}{tail}", &head[old.len()..]),
        None => path.to_owned(),
    }
}

fn rebound_token(token: &str, binding: &TemplateBinding) -> String {
    match token.split_once('=') {
        Some((key, value)) if value.starts_with('/') => {
            format!("{key}=/{}", rebound_path(&value[1..], binding))
        }
        _ => token.to_owned(),
    }
}

fn rebound_fragment(fragment: &str, binding: &TemplateBinding) -> String {
    match fragment.strip_prefix('#') {
        Some(rest) if rest.starts_with('/') => {
            format!("#/{}", rebound_path(&rest[1..], binding))
        }
        _ => fragment.to_owned(),
    }
}

fn rebound_url(text: &str, binding: &TemplateBinding) -> String {
    let Some(rest) = text.strip_prefix('/') else {
        return text.to_owned();
    };
    if binding.routes.is_empty() {
        return text.to_owned();
    }
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let mut out = format!("/{}", rebound_path(&rest[..end], binding));
    let tail = &rest[end..];
    if let Some(query) = tail.strip_prefix('?') {
        let (query, fragment) = match query.find('#') {
            Some(at) => (&query[..at], &query[at..]),
            None => (query, ""),
        };
        out.push('?');
        let mut token = String::new();
        for character in query.chars() {
            if character == '&' || character == ';' {
                out.push_str(&rebound_token(&token, binding));
                out.push(character);
                token.clear();
            } else {
                token.push(character);
            }
        }
        out.push_str(&rebound_token(&token, binding));
        out.push_str(&rebound_fragment(fragment, binding));
    } else {
        out.push_str(&rebound_fragment(tail, binding));
    }
    out
}

fn map_node(
    node: &DocumentNode,
    binding: &TemplateBinding,
    used_nodes: &mut BTreeSet<String>,
    used_fields: &mut BTreeSet<String>,
) -> Result<DocumentNode, BusinessError> {
    let id = binding.node_ids.get(&node.id).ok_or_else(unmapped_id)?;
    used_nodes.insert(node.id.clone());
    let field = node
        .field
        .as_ref()
        .map(|name| map_field(name, binding, used_fields))
        .transpose()?;
    let mut props = node.props.clone();
    if let Some(NodePropValue::Text(text)) = props.get("field").cloned() {
        let mapped = map_field(&text, binding, used_fields)?;
        props.insert("field".to_owned(), NodePropValue::Text(mapped));
    }
    if let Some(widget) = approved_widget(&node.component) {
        for (name, value) in props.iter_mut() {
            let is_url = widget.properties.iter().any(|spec| {
                spec.name == name.as_str() && matches!(spec.kind, WidgetPropertyKind::Url)
            });
            if is_url && let NodePropValue::Text(text) = value {
                *text = rebound_url(text, binding);
            }
        }
    }
    let mut children = Vec::with_capacity(node.children.len());
    for child in &node.children {
        children.push(map_node(child, binding, used_nodes, used_fields)?);
    }
    Ok(DocumentNode {
        id: id.clone(),
        component: node.component.clone(),
        field,
        label: node.label.clone(),
        text: node.text.clone(),
        props,
        children,
    })
}

pub fn export_template(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<WorkspaceTemplate, BusinessError> {
    document.validate(menu, approved)?;
    let template = WorkspaceTemplate {
        format_version: TEMPLATE_FORMAT_VERSION,
        registry_version: WIDGET_REGISTRY_VERSION,
        title: document.title.clone(),
        pages: document
            .pages
            .iter()
            .map(|page: &PageDocument| TemplatePage {
                id: page.id.clone(),
                title: page.title.clone(),
                route: page.route.clone(),
                children: page.children.clone(),
            })
            .collect(),
    };
    template.validate()?;
    let mut identifiers = vec![
        document.company_id.as_str(),
        menu.id.as_str(),
        menu.storage.collection.as_str(),
        document.id.as_str(),
    ];
    identifiers.extend(
        menu.fields
            .iter()
            .map(|field| field.extension_field.as_str()),
    );
    scan_template(&template, &identifiers)?;
    scan_template_private(&template, menu, &[])?;
    Ok(template)
}

pub fn import_template(
    template: &WorkspaceTemplate,
    binding: &TemplateBinding,
    menu: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<WorkspaceDocument, BusinessError> {
    template.validate()?;
    let mut identifiers = vec![
        menu.company_id.as_str(),
        menu.id.as_str(),
        menu.storage.collection.as_str(),
        binding.document_id.as_str(),
    ];
    identifiers.extend(
        menu.fields
            .iter()
            .map(|field| field.extension_field.as_str()),
    );
    scan_template(template, &identifiers)?;
    scan_template_private(template, menu, &[])?;
    for target in binding
        .page_ids
        .values()
        .chain(binding.node_ids.values())
        .chain(binding.field_names.values())
        .chain(std::iter::once(&binding.document_id))
    {
        if target.trim().is_empty() || target.chars().count() > MAX_ID_LEN {
            return Err(invalid(
                "Provide bounded page, node, field, and document identifiers when rebinding a portable workspace template.",
            ));
        }
        if forbidden_string(target) || decoded_forbidden(target) {
            return Err(forbidden_content());
        }
        if core_forbidden(target) {
            return Err(core_ref());
        }
    }
    let value_identifiers: Vec<&str> = identifiers
        .iter()
        .copied()
        .filter(|item| *item != binding.document_id.as_str())
        .collect();
    let (texts, numbers) = private_needles(menu);
    let trusted = trusted_forms(menu, &[]);
    scan_identifier_text(&binding.document_id, &value_identifiers)?;
    scan_private_text(&binding.document_id, &texts, &numbers, &trusted)?;
    for target in binding
        .page_ids
        .values()
        .chain(binding.node_ids.values())
        .chain(binding.field_names.values())
        .chain(binding.routes.values())
    {
        scan_identifier_text(target, &identifiers)?;
        scan_private_text(target, &texts, &numbers, &trusted)?;
    }
    let mut used_pages: BTreeSet<String> = BTreeSet::new();
    let mut used_nodes: BTreeSet<String> = BTreeSet::new();
    let mut used_fields: BTreeSet<String> = BTreeSet::new();
    let mut used_routes: BTreeSet<String> = BTreeSet::new();
    let mut pages = Vec::with_capacity(template.pages.len());
    for page in &template.pages {
        let id = binding.page_ids.get(&page.id).ok_or_else(unmapped_id)?;
        let route = binding.routes.get(&page.route).ok_or_else(unmapped_id)?;
        if !safe_route(route) {
            return Err(invalid(
                "Provide a safe bounded extension route for every portable workspace template page.",
            ));
        }
        if forbidden_string(route) || decoded_forbidden(route) {
            return Err(forbidden_content());
        }
        if core_forbidden(route) {
            return Err(core_ref());
        }
        used_pages.insert(page.id.clone());
        used_routes.insert(page.route.clone());
        let mut children = Vec::with_capacity(page.children.len());
        for child in &page.children {
            children.push(map_node(child, binding, &mut used_nodes, &mut used_fields)?);
        }
        pages.push(PageDocument {
            id: id.clone(),
            title: page.title.clone(),
            route: route.clone(),
            children,
        });
    }
    if binding.page_ids.keys().any(|key| !used_pages.contains(key))
        || binding.node_ids.keys().any(|key| !used_nodes.contains(key))
        || binding
            .field_names
            .keys()
            .any(|key| !used_fields.contains(key))
        || binding.routes.keys().any(|key| !used_routes.contains(key))
    {
        return Err(unused_mapping());
    }
    let document = WorkspaceDocument {
        id: binding.document_id.clone(),
        company_id: menu.company_id.clone(),
        title: template.title.clone(),
        version: 1,
        state: MenuDefinitionState::Draft,
        menu_id: menu.id.clone(),
        pages,
    };
    document.validate(menu, approved)?;
    Ok(document)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuDefinitionState as State, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use serde_json::json;

    fn field(name: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn menu(id: &str, company: &str, collection: &str, fields: Vec<MenuField>) -> MenuDefinition {
        MenuDefinition {
            id: id.to_owned(),
            company_id: company.to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: State::Published,
            storage: MenuStorageBinding {
                collection: collection.to_owned(),
            },
            fields,
        }
    }

    fn source_menu() -> MenuDefinition {
        menu(
            "menu-shift-record",
            "company-a",
            "ext_shift_records",
            vec![
                field("note", MenuFieldKind::Text, "shift.note"),
                field("hours", MenuFieldKind::Number, "shift.hours"),
            ],
        )
    }

    fn target_menu() -> MenuDefinition {
        menu(
            "menu-field-record",
            "company-b",
            "ext_field_records",
            vec![
                field("memo", MenuFieldKind::Text, "field.memo"),
                field("span", MenuFieldKind::Number, "field.span"),
            ],
        )
    }

    fn source_approved() -> ApprovedFields {
        ApprovedFields::new(["shift.note".to_owned(), "shift.hours".to_owned()].into_iter())
    }

    fn target_approved() -> ApprovedFields {
        ApprovedFields::new(["field.memo".to_owned(), "field.span".to_owned()].into_iter())
    }

    fn node(id: &str, component: &str) -> DocumentNode {
        DocumentNode {
            id: id.to_owned(),
            component: component.to_owned(),
            field: None,
            label: None,
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    fn source_document() -> WorkspaceDocument {
        let mut leaf = node("node-note", "menu_field_value");
        leaf.field = Some("note".to_owned());
        leaf.label = Some("Note".to_owned());
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        leaf.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        let mut section = node("node-main", "section");
        section.label = Some("Main".to_owned());
        section.children = vec![leaf];
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company-a".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 3,
            state: State::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn identity_binding() -> TemplateBinding {
        TemplateBinding {
            document_id: "workspace-shift".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-main".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-main".to_owned()),
                ("node-note".to_owned(), "node-note".to_owned()),
            ]),
            field_names: BTreeMap::from([("note".to_owned(), "note".to_owned())]),
            routes: BTreeMap::from([(
                "ext/shift-record".to_owned(),
                "ext/shift-record".to_owned(),
            )]),
        }
    }

    fn rebinding() -> TemplateBinding {
        TemplateBinding {
            document_id: "workspace-copy".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-copy".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-copy-main".to_owned()),
                ("node-note".to_owned(), "node-copy-note".to_owned()),
            ]),
            field_names: BTreeMap::from([("note".to_owned(), "memo".to_owned())]),
            routes: BTreeMap::from([(
                "ext/shift-record".to_owned(),
                "ext/field-record".to_owned(),
            )]),
        }
    }

    fn template_value() -> serde_json::Value {
        json!({
            "formatVersion": 1,
            "registryVersion": 1,
            "title": "Shift workspace",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "label": "Main",
                    "children": [{
                        "id": "node-note",
                        "component": "menu_field_value",
                        "field": "note",
                        "label": "Note",
                        "props": {"show_empty": false, "label": "Note"}
                    }]
                }]
            }]
        })
    }

    #[test]
    fn roundtrip_rebinds_identity_and_always_imports_as_draft() {
        let source = source_document();
        let template = export_template(&source, &source_menu(), &source_approved()).unwrap();
        let encoded = serde_json::to_string(&template).unwrap();
        for carried in [
            "company-a",
            "menu-shift-record",
            "ext_shift_records",
            "companyId",
            "menuId",
            "\"state\"",
            "workspace-shift",
            "shift.note",
        ] {
            assert!(!encoded.contains(carried), "{carried}");
        }
        let mut draft_source = source.clone();
        draft_source.version = 1;
        draft_source.state = State::Draft;
        let same = import_template(
            &template,
            &identity_binding(),
            &source_menu(),
            &source_approved(),
        )
        .unwrap();
        assert_eq!(same, draft_source);
        let rebound =
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        assert_eq!(rebound.id, "workspace-copy");
        assert_eq!(rebound.company_id, "company-b");
        assert_eq!(rebound.menu_id, "menu-field-record");
        assert_eq!(rebound.state, State::Draft);
        assert_eq!(rebound.version, 1);
        assert_eq!(rebound.title, "Shift workspace");
        assert_eq!(rebound.pages[0].id, "page-copy");
        assert_eq!(rebound.pages[0].route, "ext/field-record");
        let section = &rebound.pages[0].children[0];
        assert_eq!(section.id, "node-copy-main");
        let leaf = &section.children[0];
        assert_eq!(leaf.id, "node-copy-note");
        assert_eq!(leaf.field.as_deref(), Some("memo"));
        assert_eq!(
            leaf.props.get("label"),
            Some(&NodePropValue::Text("Note".to_owned()))
        );
        rebound
            .validate(&target_menu(), &target_approved())
            .unwrap();
        let parsed = WorkspaceTemplate::parse(&serde_json::to_value(&template).unwrap()).unwrap();
        assert_eq!(parsed, template);
    }

    #[test]
    fn rejects_unsupported_format_and_registry_versions() {
        for (format_version, registry_version) in [(2, 1), (1, 99), (0, 0)] {
            let mut template =
                export_template(&source_document(), &source_menu(), &source_approved()).unwrap();
            template.format_version = format_version;
            template.registry_version = registry_version;
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_UNSUPPORTED"
            );
        }
    }

    #[test]
    fn parse_rejects_future_versions_before_applying_defaults() {
        let mut future_format = template_value();
        future_format["formatVersion"] = json!(2);
        future_format["pages"][0]
            .as_object_mut()
            .unwrap()
            .remove("children");
        assert_eq!(
            WorkspaceTemplate::parse(&future_format).unwrap_err().code,
            "WORKSPACE_TEMPLATE_UNSUPPORTED"
        );
        let mut future_registry = template_value();
        future_registry["registryVersion"] = json!(99);
        assert_eq!(
            WorkspaceTemplate::parse(&future_registry).unwrap_err().code,
            "WORKSPACE_TEMPLATE_UNSUPPORTED"
        );
        let mut missing_version = template_value();
        missing_version.as_object_mut().unwrap().remove("formatVersion");
        assert_eq!(
            WorkspaceTemplate::parse(&missing_version).unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
        WorkspaceTemplate::parse(&template_value()).unwrap();
    }

    #[test]
    fn parse_rejects_identity_activation_secret_and_action_content() {
        let mut with_company = template_value();
        with_company["companyId"] = json!("company-a");
        assert_eq!(
            WorkspaceTemplate::parse(&with_company).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_state = template_value();
        with_state["pages"][0]["state"] = json!("published");
        assert_eq!(
            WorkspaceTemplate::parse(&with_state).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_secret = template_value();
        with_secret["pages"][0]["children"][0]["props"] = json!({"api_key": "sk-live-123"});
        assert_eq!(
            WorkspaceTemplate::parse(&with_secret).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut with_action = template_value();
        with_action["action"] = json!({"command": "publish"});
        assert_eq!(
            WorkspaceTemplate::parse(&with_action).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );

        let mut nested = json!({"id": "node-0", "component": "text"});
        for depth in 1..=200 {
            nested = json!({"id": format!("node-{depth}"), "component": "section", "children": [nested]});
        }
        let mut deep = template_value();
        deep["pages"][0]["children"] = json!([nested]);
        assert_eq!(
            WorkspaceTemplate::parse(&deep).unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn parse_rejects_secret_and_identity_key_variants() {
        for key in [
            "company_id",
            "menu_id",
            "session_id",
            "api-key",
            "privateKey",
            "accessKey",
            "passwd",
            "passphrase",
            "pwd",
            "bearer",
            "clientSecret",
            "authToken",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["props"] = serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
    }

    #[test]
    fn validate_and_import_reject_unknown_components() {
        for component in [
            "evil_widget",
            "custom_container",
            "Section",
            "SECTION",
            "",
            "menu_html",
            "div",
        ] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_INVALID",
                "{component}"
            );
            assert!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .is_err(),
                "{component}"
            );
        }
        for component in [
            "section",
            "text",
            "menu_field_value",
            "menu_field_list",
            "menu_link",
            "menu_status",
        ] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            template.validate().unwrap();
        }
    }

    #[test]
    fn import_requires_explicit_complete_rebinding() {
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut missing_node = identity_binding();
        missing_node.node_ids.remove("node-note");
        assert_eq!(
            import_template(&template, &missing_node, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut missing_page = identity_binding();
        missing_page.page_ids.clear();
        assert_eq!(
            import_template(&template, &missing_page, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut missing_route = identity_binding();
        missing_route.routes.clear();
        assert_eq!(
            import_template(
                &template,
                &missing_route,
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut missing_field = identity_binding();
        missing_field.field_names.clear();
        assert_eq!(
            import_template(
                &template,
                &missing_field,
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
        let mut unused_route = identity_binding();
        unused_route
            .routes
            .insert("ext/ghost".to_owned(), "ext/ghost-copy".to_owned());
        assert_eq!(
            import_template(&template, &unused_route, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNUSED_MAPPING"
        );
        let mut unused = identity_binding();
        unused
            .node_ids
            .insert("node-ghost".to_owned(), "node-ghost-copy".to_owned());
        assert_eq!(
            import_template(&template, &unused, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_UNUSED_MAPPING"
        );
        let mut colliding = identity_binding();
        colliding
            .node_ids
            .insert("node-note".to_owned(), "node-main".to_owned());
        assert!(
            import_template(&template, &colliding, &source_menu(), &source_approved()).is_err()
        );
        let mut unknown_field = rebinding();
        unknown_field
            .field_names
            .insert("note".to_owned(), "ghost".to_owned());
        assert_eq!(
            import_template(
                &template,
                &unknown_field,
                &target_menu(),
                &target_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
    }

    #[test]
    fn import_rejects_executable_and_unapproved_layout() {
        for component in ["script", "html", "iframe", "menu_html"] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["component"] = json!(component);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .is_err(),
                "{component}"
            );
        }
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["text"] =
            json!("<img src=x onerror=alert(1)>");
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["props"]["default"] = json!("row-value");
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf.as_object_mut().unwrap().remove("field");
        leaf.as_object_mut().unwrap().remove("label");
        leaf["props"] = json!({"label": "Open", "url": "javascript:alert(1)"});
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        value["pages"][0]["route"] = json!("core/shift-record");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        let mut core_binding = identity_binding();
        core_binding.routes = BTreeMap::from([(
            "core/shift-record".to_owned(),
            "core/shift-record".to_owned(),
        )]);
        assert_eq!(
            import_template(&template, &core_binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
    }

    #[test]
    fn export_requires_a_valid_document() {
        let mut document = source_document();
        document.pages[0].children[0].component = "script".to_owned();
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
        let mut document = source_document();
        document.company_id = "company-b".to_owned();
        assert!(export_template(&document, &source_menu(), &source_approved()).is_err());
    }

    #[test]
    fn import_rejects_sensitive_props_and_bad_binding_targets() {
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        for key in ["api_key", "clientSecret", "company_id"] {
            {
                let leaf = &mut template.pages[0].children[0].children[0];
                leaf.props
                    .insert(key.to_owned(), NodePropValue::Text("x".to_owned()));
            }
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            template.pages[0].children[0].children[0].props.remove(key);
        }
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let leaf = &mut template.pages[0].children[0].children[0];
        leaf.field = None;
        leaf.props
            .insert("field".to_owned(), NodePropValue::Text("note".to_owned()));
        let mut binding = rebinding();
        binding
            .field_names
            .insert("note".to_owned(), "ghost".to_owned());
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_UNKNOWN_FIELD"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-main".to_owned(), String::new());
        assert!(import_template(&template, &binding, &source_menu(), &source_approved()).is_err());
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut second = template.pages[0].clone();
        second.id = "page-second".to_owned();
        second.route = "ext/second".to_owned();
        second.children[0].id = "node-second".to_owned();
        second.children[0].children[0].id = "node-second-note".to_owned();
        template.pages.push(second);
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-main".to_owned(), "page-copy".to_owned());
        binding
            .page_ids
            .insert("page-second".to_owned(), "page-copy".to_owned());
        binding
            .node_ids
            .insert("node-second".to_owned(), "node-second".to_owned());
        binding
            .node_ids
            .insert("node-second-note".to_owned(), "node-second-note".to_owned());
        binding
            .routes
            .insert("ext/second".to_owned(), "ext/second".to_owned());
        assert!(import_template(&template, &binding, &source_menu(), &source_approved()).is_err());
    }

    #[test]
    fn import_rebinds_routes_safely_and_rejects_unsafe_targets() {
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let rebound =
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        assert_eq!(rebound.pages[0].route, "ext/field-record");
        assert_ne!(rebound.pages[0].route, template.pages[0].route);
        for unsafe_route in [
            "/ext/field-record",
            "ext//field-record",
            "ext/../field-record",
            "ext/field-record/",
            "EXT/field-record",
            "ext/field record",
            "https://example.com/field-record",
            "",
        ] {
            let mut binding = rebinding();
            binding.routes =
                BTreeMap::from([("ext/shift-record".to_owned(), unsafe_route.to_owned())]);
            assert_eq!(
                import_template(&template, &binding, &target_menu(), &target_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_INVALID",
                "{unsafe_route}"
            );
        }
        let mut core_binding = rebinding();
        core_binding.routes = BTreeMap::from([(
            "ext/shift-record".to_owned(),
            "core/field-record".to_owned(),
        )]);
        assert_eq!(
            import_template(&template, &core_binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut two_pages = template.clone();
        let mut second = two_pages.pages[0].clone();
        second.id = "page-second".to_owned();
        second.route = "ext/second".to_owned();
        second.children[0].id = "node-second".to_owned();
        second.children[0].children[0].id = "node-second-note".to_owned();
        two_pages.pages.push(second);
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-second".to_owned(), "page-second".to_owned());
        binding
            .node_ids
            .insert("node-second".to_owned(), "node-second".to_owned());
        binding
            .node_ids
            .insert("node-second-note".to_owned(), "node-second-note".to_owned());
        binding.routes = BTreeMap::from([
            ("ext/shift-record".to_owned(), "ext/shared".to_owned()),
            ("ext/second".to_owned(), "ext/shared".to_owned()),
        ]);
        assert_eq!(
            import_template(&two_pages, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn validate_rejects_core_routes_ids_components_fields_and_props() {
        for route in [
            "core/shift-record",
            "core_shift-record",
            "ext/core-record",
            "ext/core_shift",
        ] {
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].route = route.to_owned();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_DOCUMENT_CORE_REFERENCE",
                "{route}"
            );
        }
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].id = "core_main".to_owned();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].children[0].id = "core_main".to_owned();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].children[0].component = "core_section".to_owned();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].children[0].children[0].field = Some("core_note".to_owned());
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].children[0]
            .props
            .insert("core_flag".to_owned(), NodePropValue::Boolean(true));
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].children[0].children[0]
            .props
            .insert("field".to_owned(), NodePropValue::Text("core_note".to_owned()));
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
    }

    #[test]
    fn import_rejects_core_binding_target_ids_and_source_route() {
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        for target in ["core_doc", "%63ore_doc"] {
            let mut binding = identity_binding();
            binding.document_id = target.to_owned();
            assert_eq!(
                import_template(&template, &binding, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_DOCUMENT_CORE_REFERENCE",
                "{target}"
            );
        }
        let mut binding = identity_binding();
        binding.page_ids
            .insert("page-main".to_owned(), "core_page".to_owned());
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut binding = identity_binding();
        binding.node_ids
            .insert("node-main".to_owned(), "core_main".to_owned());
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].route = "core/shift-record".to_owned();
        let mut binding = identity_binding();
        binding.routes = BTreeMap::from([(
            "core/shift-record".to_owned(),
            "ext/shift-record".to_owned(),
        )]);
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_CORE_REFERENCE"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding
            .page_ids
            .insert("page-main".to_owned(), "page-core-main".to_owned());
        let imported =
            import_template(&template, &binding, &source_menu(), &source_approved()).unwrap();
        assert_eq!(imported.pages[0].id, "page-core-main");
    }

    #[test]
    fn template_validate_rejects_unsafe_and_duplicate_routes() {
        for unsafe_route in [
            "/ext/x",
            "ext//x",
            "ext/../x",
            "ext/",
            "EXT/x",
            "ext/x y",
            "https://example.com/x",
            "",
        ] {
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].route = unsafe_route.to_owned();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_INVALID",
                "{unsafe_route}"
            );
        }
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut duplicate_route = template.pages[0].clone();
        duplicate_route.id = "page-second".to_owned();
        duplicate_route.children[0].id = "node-second".to_owned();
        duplicate_route.children[0].children[0].id = "node-second-note".to_owned();
        template.pages.push(duplicate_route);
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut duplicate_id = template.pages[0].clone();
        duplicate_id.route = "ext/second".to_owned();
        duplicate_id.children[0].id = "node-second".to_owned();
        duplicate_id.children[0].children[0].id = "node-second-note".to_owned();
        template.pages.push(duplicate_id);
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn parse_validate_and_export_reject_secret_bearing_string_values() {
        for evil in [
            "Password: hunter2",
            "api_key=abc123",
            "Token: abc123",
            "Authorization: Bearer abcdefghij",
            "-----BEGIN PRIVATE KEY----- abc",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signaturepart123",
        ] {
            for position in 0..3 {
                let mut value = template_value();
                let leaf = &mut value["pages"][0]["children"][0]["children"][0];
                match position {
                    0 => leaf["label"] = json!(evil),
                    1 => leaf["text"] = json!(evil),
                    _ => leaf["props"]["label"] = json!(evil),
                }
                assert_eq!(
                    WorkspaceTemplate::parse(&value).unwrap_err().code,
                    "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                    "{evil} at {position}"
                );
            }
        }
        for benign in ["Password reset", "Token count", "Cookie preferences"] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["label"] = json!(benign);
            WorkspaceTemplate::parse(&value).unwrap();
        }
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["label"] = json!("Password: hunter2");
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("Password: hunter2".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("Password: hunter2".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = None;
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("token=abc123".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn export_rejects_source_identifiers_in_string_values() {
        for evil in [
            "company-a note",
            "menu-shift-record note",
            "ext_shift_records note",
            "workspace-shift note",
        ] {
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
    }

    #[test]
    fn validate_and_import_reject_executable_fields_and_secret_binding_targets() {
        for evil in [
            "<script>alert(1)</script>",
            "javascript:alert(1)",
            "token=abc123",
            "Password: hunter2",
        ] {
            let mut value = template_value();
            value["pages"][0]["children"][0]["children"][0]["field"] = json!(evil);
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["field"] = json!("");
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        for evil in [
            "<script>alert(1)</script>",
            "token=abc123",
            "Password: hunter2",
        ] {
            let mut binding = identity_binding();
            binding.document_id = evil.to_owned();
            assert_eq!(
                import_template(&template, &binding, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut binding = identity_binding();
            binding
                .page_ids
                .insert("page-main".to_owned(), evil.to_owned());
            assert_eq!(
                import_template(&template, &binding, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut binding = identity_binding();
            binding
                .node_ids
                .insert("node-note".to_owned(), evil.to_owned());
            assert_eq!(
                import_template(&template, &binding, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut binding = rebinding();
            binding
                .field_names
                .insert("note".to_owned(), evil.to_owned());
            assert_eq!(
                import_template(&template, &binding, &target_menu(), &target_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
    }

    #[test]
    fn import_rejects_binding_targets_embedding_live_identifiers_and_private_defaults() {
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = rebinding();
        binding.document_id = "workspace-company-b".to_owned();
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut binding = rebinding();
        binding
            .page_ids
            .insert("page-main".to_owned(), "ext_field_records".to_owned());
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut binding = rebinding();
        binding
            .node_ids
            .insert("node-note".to_owned(), "company-b-notes".to_owned());
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut binding = rebinding();
        binding.routes = BTreeMap::from([(
            "ext/shift-record".to_owned(),
            "ext/menu-field-record".to_owned(),
        )]);
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut private_target = target_menu();
        private_target.fields[0].default = Some(json!("GlobexFieldMemo"));
        let mut binding = rebinding();
        binding
            .node_ids
            .insert("node-note".to_owned(), "globexfieldmemo-note".to_owned());
        assert_eq!(
            import_template(&template, &binding, &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn parse_and_import_reject_nested_tenant_and_privileged_action_prop_keys() {
        for key in [
            "tenantId",
            "tenant_id",
            "userId",
            "ownerId",
            "organizationId",
            "branchId",
            "documentId",
            "workspaceId",
            "onClick",
            "on_click",
            "clickHandler",
            "actionId",
            "commandId",
            "onSubmit",
            "invoke",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["children"][0]["props"] =
                serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].children[0]
                .props
                .insert(key.to_owned(), NodePropValue::Text("x".to_owned()));
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
    }

    #[test]
    fn export_rejects_hidden_identifiers_in_nested_relation_nodes() {
        let mut link = node("node-link", "menu_link");
        link.props.insert(
            "label".to_owned(),
            NodePropValue::Text("Open source".to_owned()),
        );
        link.props.insert(
            "url".to_owned(),
            NodePropValue::Text(
                "/ext/shift-record?company=company%2Da&menu=menu%2Dshift%2Drecord&collection=ext%5Fshift%5Frecords"
                    .to_owned(),
            ),
        );
        let mut document = source_document();
        document.pages[0].children[0].children.push(link);
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"
        );
        let mut document = source_document();
        let mut text = node("node-deep-text", "text");
        text.text = Some("%2563ompany-a".to_owned());
        let mut deep = node("node-deep", "section");
        deep.children = vec![text];
        document.pages[0].children[0].children.push(deep);
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("company_a records".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("company_a records".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        let mut link = node("node-link", "menu_link");
        link.props.insert(
            "label".to_owned(),
            NodePropValue::Text("Open report".to_owned()),
        );
        link.props.insert(
            "url".to_owned(),
            NodePropValue::Text("/ext/shift-record?from=company%2Dreport".to_owned()),
        );
        document.pages[0].children[0].children.push(link);
        export_template(&document, &source_menu(), &source_approved()).unwrap();
    }

    #[test]
    fn import_rejects_hidden_target_identifiers_and_relation_keys() {
        for evil in [
            "ext%5Ffield%5Frecords memo",
            "company_b memo",
            "binding field.memo here",
            "menu-field-record memo",
            "company%2Db memo",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert_eq!(
                import_template(&template, &rebinding(), &target_menu(), &target_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf.as_object_mut().unwrap().remove("field");
        leaf.as_object_mut().unwrap().remove("label");
        leaf["props"] = json!({
            "label": "Open",
            "url": "/ext/field-record?menu=menu%2Dfield%2Drecord&company=company%2Db"
        });
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let leaf = &mut template.pages[0].children[0].children[0];
        leaf.component = "menu_link".to_owned();
        leaf.field = None;
        leaf.label = None;
        leaf.props = BTreeMap::from([
            ("label".to_owned(), NodePropValue::Text("Open".to_owned())),
            (
                "url".to_owned(),
                NodePropValue::Text(
                    "/ext/field-record?menu=menu%2Dfield%2Drecord&company=company%2Db".to_owned(),
                ),
            ),
        ]);
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        assert_eq!(
            import_template(&template, &rebinding(), &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        for key in [
            "targetCollection",
            "sourceMenuId",
            "relationId",
            "targetKeyField",
            "sourceField",
            "collection",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["children"][0]["props"] =
                serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].children[0]
                .props
                .insert(key.to_owned(), NodePropValue::Text("x".to_owned()));
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("company%2Dreport memo");
        leaf["props"]["label"] = json!("company%2Dreport memo");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
    }

    #[test]
    fn export_and_import_reject_private_defaults_and_audience_tags() {
        let mut private_menu = source_menu();
        private_menu.fields[0].default = Some(json!("Acme night-shift payroll note"));
        private_menu.fields[0].audience = vec!["payroll-auditors".to_owned()];
        private_menu.fields[0].read_audience = vec!["payroll-auditors".to_owned()];
        private_menu.fields[1].default = Some(json!(918273));
        private_menu.fields[1].export_audience = vec!["directors".to_owned()];
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("Acme night-shift payroll note".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("Acme night-shift payroll note".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &private_menu, &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        document.pages[0].children[0].label = Some("payroll-auditors view".to_owned());
        assert_eq!(
            export_template(&document, &private_menu, &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        document.pages[0].children[0].label = Some("batch 918273 closed".to_owned());
        assert_eq!(
            export_template(&document, &private_menu, &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("directors view".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("directors view".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &private_menu, &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut trusted_menu = source_menu();
        trusted_menu.fields[0].default = Some(json!("Note"));
        export_template(&source_document(), &trusted_menu, &source_approved()).unwrap();
        let mut common_menu = source_menu();
        common_menu.fields[0].default = Some(json!("summary"));
        let mut document = source_document();
        document.pages[0].children[0].label = Some("summary".to_owned());
        export_template(&document, &common_menu, &source_approved()).unwrap();
        let mut private_target = target_menu();
        private_target.fields[0].default = Some(json!("Globex field payroll memo"));
        private_target.fields[0].read_audience = vec!["field-auditors".to_owned()];
        private_target.fields[1].default = Some(json!(481516));
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("Globex field payroll memo");
        leaf["props"]["label"] = json!("Globex field payroll memo");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(&template, &rebinding(), &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("field-auditors queue");
        leaf["props"]["label"] = json!("field-auditors queue");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(&template, &rebinding(), &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        value["pages"][0]["children"][0]["label"] = json!("batch 481516 closed");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(&template, &rebinding(), &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        import_template(&template, &rebinding(), &private_target, &target_approved()).unwrap();
    }

    #[test]
    fn parse_and_validate_reject_data_and_audience_prop_keys() {
        for key in [
            "default",
            "defaultValue",
            "example",
            "examples",
            "exampleValue",
            "sample",
            "placeholder",
            "audience",
            "readAudience",
            "export_audience",
            "role",
            "roles",
            "roleHint",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["children"][0]["props"] =
                serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].children[0]
                .props
                .insert(key.to_owned(), NodePropValue::Text("x".to_owned()));
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
    }

    #[test]
    fn import_rejects_nested_encoded_secrets_and_url_references() {
        for evil in [
            "/ext/field-record?next=/core/admin",
            "/ext/field-record?next=%2Fcore%2Fadmin",
            "/ext/field-record#/core/admin",
            "/ext/field-record?next=//evil.example/phish",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["component"] = json!("menu_link");
            leaf.as_object_mut().unwrap().remove("field");
            leaf.as_object_mut().unwrap().remove("label");
            leaf["props"] = json!({"label": "Open", "url": evil});
            let template = WorkspaceTemplate::parse(&value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf.as_object_mut().unwrap().remove("field");
        leaf.as_object_mut().unwrap().remove("label");
        leaf["props"] = json!({"label": "Open", "url": "/ext/field-record?next=https%3A%2F%2Fevil.example/phish"});
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        for evil in ["%74oken%3Dabc123", "%2525252525253Cscript"] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].children[0].children[0].label = Some(evil.to_owned());
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf.as_object_mut().unwrap().remove("field");
        leaf.as_object_mut().unwrap().remove("label");
        leaf["props"] = json!({"label": "Open", "url": "/ext/field-record?from=company%2Dreport"});
        let link = WorkspaceTemplate::parse(&value).unwrap();
        let mut link_binding = identity_binding();
        link_binding.field_names.clear();
        import_template(&link, &link_binding, &source_menu(), &source_approved()).unwrap();
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding.document_id = "%74oken%3Dabc123".to_owned();
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn export_and_import_reject_tenant_relation_and_graph_references() {
        for evil_url in [
            "/ext/field-record?company=company-c",
            "/ext/field-record?%63ompany=company-c",
            "/ext/field-record?menu=menu-other",
            "/ext/field-record?collection=ext_other_records",
            "/ext/field-record?node=node-foreign",
            "/ext/field-record?graph=graph-foreign",
            "/ext/field-record?document=document-foreign",
            "/ext/field-record#page=page-foreign",
            "/ext/field-record?tenant=tenant-c",
            "/ext/field-record?relation=relation-foreign",
            "/ext/field-record?relationId=relation-foreign",
            "/tenant/tenant-c",
            "/ext/field-record?next=/tenant/tenant-c",
            "/ext/field-record?next=%2Ftenant%2Ftenant-c",
            "/ext/field-record#/tenant/tenant-c",
            "/ext/field-record;tenant=tenant-c",
            "/company/company-c",
            "/ext/field-record?next=/menu/menu-other",
            "/ext/field-record?next=/graph/graph-foreign",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["component"] = json!("menu_link");
            leaf.as_object_mut().unwrap().remove("field");
            leaf.as_object_mut().unwrap().remove("label");
            leaf["props"] = json!({"label": "Open", "url": evil_url});
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil_url}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            let leaf = &mut template.pages[0].children[0].children[0];
            leaf.component = "menu_link".to_owned();
            leaf.field = None;
            leaf.label = None;
            leaf.props = BTreeMap::from([
                ("label".to_owned(), NodePropValue::Text("Open".to_owned())),
                ("url".to_owned(), NodePropValue::Text(evil_url.to_owned())),
            ]);
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil_url}"
            );
            let mut binding = identity_binding();
            binding.field_names.clear();
            assert_eq!(
                import_template(&template, &binding, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil_url}"
            );
        }
        for key in [
            "graphId",
            "nodeId",
            "pageId",
            "parentId",
            "sourceId",
            "targetId",
            "tenant",
            "tenantId",
            "relation",
            "relationId",
            "relatedMenu",
            "menu",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("foreign-1"));
            value["pages"][0]["children"][0]["children"][0]["props"] =
                serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
        for evil_url in [
            "/ext/shift-record?graph=graph-source-1",
            "/ext/shift-record?tenant=tenant-source-1",
            "/ext/shift-record?relation=relation-source-1",
            "/tenant/tenant-c",
            "/ext/shift-record?next=/tenant/tenant-c",
        ] {
            let mut document = source_document();
            let mut link = node("node-link", "menu_link");
            link.props
                .insert("label".to_owned(), NodePropValue::Text("Open".to_owned()));
            link.props.insert(
                "url".to_owned(),
                NodePropValue::Text(evil_url.to_owned()),
            );
            document.pages[0].children[0].children.push(link);
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH",
                "{evil_url}"
            );
        }
        let mut document = source_document();
        let mut benign = node("node-link", "menu_link");
        benign
            .props
            .insert("label".to_owned(), NodePropValue::Text("Open".to_owned()));
        benign.props.insert(
            "url".to_owned(),
            NodePropValue::Text("/ext/shift-record?from=company%2Dreport".to_owned()),
        );
        document.pages[0].children[0].children.push(benign);
        let template = export_template(&document, &source_menu(), &source_approved()).unwrap();
        let mut binding = identity_binding();
        binding
            .node_ids
            .insert("node-link".to_owned(), "node-link-copy".to_owned());
        let imported =
            import_template(&template, &binding, &source_menu(), &source_approved()).unwrap();
        assert_eq!(imported.state, State::Draft);
        assert_eq!(
            imported.pages[0].children[0].children[1].props.get("url"),
            Some(&NodePropValue::Text(
                "/ext/shift-record?from=company%2Dreport".to_owned()
            ))
        );
    }

    #[test]
    fn reimport_into_changed_owner_resets_approval_and_scope() {
        let template =
            export_template(&source_document(), &source_menu(), &source_approved()).unwrap();
        let rebound =
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        assert_eq!(rebound.state, State::Draft);
        assert_eq!(rebound.version, 1);
        assert_eq!(rebound.company_id, "company-b");
        assert_eq!(rebound.menu_id, "menu-field-record");
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        for (key, value) in [
            (
                "approvedBy",
                NodePropValue::Text("alice".to_owned()),
            ),
            ("approved", NodePropValue::Boolean(true)),
            ("version", NodePropValue::Number(3)),
            (
                "sourceCompany",
                NodePropValue::Text("company-a".to_owned()),
            ),
        ] {
            template.pages[0].children[0]
                .props
                .insert(key.to_owned(), value);
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            assert_eq!(
                import_template(&template, &rebinding(), &target_menu(), &target_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
            template.pages[0].children[0].props.remove(key);
        }
        let mut value = template_value();
        {
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!("approvedBy: alice");
            leaf["props"]["label"] = json!("approvedBy: alice");
        }
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            import_template(&template, &rebinding(), &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        value["title"] = json!("publishedBy: alice");
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        assert_eq!(
            import_template(&template, &rebinding(), &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = rebinding();
        binding.document_id = "company: company-a".to_owned();
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut binding = rebinding();
        binding
            .field_names
            .insert("note".to_owned(), "state: published".to_owned());
        assert_eq!(
            import_template(&template, &binding, &target_menu(), &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("approvedBy: alice".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("approvedBy: alice".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        for benign in ["Approved notes overview", "Company records"] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        }
    }

    #[test]
    fn parse_rejects_approval_and_source_scope_keys_and_assignments() {
        for key in [
            "approvedBy",
            "approvalStatus",
            "publishedBy",
            "sourceCompany",
            "targetCompany",
            "companyScope",
            "owner",
            "scope",
            "status",
            "version",
            "organization",
        ] {
            let mut value = template_value();
            let mut props = serde_json::Map::new();
            props.insert(key.to_owned(), json!("x"));
            value["pages"][0]["children"][0]["children"][0]["props"] =
                serde_json::Value::Object(props);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
        for evil in [
            "approvedBy: alice",
            "approved_at=2026-01-01",
            "state: published",
            "status: published",
            "company: company-a",
            "tenant: tenant-c",
            "owner: alice",
            "scope: company-a",
            "%61pprovedBy%3Aalice",
            "%2561pproved%253Aalice",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        for key in ["approvedBy", "sourceCompany"] {
            let mut value = template_value();
            value[key] = json!("company-a");
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{key}"
            );
        }
    }

    #[test]
    fn validate_returns_forbidden_for_hostile_template_and_page_titles() {
        for hostile in [
            "publishedBy: alice",
            "approvedBy: alice",
            "%61pprovedBy%3Aalice",
            "<script>alert(1)</script>",
        ] {
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.title = hostile.to_owned();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "template title {hostile}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "template title {hostile}"
            );
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.pages[0].title = hostile.to_owned();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "page title {hostile}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "page title {hostile}"
            );
        }
        for benign in ["Approved notes overview", "Company records"] {
            let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
            template.title = benign.to_owned();
            template.pages[0].title = benign.to_owned();
            template.validate().unwrap();
        }
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.title = String::new();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
        let mut template = WorkspaceTemplate::parse(&template_value()).unwrap();
        template.pages[0].title = String::new();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_INVALID"
        );
    }

    #[test]
    fn import_rejects_executable_and_embedded_sensitive_defaults() {
        for evil in [
            "{\"component\":\"menu_html\"}",
            "[{\"component\":\"menu_html\"}]",
            "&lt;script&gt;alert(1)&lt;/script&gt;",
            "data:text/javascript,alert(1)",
            "default: AcmeSecret123",
            "defaults=AcmeSecret123",
            "token&#61;abc123",
            "default&#58;AcmeSecret123",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut private_target = target_menu();
        private_target.fields[0].default = Some(json!("Globex field payroll memo"));
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("Globex&#32;field payroll memo");
        leaf["props"]["label"] = json!("Globex&#32;field payroll memo");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(&template, &rebinding(), &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("Default preferences");
        leaf["props"]["label"] = json!("Default preferences");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        import_template(
            &template,
            &identity_binding(),
            &source_menu(),
            &source_approved(),
        )
        .unwrap();
    }

    #[test]
    fn rejects_bare_credential_values_in_content_and_binding_routes() {
        for evil in [
            "sk-proj-AbCdEfGhIjKlMnOpQrStUv",
            "AKIAIOSFODNN7EXAMPLE",
            "ghp_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789",
            "xoxb-123456789012-abcdefghijkl",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        let mut value = template_value();
        value["pages"][0]["route"] = json!("ext/sk-proj-abcdefghijklmnop");
        let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
        assert_eq!(
            template.validate().unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding.routes.insert(
            "ext/shift-record".to_owned(),
            "ext/sk-proj-abcdefghijklmnop".to_owned(),
        );
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        for benign in ["ask-notes", "task-overview"] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved(),
            )
            .unwrap();
        }
    }

    #[test]
    fn export_and_import_reject_object_key_defaults_google_keys_and_binding_trust_forgery() {
        let mut keyed_menu = source_menu();
        keyed_menu.fields[0].default = Some(json!({"PayrollCode": "x"}));
        let mut document = source_document();
        document.pages[0].children[0].label = Some("payrollcode".to_owned());
        assert_eq!(
            export_template(&document, &keyed_menu, &source_approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_INVALID"
        );
        let mut value = template_value();
        {
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!("AIzaSyA1234567890abcdefghijklmnopqrstu");
            leaf["props"]["label"] = json!("AIzaSyA1234567890abcdefghijklmnopqrstu");
        }
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut private_target = target_menu();
        private_target.fields[0].default = Some(json!("GlobexFieldMemo"));
        let mut value = template_value();
        {
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["id"] = json!("globexfieldmemo");
            leaf["label"] = json!("GlobexFieldMemo");
            leaf["props"]["label"] = json!("GlobexFieldMemo");
        }
        let mut binding = rebinding();
        binding.node_ids.remove("node-note");
        binding
            .node_ids
            .insert("globexfieldmemo".to_owned(), "node-copy-note".to_owned());
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(&template, &binding, &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn parse_validate_and_import_reject_action_marked_bindings() {
        for evil in [
            "action=publish",
            "Action: delete record",
            "onclick: delete-row",
            "handler=run-submit",
            "command: publish",
        ] {
            for position in 0..3 {
                let mut value = template_value();
                let leaf = &mut value["pages"][0]["children"][0]["children"][0];
                match position {
                    0 => leaf["label"] = json!(evil),
                    1 => leaf["text"] = json!(evil),
                    _ => leaf["props"]["label"] = json!(evil),
                }
                assert_eq!(
                    WorkspaceTemplate::parse(&value).unwrap_err().code,
                    "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                    "{evil} at {position}"
                );
            }
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(&template, &rebinding(), &target_menu(), &target_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        for benign in ["Action items", "Command history", "Event log"] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(&template, &rebinding(), &target_menu(), &target_approved()).unwrap();
        }
    }

    #[test]
    fn export_and_import_reject_spaced_approval_credential_and_operational_assignments() {
        for evil in [
            "approved by alice",
            "Approved by: alice",
            "approvedby alice",
            "published by alice",
            "reviewed by alice",
            "verified by alice",
            "api key: dummy-value",
            "secret key: dummy-value",
            "access key: dummy-value",
            "private key: dummy-value",
            "client secret: dummy-value",
            "company id: company-a",
            "tenant id: tenant-c",
            "organization id: org-c",
            "owner id: alice",
            "session id: session-1",
            "%61pproved%20by%20alice",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        for benign in [
            "Approved notes overview",
            "Published reports overview",
            "Api key management",
            "Company id records",
            "Secret recipes overview",
            "Approved by",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved(),
            )
            .unwrap();
        }
    }

    #[test]
    fn reward_action_field_binding_roundtrips_as_draft_without_source_scope() {
        let mut source_fields = vec![
            field("note", MenuFieldKind::Text, "vip.reward_note"),
            field("reward_action", MenuFieldKind::Text, "vip.reward_action"),
        ];
        source_fields[1].default = Some(json!("pos-txn-98765"));
        let source = menu(
            "menu-vip-reward",
            "company-a",
            "ext_vip_reward_records",
            source_fields,
        );
        let approved_source = ApprovedFields::new(
            [
                "vip.reward_note".to_owned(),
                "vip.reward_action".to_owned(),
            ]
            .into_iter(),
        );
        let mut leaf = node("node-reward", "menu_field_value");
        leaf.field = Some("reward_action".to_owned());
        leaf.label = Some("Reward action".to_owned());
        leaf.props.insert(
            "field".to_owned(),
            NodePropValue::Text("reward_action".to_owned()),
        );
        leaf.props.insert(
            "label".to_owned(),
            NodePropValue::Text("Reward action".to_owned()),
        );
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        let mut section = node("node-main", "section");
        section.label = Some("Main".to_owned());
        section.children = vec![leaf];
        let document = WorkspaceDocument {
            id: "workspace-vip-rewards".to_owned(),
            company_id: "company-a".to_owned(),
            title: "VIP rewards".to_owned(),
            version: 3,
            state: State::Published,
            menu_id: "menu-vip-reward".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Rewards".to_owned(),
                route: "ext/vip-rewards".to_owned(),
                children: vec![section],
            }],
        };
        let template = export_template(&document, &source, &approved_source).unwrap();
        let encoded = serde_json::to_string(&template).unwrap();
        for carried in [
            "company-a",
            "menu-vip-reward",
            "ext_vip_reward_records",
            "vip.reward_action",
            "vip.reward_note",
            "pos-txn-98765",
            "workspace-vip-rewards",
        ] {
            assert!(!encoded.contains(carried), "{carried}");
        }
        let target = menu(
            "menu-vip-gift",
            "company-b",
            "ext_gift_reward_records",
            vec![
                field("memo", MenuFieldKind::Text, "gift.memo"),
                field("reward", MenuFieldKind::Text, "gift.reward_action"),
            ],
        );
        let approved_target = ApprovedFields::new(
            ["gift.memo".to_owned(), "gift.reward_action".to_owned()].into_iter(),
        );
        let binding = TemplateBinding {
            document_id: "workspace-vip-gift".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-gift".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-gift-main".to_owned()),
                ("node-reward".to_owned(), "node-gift-reward".to_owned()),
            ]),
            field_names: BTreeMap::from([("reward_action".to_owned(), "reward".to_owned())]),
            routes: BTreeMap::from([(
                "ext/vip-rewards".to_owned(),
                "ext/vip-gifts".to_owned(),
            )]),
        };
        let imported = import_template(&template, &binding, &target, &approved_target).unwrap();
        assert_eq!(imported.state, State::Draft);
        assert_eq!(imported.version, 1);
        assert_eq!(imported.company_id, "company-b");
        assert_eq!(imported.menu_id, "menu-vip-gift");
        assert_eq!(imported.pages[0].id, "page-gift");
        assert_eq!(imported.pages[0].route, "ext/vip-gifts");
        let bound = &imported.pages[0].children[0].children[0];
        assert_eq!(bound.field.as_deref(), Some("reward"));
        assert_eq!(
            bound.props.get("field"),
            Some(&NodePropValue::Text("reward".to_owned()))
        );
        assert_eq!(
            bound.props.get("label"),
            Some(&NodePropValue::Text("Reward action".to_owned()))
        );
        let mut carried_record = document.clone();
        {
            let leaf = &mut carried_record.pages[0].children[0].children[0];
            leaf.label = Some("pos-txn-98765".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("pos-txn-98765".to_owned()),
            );
        }
        assert_eq!(
            export_template(&carried_record, &source, &approved_source)
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut value = template_value();
        value["pages"][0]["children"][0]["children"][0]["props"]["reward_action"] =
            json!("apply_vip_reward");
        assert_eq!(
            WorkspaceTemplate::parse(&value).unwrap_err().code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn parse_validate_import_and_export_reject_synthetic_examples_and_sale_assignments() {
        for evil in [
            "synthetic-0001",
            "synthetic note 1",
            "example: apply_vip_reward",
            "examples=apply_vip_reward",
            "placeholder=pos-txn-98765",
            "sample: pos-txn-98765",
            "synthetic: pos-txn-98765",
            "transaction id: pos-txn-98765",
            "sale id: pos-txn-98765",
            "action =publish_reward",
            "command : publish_reward",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(&template, &identity_binding(), &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
        }
        for benign in [
            "Synthetic materials overview",
            "Sample reports overview",
            "Example records overview",
            "Placeholder overview",
            "Transaction history overview",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(&template, &identity_binding(), &source_menu(), &source_approved())
                .unwrap();
        }
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        let mut binding = identity_binding();
        binding.document_id = "synthetic-0001".to_owned();
        assert_eq!(
            import_template(&template, &binding, &source_menu(), &source_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
    }

    #[test]
    fn import_rebinds_link_urls_to_target_routes_and_keeps_safe_parts() {
        for (url, expected) in [
            (
                "/ext/shift-record?from=company%2Dreport&next=/ext/shift-record/details#top",
                "/ext/field-record?from=company%2Dreport&next=/ext/field-record/details#top",
            ),
            (
                "/ext/shift-record-extra?from=company%2Dreport",
                "/ext/shift-record-extra?from=company%2Dreport",
            ),
            (
                "/ext/other-page?next=/ext/shift-record",
                "/ext/other-page?next=/ext/field-record",
            ),
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["component"] = json!("menu_link");
            leaf.as_object_mut().unwrap().remove("field");
            leaf.as_object_mut().unwrap().remove("label");
            leaf["props"] = json!({"label": "Open", "url": url});
            let template = WorkspaceTemplate::parse(&value).unwrap();
            let mut binding = rebinding();
            binding.field_names.clear();
            let imported =
                import_template(&template, &binding, &target_menu(), &target_approved()).unwrap();
            assert_eq!(imported.state, State::Draft);
            assert_eq!(imported.pages[0].route, "ext/field-record");
            assert_eq!(
                imported.pages[0].children[0].children[0].props.get("url"),
                Some(&NodePropValue::Text(expected.to_owned())),
                "{url}"
            );
        }
    }

    #[test]
    fn parse_validate_import_and_export_reject_separator_variant_trust_assignments() {
        for evil in [
            "approved-by: alice",
            "approved_by alice",
            "published-by alice",
            "published_by: alice",
            "company_id: company-a",
            "company-id=company-a",
            "owner_id: alice",
            "secret-key: dummy-value",
            "api_key: dummy-value",
            "approved.by: alice",
            "company.id: company-a",
            "approved  by: alice",
            "approved\tby: alice",
            "synthetic_0001",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(evil);
            leaf["props"]["label"] = json!(evil);
            assert_eq!(
                WorkspaceTemplate::parse(&value).unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let template: WorkspaceTemplate = serde_json::from_value(value).unwrap();
            assert_eq!(
                template.validate().unwrap_err().code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            assert_eq!(
                import_template(
                    &template,
                    &identity_binding(),
                    &source_menu(),
                    &source_approved()
                )
                .unwrap_err()
                .code,
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT",
                "{evil}"
            );
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(evil.to_owned());
                leaf.props
                    .insert("label".to_owned(), NodePropValue::Text(evil.to_owned()));
            }
            let expected = if evil.contains('\t') {
                "WORKSPACE_DOCUMENT_INVALID"
            } else {
                "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
            };
            assert_eq!(
                export_template(&document, &source_menu(), &source_approved())
                    .unwrap_err()
                    .code,
                expected,
                "{evil}"
            );
        }
        for benign in [
            "Company-id records overview",
            "Company.id records overview",
            "Owner_id field guide",
            "Approved notes overview",
        ] {
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(
                &template,
                &identity_binding(),
                &source_menu(),
                &source_approved(),
            )
            .unwrap();
        }
        let mut money_menu = source_menu();
        money_menu.fields[1].default = Some(json!(19.99));
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["label"] = json!("Total 19.99");
        leaf["props"]["label"] = json!("Total 19.99");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        assert_eq!(
            import_template(
                &template,
                &identity_binding(),
                &money_menu,
                &source_approved()
            )
            .unwrap_err()
            .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let mut document = source_document();
        {
            let leaf = &mut document.pages[0].children[0].children[0];
            leaf.label = Some("Total 19.99".to_owned());
            leaf.props.insert(
                "label".to_owned(),
                NodePropValue::Text("Total 19.99".to_owned()),
            );
        }
        assert_eq!(
            export_template(&document, &money_menu, &source_approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_INVALID"
        );
        for (default, benign) in [
            (json!(2024), "Release 20240 notes"),
            (json!(1999), "Total 1.999"),
        ] {
            let mut menu = source_menu();
            menu.fields[1].default = Some(default);
            let mut value = template_value();
            let leaf = &mut value["pages"][0]["children"][0]["children"][0];
            leaf["label"] = json!(benign);
            leaf["props"]["label"] = json!(benign);
            let template = WorkspaceTemplate::parse(&value).unwrap();
            import_template(
                &template,
                &identity_binding(),
                &menu,
                &source_approved(),
            )
            .unwrap();
            let mut document = source_document();
            {
                let leaf = &mut document.pages[0].children[0].children[0];
                leaf.label = Some(benign.to_owned());
                leaf.props.insert(
                    "label".to_owned(),
                    NodePropValue::Text(benign.to_owned()),
                );
            }
            export_template(&document, &menu, &source_approved()).unwrap();
        }
    }

    #[test]
    fn import_rejects_real_row_hidden_behind_binding_placeholder() {
        let mut private_target = target_menu();
        private_target.fields[0].default = Some(json!("Globex field payroll memo"));
        let mut value = template_value();
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["field"] = json!("Globex field payroll memo");
        leaf["label"] = json!("Globex field payroll memo");
        leaf["props"]["label"] = json!("Globex field payroll memo");
        let template = WorkspaceTemplate::parse(&value).unwrap();
        let mut binding = rebinding();
        binding.field_names = BTreeMap::from([(
            "Globex field payroll memo".to_owned(),
            "memo".to_owned(),
        )]);
        assert_eq!(
            import_template(&template, &binding, &private_target, &target_approved())
                .unwrap_err()
                .code,
            "WORKSPACE_TEMPLATE_FORBIDDEN_CONTENT"
        );
        let template = WorkspaceTemplate::parse(&template_value()).unwrap();
        import_template(&template, &rebinding(), &private_target, &target_approved()).unwrap();
    }
}
