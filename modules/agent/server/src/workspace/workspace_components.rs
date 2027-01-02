use crate::supplementary_menu::domain_supplementary_menu::{MenuDefinition, MenuFieldKind, core_reference, identifier};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const WIDGET_REGISTRY_VERSION: i64 = 1;
pub const MAX_WIDGET_PROPERTIES: usize = 16;
const MAX_ID_LEN: usize = 180;
const MAX_TEXT_LEN: usize = 120;
const MAX_URL_LEN: usize = 500;
const MAX_JSON_DEPTH: usize = 32;
const MAX_JSON_VALUES: usize = 8192;
const MAX_JSON_ITEMS: usize = 256;
const MAX_JSON_TEXT: usize = 8192;
const MAX_JSON_CHARS: usize = 1_048_576;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_WIDGET_INVALID", message)
}

fn unknown_widget() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_UNKNOWN",
        "The widget type is not an approved supplementary workspace widget.",
    )
}

fn unknown_property() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
        "The widget includes a property that the approved widget definition does not declare.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_TYPE_MISMATCH",
        "A widget property value does not match the declared property type.",
    )
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_REQUIRED_MISSING",
        "A required widget property is missing.",
    )
}

fn markup_rejected() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_MARKUP_REJECTED",
        "Widget properties must be plain typed values without markup or script content.",
    )
}

fn unsafe_url() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_UNSAFE_URL",
        "Provide an https URL or a rooted path without embedded credentials.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_WIDGET_VERSION_MISMATCH",
        "Use the version of the approved widget definition.",
    )
}

fn menu_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_WIDGET_MENU_MISMATCH",
        "Bind the widget only to the supplementary menu it names.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_UNKNOWN_FIELD",
        "The widget binds a field that is not in the supplementary menu.",
    )
}

fn field_kind_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_WIDGET_FIELD_KIND_MISMATCH",
        "The bound supplementary menu field kind is not accepted by the widget.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max
}

fn pct_decode_lenient(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if let Some(&high) = bytes.get(index + 1) {
                if let Some(&low) = bytes.get(index + 2) {
                    if let (Some(high), Some(low)) =
                        ((high as char).to_digit(16), (low as char).to_digit(16))
                    {
                        decoded.push((high * 16 + low) as u8);
                        index += 3;
                        continue;
                    }
                }
            }
        }
        decoded.push(bytes[index]);
        index += 1;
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
        "period" => Some('.'),
        "dash" => Some('-'),
        "quest" => Some('?'),
        "num" => Some('#'),
        "commat" => Some('@'),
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

fn normalized_text(value: &str) -> Option<String> {
    let mut current = value.to_owned();
    for _ in 0..4 {
        let next = entity_decode(&pct_decode_lenient(&current));
        if next == current {
            return Some(current);
        }
        current = next;
    }
    let next = entity_decode(&pct_decode_lenient(&current));
    if next == current {
        Some(current)
    } else {
        None
    }
}

fn has_uri_scheme(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let boundary = index == 0
            || matches!(
                bytes[index - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b'(' | b'{' | b'[' | b'=' | b'<'
                    | b'>'
            );
        if boundary && bytes[index].is_ascii_alphabetic() {
            let mut end = index + 1;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric()
                    || matches!(bytes[end], b'+' | b'-' | b'.'))
            {
                end += 1;
            }
            if end > index + 1
                && bytes.get(end) == Some(&b':')
                && bytes
                    .get(end + 1)
                    .is_some_and(|next| !next.is_ascii_whitespace())
            {
                return true;
            }
            index = end.max(index + 1);
            continue;
        }
        index += 1;
    }
    false
}

fn executable_form(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let trimmed = value.trim();
    let json_shaped = (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    if json_shaped
        && serde_json::from_str::<Value>(trimmed)
            .is_ok_and(|parsed| parsed.is_object() || parsed.is_array())
    {
        return true;
    }
    value.chars().any(|c| c == '<' || c == '>')
        || value.contains("{{")
        || value.contains("}}")
        || value.contains('\\')
        || lower.contains("javascript:")
        || lower.contains("vbscript:")
        || lower.contains("data:text/html")
        || lower.contains("://")
        || has_uri_scheme(&lower)
        || value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}

pub(super) fn executable(value: &str) -> bool {
    if executable_form(value) {
        return true;
    }
    let Some(normalized) = normalized_text(value) else {
        return true;
    };
    normalized != value && executable_form(&normalized)
}

fn id_ok(value: &str) -> bool {
    bounded(value, MAX_ID_LEN)
        && !executable(value)
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn contains_markup(value: &str) -> bool {
    let mut chars = value.chars().peekable();
    while let Some(character) = chars.next() {
        if character == '<'
            && matches!(chars.peek(), Some(next) if next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'))
        {
            return true;
        }
    }
    let lowered = value.to_ascii_lowercase();
    lowered.contains("javascript:")
        || lowered.contains("vbscript:")
        || lowered.contains("data:text/html")
}

fn core_segment(segment: &str) -> bool {
    let segment = segment.to_ascii_lowercase();
    segment == "core"
        || segment.starts_with("core_")
        || segment.starts_with("core-")
        || segment.starts_with("core.")
        || segment.ends_with(".core")
        || segment.contains(".core.")
}

fn pct_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = (*bytes.get(index + 1)? as char).to_digit(16)?;
            let low = (*bytes.get(index + 2)? as char).to_digit(16)?;
            decoded.push((high * 16 + low) as u8);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn fully_decoded(value: &str) -> Option<String> {
    let mut current = value.to_owned();
    for _ in 0..4 {
        let next = pct_decode(&current)?;
        if next == current {
            return Some(current);
        }
        current = next;
    }
    None
}

const URL_PARAMETER_KEYS: &[&str] = &[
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
];

const URL_ACTION_KEYS: &[&str] = &[
    "action",
    "actions",
    "command",
    "commands",
    "handler",
    "script",
    "html",
    "onclick",
    "onsubmit",
    "invoke",
    "execute",
];

fn reserved_url_token(token: &str) -> bool {
    let normalized: String = token
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    URL_PARAMETER_KEYS.contains(&normalized.as_str())
}

fn action_url_key(key: &str) -> bool {
    let normalized: String = key
        .to_lowercase()
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect();
    URL_ACTION_KEYS.contains(&normalized.as_str())
}

fn decoded_path_ok(path: &str) -> bool {
    let Some(decoded) = fully_decoded(path) else {
        return false;
    };
    let Some(decoded) = normalized_text(&decoded) else {
        return false;
    };
    if decoded.contains('\\')
        || decoded
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '<' || c == '>')
    {
        return false;
    }
    let plain = decoded.split(['?', '#']).next().unwrap_or_default();
    let lowered = decoded.to_ascii_lowercase();
    !plain.contains("//")
        && !lowered.contains("javascript:")
        && !lowered.contains("vbscript:")
        && !lowered.contains("data:text/html")
        && !lowered.contains("{{")
        && !lowered.contains("}}")
        && plain.split('/').all(|segment| segment != ".." && segment != ".")
        && decoded
            .split(['/', '?', '#', '&', '=', ';'])
            .all(|token| !core_segment(token) && !reserved_url_token(token))
        && decoded.split(['?', '#']).skip(1).all(|part| {
            part.split(['&', ';'])
                .all(|pair| !action_url_key(pair.split('=').next().unwrap_or_default()))
        })
}

fn encoded_segment_ok(path: &str) -> bool {
    path.split('/').all(|segment| {
        if !segment.contains('%') {
            return true;
        }
        match pct_decode(segment) {
            None => false,
            Some(decoded) => {
                decoded != ".."
                    && !decoded.contains('/')
                    && !decoded.contains('\\')
                    && !decoded.contains('%')
                    && !decoded
                        .chars()
                        .any(|character| character.is_control() || character.is_whitespace())
            }
        }
    })
}

fn url_path_ok(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("//")
        && !path.contains('\\')
        && encoded_segment_ok(path)
        && path.split('/').all(|segment| segment != "..")
        && path.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'.'
                        | b'_'
                        | b'~'
                        | b'/'
                        | b'%'
                        | b'?'
                        | b'&'
                        | b'='
                        | b'#'
                        | b'+'
                        | b','
                        | b':'
                        | b';'
                )
        })
        && decoded_path_ok(path)
}

fn safe_url(value: &str) -> bool {
    if !bounded(value, MAX_URL_LEN)
        || contains_markup(value)
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        || value.contains('\\')
    {
        return false;
    }
    if let Some(path) = value.strip_prefix('/') {
        return !path.starts_with('/') && (path.is_empty() || url_path_ok(&format!("/{path}")));
    }
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let path = &rest[authority_end..];
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or_default();
    let port_ok = match authority.split_once(':') {
        None => true,
        Some((_, port)) => {
            !port.is_empty()
                && port.len() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port
                    .parse::<u32>()
                    .is_ok_and(|value| (1..=65535).contains(&value))
        }
    };
    let host_ok = host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    });
    port_ok && host_ok && (path.is_empty() || url_path_ok(path))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetPropertyKind {
    Text,
    Integer { min: Option<i64>, max: Option<i64> },
    Boolean,
    Url,
    Field,
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetPropertySpec {
    pub name: &'static str,
    pub kind: WidgetPropertyKind,
    pub required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApprovedWidget {
    pub name: &'static str,
    pub version: i64,
    pub properties: &'static [WidgetPropertySpec],
    pub field_kinds: &'static [MenuFieldKind],
}

const FIELD_VALUE_PROPERTIES: &[WidgetPropertySpec] = &[
    WidgetPropertySpec {
        name: "field",
        kind: WidgetPropertyKind::Field,
        required: true,
    },
    WidgetPropertySpec {
        name: "label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
    WidgetPropertySpec {
        name: "show_empty",
        kind: WidgetPropertyKind::Boolean,
        required: false,
    },
];

const FIELD_LIST_PROPERTIES: &[WidgetPropertySpec] = &[
    WidgetPropertySpec {
        name: "field",
        kind: WidgetPropertyKind::Field,
        required: true,
    },
    WidgetPropertySpec {
        name: "label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
    WidgetPropertySpec {
        name: "max_items",
        kind: WidgetPropertyKind::Integer {
            min: Some(1),
            max: Some(100),
        },
        required: false,
    },
];

const LINK_PROPERTIES: &[WidgetPropertySpec] = &[
    WidgetPropertySpec {
        name: "label",
        kind: WidgetPropertyKind::Text,
        required: true,
    },
    WidgetPropertySpec {
        name: "url",
        kind: WidgetPropertyKind::Url,
        required: true,
    },
    WidgetPropertySpec {
        name: "target",
        kind: WidgetPropertyKind::Choice(&["_self", "_blank"]),
        required: false,
    },
];

const STATUS_PROPERTIES: &[WidgetPropertySpec] = &[
    WidgetPropertySpec {
        name: "field",
        kind: WidgetPropertyKind::Field,
        required: true,
    },
    WidgetPropertySpec {
        name: "label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
    WidgetPropertySpec {
        name: "true_label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
    WidgetPropertySpec {
        name: "false_label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
];

const FORM_PROPERTIES: &[WidgetPropertySpec] = &[
    WidgetPropertySpec {
        name: "label",
        kind: WidgetPropertyKind::Text,
        required: false,
    },
];

const ALL_FIELD_KINDS: &[MenuFieldKind] = &[
    MenuFieldKind::Text,
    MenuFieldKind::Number,
    MenuFieldKind::Money,
    MenuFieldKind::Boolean,
    MenuFieldKind::Date,
];

pub const APPROVED_WIDGETS: &[ApprovedWidget] = &[
    ApprovedWidget {
        name: "menu_field_value",
        version: 1,
        properties: FIELD_VALUE_PROPERTIES,
        field_kinds: ALL_FIELD_KINDS,
    },
    ApprovedWidget {
        name: "menu_field_list",
        version: 1,
        properties: FIELD_LIST_PROPERTIES,
        field_kinds: ALL_FIELD_KINDS,
    },
    ApprovedWidget {
        name: "menu_link",
        version: 1,
        properties: LINK_PROPERTIES,
        field_kinds: &[],
    },
    ApprovedWidget {
        name: "menu_status",
        version: 1,
        properties: STATUS_PROPERTIES,
        field_kinds: &[MenuFieldKind::Boolean],
    },
    ApprovedWidget {
        name: "menu_form",
        version: 1,
        properties: FORM_PROPERTIES,
        field_kinds: &[],
    },
];

pub fn approved_widget(name: &str) -> Option<&'static ApprovedWidget> {
    APPROVED_WIDGETS.iter().find(|widget| widget.name == name)
}

pub fn supported_widget(name: &str) -> bool {
    approved_widget(name).is_some()
}

#[derive(Clone, Debug, PartialEq)]
pub enum WidgetPropertyValue {
    Text(String),
    Integer(i64),
    Boolean(bool),
    Url(String),
    Field(String),
    Choice(String),
    Clear,
}

impl WidgetPropertyValue {
    pub fn as_json(&self) -> Value {
        match self {
            Self::Text(value) | Self::Url(value) | Self::Field(value) | Self::Choice(value) => {
                Value::String(value.clone())
            }
            Self::Integer(value) => Value::from(*value),
            Self::Boolean(value) => Value::from(*value),
            Self::Clear => Value::Null,
        }
    }
}

fn property_value(
    spec: &WidgetPropertySpec,
    value: &Value,
) -> Result<WidgetPropertyValue, BusinessError> {
    if value.is_null() {
        return if spec.required {
            Err(type_mismatch())
        } else {
            Ok(WidgetPropertyValue::Clear)
        };
    }
    match spec.kind {
        WidgetPropertyKind::Text => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if executable(text) {
                return Err(markup_rejected());
            }
            if !bounded(text, MAX_TEXT_LEN) || text.chars().any(char::is_control) {
                return Err(invalid(
                    "Provide bounded plain-text widget property values.",
                ));
            }
            Ok(WidgetPropertyValue::Text(text.to_owned()))
        }
        WidgetPropertyKind::Integer { min, max } => {
            let number = value.as_i64().ok_or_else(type_mismatch)?;
            if min.is_some_and(|bound| number < bound) || max.is_some_and(|bound| number > bound) {
                return Err(invalid(
                    "Provide a widget property value within the declared bounds.",
                ));
            }
            Ok(WidgetPropertyValue::Integer(number))
        }
        WidgetPropertyKind::Boolean => value
            .as_bool()
            .map(WidgetPropertyValue::Boolean)
            .ok_or_else(type_mismatch),
        WidgetPropertyKind::Url => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if !safe_url(text) {
                return Err(unsafe_url());
            }
            Ok(WidgetPropertyValue::Url(text.to_owned()))
        }
        WidgetPropertyKind::Field => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if !identifier(text) || core_reference(text) {
                return Err(invalid(
                    "Bind widget properties only to supplementary menu field names.",
                ));
            }
            Ok(WidgetPropertyValue::Field(text.to_owned()))
        }
        WidgetPropertyKind::Choice(allowed) => {
            let text = value.as_str().ok_or_else(type_mismatch)?;
            if !allowed.contains(&text) {
                return Err(invalid("Provide an allowed widget property value."));
            }
            Ok(WidgetPropertyValue::Choice(text.to_owned()))
        }
    }
}

fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, canonical(value)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        value => value,
    }
}

pub(super) fn bounded_workspace_value(value: &Value) -> bool {
    fn walk(value: &Value, depth: usize, values: &mut usize, chars: &mut usize) -> bool {
        if depth > MAX_JSON_DEPTH || *values == 0 {
            return false;
        }
        *values -= 1;
        match value {
            Value::Object(map) => {
                map.len() <= MAX_JSON_ITEMS
                    && map.iter().all(|(name, item)| {
                        let name_len = name.chars().count();
                        if name_len > MAX_JSON_TEXT || *chars <= name_len {
                            return false;
                        }
                        *chars -= name_len;
                        walk(item, depth + 1, values, chars)
                    })
            }
            Value::Array(items) => {
                items.len() <= MAX_JSON_ITEMS
                    && items
                        .iter()
                        .all(|item| walk(item, depth + 1, values, chars))
            }
            Value::String(text) => {
                let len = text.chars().count();
                if len > MAX_JSON_TEXT || *chars <= len {
                    return false;
                }
                *chars -= len;
                true
            }
            _ => true,
        }
    }
    walk(value, 0, &mut MAX_JSON_VALUES, &mut MAX_JSON_CHARS)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedWidget {
    pub id: String,
    pub company_id: String,
    pub widget: String,
    pub version: i64,
    pub menu_id: Option<String>,
    pub properties: BTreeMap<String, WidgetPropertyValue>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WidgetInstance {
    pub id: String,
    pub company_id: String,
    pub widget: String,
    #[serde(default)]
    pub version: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu_id: Option<String>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

impl WidgetInstance {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        if !bounded_workspace_value(value) {
            return Err(invalid(
                "Provide a bounded declarative supplementary widget without executable content.",
            ));
        }
        let instance: Self = serde_json::from_value(value.clone()).map_err(|_| {
            invalid("Provide a declarative supplementary widget without executable content.")
        })?;
        instance.validate()?;
        Ok(instance)
    }

    fn specification(&self) -> Result<&'static ApprovedWidget, BusinessError> {
        if !id_ok(&self.id) || !id_ok(&self.company_id) {
            return Err(invalid("Provide a widget id and Company scope."));
        }
        if self.properties.len() > MAX_WIDGET_PROPERTIES {
            return Err(invalid("Provide at most 16 widget properties."));
        }
        let widget = approved_widget(&self.widget).ok_or_else(unknown_widget)?;
        if self.version < 1 {
            return Err(invalid(
                "Provide a supplementary widget version of at least 1.",
            ));
        }
        if self.version != widget.version {
            return Err(version_mismatch());
        }
        if let Some(menu_id) = &self.menu_id {
            if !id_ok(menu_id) || core_reference(menu_id) {
                return Err(invalid("Provide a bounded supplementary menu id."));
            }
        }
        Ok(widget)
    }

    fn typed_properties(
        &self,
        widget: &ApprovedWidget,
    ) -> Result<BTreeMap<String, WidgetPropertyValue>, BusinessError> {
        let mut typed = BTreeMap::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (name, value) in &self.properties {
            if !identifier(name) {
                return Err(invalid("Provide snake_case widget property names."));
            }
            let spec = widget
                .properties
                .iter()
                .find(|spec| spec.name == name.as_str())
                .ok_or_else(unknown_property)?;
            seen.insert(spec.name);
            typed.insert(name.clone(), property_value(spec, value)?);
        }
        for spec in widget.properties {
            if spec.required && !seen.contains(spec.name) {
                return Err(required_missing());
            }
        }
        Ok(typed)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let widget = self.specification()?;
        self.typed_properties(widget)?;
        Ok(())
    }

    pub fn validate_typed(&self) -> Result<ValidatedWidget, BusinessError> {
        let widget = self.specification()?;
        let properties = self.typed_properties(widget)?;
        Ok(ValidatedWidget {
            id: self.id.clone(),
            company_id: self.company_id.clone(),
            widget: self.widget.clone(),
            version: self.version,
            menu_id: self.menu_id.clone(),
            properties,
        })
    }

    pub fn validate_for_version(&self, expected_version: i64) -> Result<(), BusinessError> {
        self.validate()?;
        if expected_version < 1 || expected_version != self.version {
            return Err(version_mismatch());
        }
        Ok(())
    }

    pub fn validate_for_menu(
        &self,
        definition: &MenuDefinition,
    ) -> Result<ValidatedWidget, BusinessError> {
        let validated = self.validate_typed()?;
        if self.company_id != definition.company_id
            || self.menu_id.as_deref() != Some(definition.id.as_str())
        {
            return Err(menu_mismatch());
        }
        let widget = approved_widget(&self.widget).ok_or_else(unknown_widget)?;
        for value in validated.properties.values() {
            let WidgetPropertyValue::Field(field) = value else {
                continue;
            };
            let bound = definition
                .fields
                .iter()
                .find(|candidate| candidate.name == *field)
                .ok_or_else(unknown_field)?;
            if !widget.field_kinds.contains(&bound.kind) {
                return Err(field_kind_mismatch());
            }
        }
        Ok(validated)
    }

    pub fn content_hash(&self) -> String {
        let value =
            serde_json::to_value(self).expect("widget instance must serialize for content hashing");
        let bytes = serde_json::to_vec(&canonical(value))
            .expect("canonical widget instance must serialize for content hashing");
        ring::digest::digest(&ring::digest::SHA256, &bytes)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::supplementary_menu::domain_supplementary_menu::{MenuDefinitionState, MenuField, MenuStorageBinding};
    use super::*;
    use serde_json::json;

    fn instance(widget: &str, properties: Value) -> WidgetInstance {
        WidgetInstance {
            id: "widget-shift-note".to_owned(),
            company_id: "company".to_owned(),
            widget: widget.to_owned(),
            version: 1,
            menu_id: Some("menu-shift-record".to_owned()),
            properties: properties
                .as_object()
                .map(|object| {
                    object
                        .iter()
                        .map(|(name, value)| (name.clone(), value.clone()))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn field_value() -> WidgetInstance {
        instance(
            "menu_field_value",
            json!({"field": "note", "label": "Note", "show_empty": true}),
        )
    }

    fn menu() -> MenuDefinition {
        let field = |name: &str, kind: MenuFieldKind, extension: &str| MenuField {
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
        };
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", MenuFieldKind::Text, "shift.note"),
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
                field("amount", MenuFieldKind::Number, "shift.amount"),
                field("price", MenuFieldKind::Money, "shift.price"),
                field("due", MenuFieldKind::Date, "shift.due"),
            ],
        }
    }

    #[test]
    fn accepts_typed_properties_from_json() {
        let value = json!({
            "id": "widget-shift-note",
            "companyId": "company",
            "widget": "menu_field_list",
            "version": 1,
            "menuId": "menu-shift-record",
            "properties": {"field": "note", "label": "Notes", "max_items": 25}
        });
        let parsed = WidgetInstance::parse(&value).unwrap();
        let validated = parsed.validate_typed().unwrap();
        assert_eq!(
            validated.properties.get("max_items"),
            Some(&WidgetPropertyValue::Integer(25))
        );
        assert_eq!(
            validated.properties.get("field"),
            Some(&WidgetPropertyValue::Field("note".to_owned()))
        );
        field_value().validate().unwrap();
        assert!(supported_widget("menu_link"));
        assert!(supported_widget("menu_form"));
        assert!(!supported_widget("menu_html"));
        assert_eq!(
            approved_widget("menu_status").unwrap().version,
            WIDGET_REGISTRY_VERSION
        );
        assert_eq!(
            approved_widget("menu_form").unwrap().version,
            WIDGET_REGISTRY_VERSION
        );
    }

    #[test]
    fn rejects_unknown_widgets_and_versions() {
        let mut widget = field_value();
        widget.widget = "menu_html".to_owned();
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_UNKNOWN"
        );
        let mut widget = field_value();
        widget.version = 2;
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_VERSION_MISMATCH"
        );
        let mut widget = field_value();
        widget.version = 0;
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
        assert_eq!(
            field_value().validate_for_version(9).unwrap_err().code,
            "WORKSPACE_WIDGET_VERSION_MISMATCH"
        );
        field_value().validate_for_version(1).unwrap();
    }

    #[test]
    fn rejects_unknown_properties_and_executable_keys() {
        for name in ["script", "html", "on_click", "style"] {
            let mut widget = field_value();
            widget
                .properties
                .insert(name.to_owned(), Value::String("alert(1)".to_owned()));
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
                "{name}"
            );
        }
        let mut widget = field_value();
        widget
            .properties
            .insert("label".to_owned(), json!({"nested": true}));
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
    }

    #[test]
    fn rejects_executable_content_at_parse() {
        for value in [
            json!({"id": "w", "companyId": "c", "widget": "menu_link", "version": 1,
                   "script": "alert(1)",
                   "properties": {"label": "Open", "url": "/menus"}}),
            json!({"id": "w", "companyId": "c", "widget": "menu_link", "version": 1,
                   "html": "<b>x</b>",
                   "properties": {"label": "Open", "url": "/menus"}}),
            json!({"id": "w", "companyId": "c", "widget": "menu_link", "version": 1,
                   "properties": {"label": "Open", "url": "/menus"},
                   "onClick": "alert(1)"}),
        ] {
            assert_eq!(
                WidgetInstance::parse(&value).unwrap_err().code,
                "WORKSPACE_WIDGET_INVALID",
                "{value}"
            );
        }
    }

    #[test]
    fn rejects_markup_in_text_properties() {
        for label in [
            "<script>alert(1)</script>",
            "<b>Note</b>",
            "<img src=x onerror=alert(1)>",
            "{{7*7}}",
            "https://example.com",
            "x > y",
        ] {
            let mut widget = field_value();
            widget
                .properties
                .insert("label".to_owned(), Value::String(label.to_owned()));
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_MARKUP_REJECTED",
                "{label}"
            );
        }
        let mut widget = field_value();
        widget
            .properties
            .insert("label".to_owned(), Value::String("5 < 10".to_owned()));
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_MARKUP_REJECTED"
        );
    }

    #[test]
    fn rejects_unsafe_urls_and_accepts_safe_ones() {
        for url in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>x</b>",
            "http://example.com/menus",
            "//evil.example/menus",
            "https://user:pass@example.com/menus",
            "https://",
            "menus/shift",
            "https://exa mple.com/menus",
            "/menus/../secret",
            "/core/admin",
            "/menus/core_admin",
            "/%63ore/admin",
            "/menus/%2e%2e/secret",
            "/menus/%2e%2e%2fsecret",
            "/menus/..%2fsecret",
            "/menus/%5csecret",
            "/menus/%252e%252e/secret",
            "https://example.com:0/menus",
            "https://example.com:65536/menus",
            "https://example.com:99999/menus",
            "https://sub.example.com:443/core",
            "/menus/a%2fb",
            "/menus/%252d",
            "https://example.com/a%2fb",
            "https://example..com/menus",
            "https://-example.com/menus",
            "https://example-.com/menus",
        ] {
            let widget = instance(
                "menu_link",
                json!({"label": "Open", "url": url, "target": "_blank"}),
            );
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
        for url in [
            "https://example.com/menus/shift?x=1#top",
            "https://sub.example.com:8443/a-b_c.d~e",
            "https://example.com:443/menus",
            "https://example.com:65535/menus",
            "/menus/shift",
            "/menus/shift%2drecord",
            "/",
        ] {
            let widget = instance(
                "menu_link",
                json!({"label": "Open", "url": url, "target": "_blank"}),
            );
            let validated = widget.validate_typed().unwrap();
            assert_eq!(
                validated.properties.get("url"),
                Some(&WidgetPropertyValue::Url(url.to_owned()))
            );
        }
    }

    #[test]
    fn rejects_type_bounds_choice_and_missing_required() {
        let widget = instance(
            "menu_field_list",
            json!({"field": "note", "max_items": "25"}),
        );
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
        for count in [0, 101] {
            let widget = instance(
                "menu_field_list",
                json!({"field": "note", "max_items": count}),
            );
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_INVALID",
                "{count}"
            );
        }
        let widget = instance(
            "menu_link",
            json!({"label": "Open", "url": "/menus", "target": "_top"}),
        );
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
        let widget = instance("menu_link", json!({"label": "Open"}));
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_REQUIRED_MISSING"
        );
        let widget = instance("menu_field_value", json!({"label": "Note"}));
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_REQUIRED_MISSING"
        );
    }

    #[test]
    fn aligns_text_property_bounds_with_document_labels() {
        let label_120 = "x".repeat(120);
        instance("menu_form", json!({"label": label_120.clone()}))
            .validate()
            .unwrap();
        instance(
            "menu_link",
            json!({"label": label_120, "url": "/menus"}),
        )
        .validate()
        .unwrap();
        let label_121 = "x".repeat(121);
        assert_eq!(
            instance("menu_form", json!({"label": label_121.clone()}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_INVALID"
        );
        assert_eq!(
            instance(
                "menu_link",
                json!({"label": label_121.clone(), "url": "/menus"})
            )
            .validate()
            .unwrap_err()
            .code,
            "WORKSPACE_WIDGET_INVALID"
        );
        assert_eq!(
            instance(
                "menu_status",
                json!({"field": "reviewed", "true_label": label_121})
            )
            .validate()
            .unwrap_err()
            .code,
            "WORKSPACE_WIDGET_INVALID"
        );
    }

    #[test]
    fn binds_only_to_the_named_menu_and_accepted_field_kinds() {
        let validated = field_value().validate_for_menu(&menu()).unwrap();
        assert_eq!(validated.menu_id.as_deref(), Some("menu-shift-record"));
        let mut widget = field_value();
        widget.menu_id = Some("menu-other".to_owned());
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = field_value();
        widget.menu_id = None;
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let widget = instance("menu_field_value", json!({"field": "missing"}));
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_UNKNOWN_FIELD"
        );
        let widget = instance("menu_status", json!({"field": "note"}));
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_FIELD_KIND_MISMATCH"
        );
        let widget = instance("menu_status", json!({"field": "reviewed"}));
        widget.validate_for_menu(&menu()).unwrap();
        let widget = instance("menu_field_value", json!({"field": "core_note"}));
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
    }

    #[test]
    fn registers_menu_form_with_optional_bounded_label_only() {
        let mut names: Vec<&str> = APPROVED_WIDGETS.iter().map(|widget| widget.name).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            vec![
                "menu_field_list",
                "menu_field_value",
                "menu_form",
                "menu_link",
                "menu_status"
            ]
        );
        let form = approved_widget("menu_form").unwrap();
        assert_eq!(form.properties.len(), 1);
        assert_eq!(form.properties[0].name, "label");
        assert!(!form.properties[0].required);
        assert!(form.field_kinds.is_empty());
        instance("menu_form", json!({})).validate().unwrap();
        instance("menu_form", json!({}))
            .validate_for_menu(&menu())
            .unwrap();
        let widget = instance("menu_form", json!({"label": "Shift"}));
        assert_eq!(
            widget.validate_typed().unwrap().properties.get("label"),
            Some(&WidgetPropertyValue::Text("Shift".to_owned()))
        );
        widget.validate_for_menu(&menu()).unwrap();
        for name in [
            "field",
            "url",
            "endpoint",
            "action",
            "on_submit",
            "on_click",
            "script",
            "html",
            "target",
            "method",
        ] {
            let mut widget = instance("menu_form", json!({"label": "Shift"}));
            widget
                .properties
                .insert(name.to_owned(), Value::String("note".to_owned()));
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
                "{name}"
            );
        }
        assert_eq!(
            instance("menu_form", json!({"field": "note"}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_UNKNOWN_PROPERTY"
        );
        assert_eq!(
            instance("menu_form", json!({"endpoint": "/submit"}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_UNKNOWN_PROPERTY"
        );
        for label in ["", "   "] {
            assert_eq!(
                instance("menu_form", json!({"label": label}))
                    .validate()
                    .unwrap_err()
                    .code,
                "WORKSPACE_WIDGET_INVALID",
                "{label}"
            );
        }
        assert_eq!(
            instance("menu_form", json!({"label": "x".repeat(201)}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_INVALID"
        );
        assert_eq!(
            instance("menu_form", json!({"label": "<b>Shift</b>"}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_MARKUP_REJECTED"
        );
        assert_eq!(
            instance("menu_form", json!({"label": 1}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
        let mut widget = instance("menu_form", json!({}));
        widget.version = 2;
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_VERSION_MISMATCH"
        );
        let mut widget = instance("menu_form", json!({"label": "Shift"}));
        widget.menu_id = None;
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = instance("menu_form", json!({"label": "Shift"}));
        widget.menu_id = Some("menu-other".to_owned());
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = instance("menu_form", json!({"label": "Shift"}));
        widget.company_id = "company-other".to_owned();
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        instance("menu_field_value", json!({"field": "note"}))
            .validate_for_menu(&menu())
            .unwrap();
    }

    #[test]
    fn hashes_canonical_content_and_changes_with_properties() {
        let first = field_value();
        let mut second = field_value();
        second
            .properties
            .insert("label".to_owned(), Value::String("Other".to_owned()));
        assert_eq!(first.content_hash().len(), 64);
        assert_eq!(first.content_hash(), field_value().content_hash());
        assert_ne!(first.content_hash(), second.content_hash());
    }

    #[test]
    fn binds_fieldless_widgets_to_their_company_and_menu() {
        let link = instance("menu_link", json!({"label": "Open", "url": "/menus"}));
        link.validate_for_menu(&menu()).unwrap();
        let mut widget = link.clone();
        widget.menu_id = None;
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = link.clone();
        widget.menu_id = Some("menu-other".to_owned());
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = link.clone();
        widget.company_id = "company-other".to_owned();
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
        let mut widget = field_value();
        widget.company_id = "company-other".to_owned();
        assert_eq!(
            widget.validate_for_menu(&menu()).unwrap_err().code,
            "WORKSPACE_WIDGET_MENU_MISMATCH"
        );
    }

    #[test]
    fn rejects_markup_in_widget_ids() {
        for id in ["<b>x</b>", "a b", "{{id}}", "a\tb"] {
            let mut widget = field_value();
            widget.id = id.to_owned();
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_INVALID",
                "{id}"
            );
        }
        for company_id in ["<script>", "a b"] {
            let mut widget = field_value();
            widget.company_id = company_id.to_owned();
            assert_eq!(
                widget.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_INVALID",
                "{company_id}"
            );
        }
        let mut widget = field_value();
        widget.menu_id = Some("<b>menu</b>".to_owned());
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
        let mut widget = field_value();
        widget.menu_id = Some("core_menu".to_owned());
        assert_eq!(
            widget.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
    }

    #[test]
    fn binds_only_declared_field_kinds() {
        for field in ["note", "amount", "price", "reviewed", "due"] {
            instance("menu_field_value", json!({"field": field}))
                .validate_for_menu(&menu())
                .unwrap();
            instance("menu_field_list", json!({"field": field}))
                .validate_for_menu(&menu())
                .unwrap();
        }
        for field in ["note", "amount", "price", "due"] {
            assert_eq!(
                instance("menu_status", json!({"field": field}))
                    .validate_for_menu(&menu())
                    .unwrap_err()
                    .code,
                "WORKSPACE_WIDGET_FIELD_KIND_MISMATCH",
                "{field}"
            );
        }
        instance("menu_status", json!({"field": "reviewed"}))
            .validate_for_menu(&menu())
            .unwrap();
    }

    #[test]
    fn rejects_unbounded_json_at_parse() {
        let mut deep = json!(1);
        for _ in 0..40 {
            deep = json!([deep]);
        }
        let value = json!({
            "id": "w",
            "companyId": "c",
            "widget": "menu_link",
            "version": 1,
            "menuId": "menu-shift-record",
            "properties": {"label": deep, "url": "/menus"}
        });
        assert_eq!(
            WidgetInstance::parse(&value).unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
        assert!(!bounded_workspace_value(&value));
        assert!(bounded_workspace_value(&json!({"a": [1, 2, {"b": "x"}]})));
        let wide = json!({"a": "x".repeat(9000)});
        assert!(!bounded_workspace_value(&wide));
    }

    #[test]
    fn rejects_nested_components_and_executable_options_through_approved_properties() {
        for (widget, properties) in [
            (
                "menu_field_value",
                json!({"field": {"component": "menu_html", "html": "<b>x</b>"}}),
            ),
            (
                "menu_field_value",
                json!({"field": "note", "label": [{"component": "menu_html"}]}),
            ),
            (
                "menu_field_value",
                json!({"field": "note", "show_empty": {"value": true}}),
            ),
            (
                "menu_field_list",
                json!({"field": "note", "max_items": {"value": 25}}),
            ),
            (
                "menu_field_list",
                json!({"field": {"children": [{"component": "script"}]}}),
            ),
            (
                "menu_link",
                json!({"label": "Open", "url": {"href": "javascript:alert(1)"}}),
            ),
            (
                "menu_link",
                json!({"label": "Open", "url": "/menus", "target": ["_blank"]}),
            ),
            (
                "menu_status",
                json!({"field": ["reviewed"], "label": {"component": "menu_status"}}),
            ),
            (
                "menu_form",
                json!({"label": {"component": "menu_form", "children": [{"component": "menu_html"}]}}),
            ),
        ] {
            assert_eq!(
                instance(widget, properties).validate().unwrap_err().code,
                "WORKSPACE_WIDGET_TYPE_MISMATCH",
                "{widget}"
            );
        }
        for widget in [
            "menu_field_value",
            "menu_field_list",
            "menu_link",
            "menu_status",
            "menu_form",
        ] {
            for name in [
                "href",
                "src",
                "action",
                "endpoint",
                "method",
                "on_click",
                "onclick",
                "script",
                "html",
                "style",
                "children",
                "component",
                "widget",
                "props",
                "handler",
                "event",
            ] {
                let mut candidate = match widget {
                    "menu_link" => {
                        instance(widget, json!({"label": "Open", "url": "/menus"}))
                    }
                    "menu_form" => instance(widget, json!({"label": "Shift"})),
                    _ => instance(widget, json!({"field": "note"})),
                };
                candidate.properties.insert(
                    name.to_owned(),
                    json!({"component": "menu_html", "html": "<b>x</b>"}),
                );
                assert_eq!(
                    candidate.validate().unwrap_err().code,
                    "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
                    "{widget} {name}"
                );
            }
        }
        let mut candidate = field_value();
        candidate.properties.insert(
            "on%5fclick".to_owned(),
            Value::String("alert(1)".to_owned()),
        );
        assert_eq!(
            candidate.validate().unwrap_err().code,
            "WORKSPACE_WIDGET_INVALID"
        );
        for label in [
            "{\"component\":\"menu_html\"}",
            "{\"widget\":\"menu_link\",\"url\":\"/menus\"}",
            "[{\"component\":\"menu_html\"}]",
            "%7B%22component%22%3A%22menu_html%22%7D",
        ] {
            let mut candidate = field_value();
            candidate
                .properties
                .insert("label".to_owned(), Value::String(label.to_owned()));
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_MARKUP_REJECTED",
                "{label}"
            );
        }
        assert_eq!(
            WidgetInstance::parse(&json!({
                "id": "w",
                "companyId": "c",
                "widget": "menu_link",
                "version": 1,
                "menuId": "menu-shift-record",
                "properties": {
                    "label": {"component": "menu_html", "html": "<b>x</b>"},
                    "url": "/menus"
                }
            }))
            .unwrap_err()
            .code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
        for value in [
            json!({"id": "w", "companyId": "c", "widget": "menu_link", "version": 1,
                   "component": "menu_html",
                   "properties": {"label": "Open", "url": "/menus"}}),
            json!({"id": "w", "companyId": "c", "widget": "menu_link", "version": 1,
                   "children": [{"component": "menu_html"}],
                   "properties": {"label": "Open", "url": "/menus"}}),
        ] {
            assert_eq!(
                WidgetInstance::parse(&value).unwrap_err().code,
                "WORKSPACE_WIDGET_INVALID",
                "{value}"
            );
        }
    }

    #[test]
    fn rejects_encoded_uri_schemes_and_markup_in_text_and_urls() {
        for label in [
            "%6aavascript:alert(1)",
            "javascript%3aalert(1)",
            "javascript%253aalert(1)",
            "javascript%252525253aalert(1)",
            "javascript%25252525253aalert(1)",
            "javascript&amp;amp;amp;amp;colon;alert(1)",
            "Note%252525253a revised",
            "&#106;avascript:alert(1)",
            "javascript&colon;alert(1)",
            "java&Tab;script:alert(1)",
            "java\tscript:alert(1)",
            "data%3atext%2fhtml,%3Cscript%3Ealert(1)",
            "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=",
            "vbscript%3amsgbox(1)",
            "https%3a//example.com/phish",
            "https%3A%2F%2Fexample.com",
            "file%3a///etc/passwd",
            "%3Cscript%3Ealert(1)%3C/script%3E",
            "&lt;script&gt;alert(1)&lt;/script&gt;",
            "%7B%7B7*7%7D%7D",
            "&#123;&#123;7*7&#125;&#125;",
        ] {
            let mut candidate = field_value();
            candidate
                .properties
                .insert("label".to_owned(), Value::String(label.to_owned()));
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_MARKUP_REJECTED",
                "{label}"
            );
        }
        for label in [
            "Data: totals",
            "Note: revised",
            "50% off today",
            "Café: cuesta 5%",
            "[Draft] Shift note",
            "Shift: morning",
            "Note%2525253a revised",
        ] {
            let mut candidate = field_value();
            candidate
                .properties
                .insert("label".to_owned(), Value::String(label.to_owned()));
            candidate.validate().unwrap();
        }
        assert!(executable("javascript%252525253aalert(1)"));
        assert!(!executable("Note%2525253a revised"));
        assert!(executable("Note%252525253a revised"));
        assert_eq!(
            WidgetInstance::parse(&json!({
                "id": "w",
                "companyId": "c",
                "widget": "menu_field_value",
                "version": 1,
                "menuId": "menu-shift-record",
                "properties": {"field": "note", "label": "%6aavascript%3aalert(1)"}
            }))
            .unwrap_err()
            .code,
            "WORKSPACE_WIDGET_MARKUP_REJECTED"
        );
        for url in [
            "/%6aavascript%3aalert",
            "https://example.com/%6aavascript%3aalert",
            "/menus/%7B%7B7%7D%7D",
            "data:image/svg+xml;base64,PHN2Zz4=",
            "blob:https://example.com/9",
            "HTTPS://example.com/menus",
            "https:example.com/menus",
            "https:/example.com/menus",
            "https://example.com%2f@evil.com/menus",
            "https://example.com%252f@evil.com/menus",
        ] {
            let candidate = instance(
                "menu_link",
                json!({"label": "Open", "url": url, "target": "_blank"}),
            );
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
    }

    #[test]
    fn rejects_entity_encoded_urls_after_normalization() {
        for url in [
            "/&#47;&#47;evil.example/menus",
            "/%26%2347%3B%26%2347%3Bevil.example/menus",
            "https://example.com/&#47;&#47;evil.example/menus",
            "/menus/&#46;&#46;/secret",
            "https://example.com/menus/&#46;&#46;/secret",
            "/javascript&colon;alert",
            "/menus&#92;..&#92;secret",
            "/menus/&#37;2e&#37;2e/secret",
            "/menus/&period;&period;/secret",
            "/menus/&period;/secret",
            "https://example.com/menus/&period;&period;/secret",
            "/core&dash;admin",
            "https://example.com/core&dash;admin",
            "/core&quest;admin",
            "/core&num;admin",
            "/menus/..&quest;secret",
            "/menus/..&num;secret",
        ] {
            let candidate = instance(
                "menu_link",
                json!({"label": "Open record", "url": url, "target": "_blank"}),
            );
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
        let candidate = instance(
            "menu_link",
            json!({"label": "Open record", "url": "/menus/shift&#45;record"}),
        );
        candidate.validate().unwrap();
        for url in ["/menus/shift&dash;record", "/menus/shift&period;record"] {
            let candidate =
                instance("menu_link", json!({"label": "Open record", "url": url}));
            candidate.validate().unwrap();
        }
    }

    #[test]
    fn rejects_executable_markers_in_url_query_and_fragment() {
        for url in [
            "/menus?x=%7B%7B7*7%7D%7D",
            "/menus?next=javascript%3Aalert",
            "/menus?x=javascript&colon;alert",
            "https://example.com/menus?next=vbscript%3Amsgbox",
            "/menus#%7B%7B7*7%7D%7D",
        ] {
            let candidate = instance("menu_link", json!({"label": "Open record", "url": url}));
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
        for url in ["/menus?x=javascript-notes", "/menus/shift?x=1#top"] {
            instance("menu_link", json!({"label": "Open record", "url": url}))
                .validate()
                .unwrap();
        }
    }

    #[test]
    fn rejects_nested_core_references_in_url_query_and_fragment() {
        for url in [
            "/menus?next=/core/admin",
            "/menus?next=/core",
            "https://example.com/menus?next=/core/admin",
            "/menus?next=/menus/core_admin",
            "/menus#/core/admin",
            "https://example.com/menus#core_admin",
            "/menus?next=%2fcore%2fadmin",
            "/menus?next=/menus/%63ore",
        ] {
            let candidate = instance("menu_link", json!({"label": "Open record", "url": url}));
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
        for url in [
            "/menus?x=score-notes",
            "/menus/shift?x=1#top",
            "https://example.com/menus/shift?x=1#top",
        ] {
            instance("menu_link", json!({"label": "Open record", "url": url}))
                .validate()
                .unwrap();
        }
    }

    #[test]
    fn rejects_graph_and_action_parameters_in_link_targets() {
        for url in [
            "/ext/field-record?graph=graph-foreign",
            "/ext/field-record?%63ompany=company-c",
            "/ext/field-record?menu=menu-other",
            "/ext/field-record?collection=ext_other_records",
            "/ext/field-record?node=node-foreign",
            "/ext/field-record?document=document-foreign",
            "/ext/field-record#page=page-foreign",
            "/ext/field-record?tenant=tenant-c",
            "/ext/field-record?relationId=relation-foreign",
            "/tenant/tenant-c",
            "/ext/field-record?next=/graph/graph-foreign",
            "/ext/field-record?next=/tenant/tenant-c",
            "/ext/field-record;tenant=tenant-c",
            "/company/company-c",
            "/menus?action=publish",
            "/menus?handler=approve",
            "/menus#action=publish",
            "/menus?x=1&graphId=foreign-1",
            "https://example.com/menus?graph=graph-foreign",
        ] {
            let candidate = instance(
                "menu_link",
                json!({"label": "Open record", "url": url}),
            );
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNSAFE_URL",
                "{url}"
            );
        }
        for url in [
            "/ext/shift-record?from=company%2Dreport",
            "/ext/shift-record",
            "/menus/shift?x=1#top",
            "/menus?x=javascript-notes",
            "https://example.com/menus/shift?x=1#top",
        ] {
            instance("menu_link", json!({"label": "Open record", "url": url}))
                .validate()
                .unwrap();
        }
        for name in ["action", "on_click", "script"] {
            let mut candidate =
                instance("menu_link", json!({"label": "Open record", "url": "/menus"}));
            candidate
                .properties
                .insert(name.to_owned(), Value::String("publish".to_owned()));
            assert_eq!(
                candidate.validate().unwrap_err().code,
                "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
                "{name}"
            );
        }
    }

    #[test]
    fn revalidates_serialized_properties_on_import() {
        let base = |widget: &str, version: i64, properties: Value| {
            json!({
                "id": "w",
                "companyId": "c",
                "widget": widget,
                "version": version,
                "menuId": "menu-shift-record",
                "properties": properties
            })
        };
        for (value, code) in [
            (
                base("menu_html", 1, json!({"label": "Open", "url": "/menus"})),
                "WORKSPACE_WIDGET_UNKNOWN",
            ),
            (
                base("menu_link", 2, json!({"label": "Open", "url": "/menus"})),
                "WORKSPACE_WIDGET_VERSION_MISMATCH",
            ),
            (
                base(
                    "menu_link",
                    1,
                    json!({"label": "Open", "url": "/menus", "action": "publish"}),
                ),
                "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
            ),
            (
                base("menu_link", 1, json!({"label": "<b>Open</b>", "url": "/menus"})),
                "WORKSPACE_WIDGET_MARKUP_REJECTED",
            ),
            (
                base("menu_link", 1, json!({"label": "Open", "url": "javascript:alert(1)"})),
                "WORKSPACE_WIDGET_UNSAFE_URL",
            ),
            (
                base("menu_link", 1, json!({"label": "Open"})),
                "WORKSPACE_WIDGET_REQUIRED_MISSING",
            ),
            (
                base(
                    "menu_field_value",
                    1,
                    json!({"field": "note", "show_empty": "yes"}),
                ),
                "WORKSPACE_WIDGET_TYPE_MISMATCH",
            ),
        ] {
            assert_eq!(
                WidgetInstance::parse(&value).unwrap_err().code,
                code,
                "{value}"
            );
        }
        WidgetInstance::parse(&base(
            "menu_link",
            1,
            json!({"label": "Open", "url": "/menus"}),
        ))
        .unwrap();
    }

    #[test]
    fn optional_property_null_is_explicit_clear_and_required_null_is_rejected() {
        let parsed = WidgetInstance::parse(&json!({
            "id": "w",
            "companyId": "c",
            "widget": "menu_form",
            "version": 1,
            "menuId": "menu-shift-record",
            "properties": {"label": null}
        }))
        .unwrap();
        let validated = parsed.validate_typed().unwrap();
        assert_eq!(
            validated.properties,
            BTreeMap::from([("label".to_owned(), WidgetPropertyValue::Clear)])
        );
        assert_eq!(WidgetPropertyValue::Clear.as_json(), Value::Null);
        let omitted = instance("menu_form", json!({}));
        assert_eq!(omitted.validate_typed().unwrap().properties, BTreeMap::new());
        let valued = instance("menu_form", json!({"label": "Shift"}));
        assert_eq!(
            valued.validate_typed().unwrap().properties,
            BTreeMap::from([(
                "label".to_owned(),
                WidgetPropertyValue::Text("Shift".to_owned())
            )])
        );
        assert_ne!(parsed.content_hash(), omitted.content_hash());
        assert_ne!(parsed.content_hash(), valued.content_hash());
        for (widget, properties, expected) in [
            (
                "menu_field_value",
                json!({"field": "note", "label": null, "show_empty": null}),
                BTreeMap::from([
                    (
                        "field".to_owned(),
                        WidgetPropertyValue::Field("note".to_owned())
                    ),
                    ("label".to_owned(), WidgetPropertyValue::Clear),
                    ("show_empty".to_owned(), WidgetPropertyValue::Clear),
                ]),
            ),
            (
                "menu_field_list",
                json!({"field": "note", "max_items": null}),
                BTreeMap::from([
                    (
                        "field".to_owned(),
                        WidgetPropertyValue::Field("note".to_owned())
                    ),
                    ("max_items".to_owned(), WidgetPropertyValue::Clear),
                ]),
            ),
            (
                "menu_link",
                json!({"label": "Open", "url": "/menus", "target": null}),
                BTreeMap::from([
                    ("label".to_owned(), WidgetPropertyValue::Text("Open".to_owned())),
                    ("url".to_owned(), WidgetPropertyValue::Url("/menus".to_owned())),
                    ("target".to_owned(), WidgetPropertyValue::Clear),
                ]),
            ),
            (
                "menu_status",
                json!({"field": "reviewed", "true_label": null, "false_label": null}),
                BTreeMap::from([
                    (
                        "field".to_owned(),
                        WidgetPropertyValue::Field("reviewed".to_owned())
                    ),
                    ("true_label".to_owned(), WidgetPropertyValue::Clear),
                    ("false_label".to_owned(), WidgetPropertyValue::Clear),
                ]),
            ),
        ] {
            let validated = instance(widget, properties).validate_typed().unwrap();
            assert_eq!(validated.properties, expected, "{widget}");
        }
        instance("menu_field_value", json!({"field": "note", "label": null}))
            .validate_for_menu(&menu())
            .unwrap();
        for (widget, properties) in [
            ("menu_field_value", json!({"field": null})),
            ("menu_field_value", json!({"field": "note", "label": null, "show_empty": null, "bogus": null})),
            ("menu_link", json!({"label": null, "url": "/menus"})),
            ("menu_link", json!({"label": "Open", "url": null})),
            ("menu_status", json!({"field": null})),
        ] {
            let code = instance(widget, properties).validate().unwrap_err().code;
            assert!(
                code == "WORKSPACE_WIDGET_TYPE_MISMATCH"
                    || code == "WORKSPACE_WIDGET_UNKNOWN_PROPERTY",
                "{widget} {code}"
            );
        }
        assert_eq!(
            instance("menu_field_value", json!({"field": null}))
                .validate()
                .unwrap_err()
                .code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
        assert_eq!(
            WidgetInstance::parse(&json!({
                "id": "w",
                "companyId": "c",
                "widget": "menu_field_value",
                "version": 1,
                "menuId": "menu-shift-record",
                "properties": {"field": null}
            }))
            .unwrap_err()
            .code,
            "WORKSPACE_WIDGET_TYPE_MISMATCH"
        );
    }
}
