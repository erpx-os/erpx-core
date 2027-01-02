pub mod query;

use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::fmt;

pub const MAX_BYTES: usize = 1_048_576;
pub const MAX_PAGES: usize = 64;
pub const MAX_NODES: usize = 512;
pub const MAX_VALUES: usize = 256;
pub const MAX_ID_CHARS: usize = 180;
pub const MAX_TITLE_CHARS: usize = 180;
pub const MAX_ROUTE_CHARS: usize = 500;
pub const MAX_LABEL_CHARS: usize = 500;
pub const MAX_TEXT_CHARS: usize = 4_096;
pub const MAX_FORM_FIELDS: usize = 32;
pub const MAX_FIELD_LIST_ITEMS: i64 = 100;
pub const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectedParseError {
    TooLarge,
    Invalid(String),
}

impl fmt::Display for ProjectedParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => f.write_str("projected workspace wire exceeds the size limit"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ProjectedParseError {}

fn invalid(message: &str) -> ProjectedParseError {
    ProjectedParseError::Invalid(message.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ProjectedFieldValue {
    Text(String),
    Number(i64),
    Boolean(bool),
}

impl ProjectedFieldValue {
    pub fn display(&self) -> String {
        match self {
            Self::Text(value) => value.clone(),
            Self::Number(value) => value.to_string(),
            Self::Boolean(true) => "Yes".to_owned(),
            Self::Boolean(false) => "No".to_owned(),
        }
    }
}

impl<'de> Deserialize<'de> for ProjectedFieldValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Number(i64),
            Boolean(bool),
        }
        let value = match Raw::deserialize(deserializer)? {
            Raw::Text(text) => Self::Text(text),
            Raw::Number(number) => Self::Number(number),
            Raw::Boolean(boolean) => Self::Boolean(boolean),
        };
        if !value_ok(&value) {
            return Err(D::Error::custom("invalid projected workspace field value"));
        }
        Ok(value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ProjectedWorkspaceNode {
    #[serde(rename_all = "camelCase")]
    Section {
        id: String,
        label: Option<String>,
        text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Text {
        id: String,
        label: Option<String>,
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    FieldValue {
        id: String,
        label: Option<String>,
        value: Option<ProjectedFieldValue>,
        show_empty: bool,
    },
    #[serde(rename_all = "camelCase")]
    FieldList {
        id: String,
        label: Option<String>,
        max_items: Option<i64>,
        values: Vec<ProjectedFieldValue>,
    },
    #[serde(rename_all = "camelCase")]
    Link {
        id: String,
        label: String,
        url: String,
        new_tab: bool,
    },
    #[serde(rename_all = "camelCase")]
    Status {
        id: String,
        label: Option<String>,
        true_label: Option<String>,
        false_label: Option<String>,
        value: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    Form {
        id: String,
        label: Option<String>,
        field_ids: Vec<String>,
    },
}

impl ProjectedWorkspaceNode {
    pub fn id(&self) -> &str {
        match self {
            Self::Section { id, .. }
            | Self::Text { id, .. }
            | Self::FieldValue { id, .. }
            | Self::FieldList { id, .. }
            | Self::Link { id, .. }
            | Self::Status { id, .. }
            | Self::Form { id, .. } => id,
        }
    }
}

impl<'de> Deserialize<'de> for ProjectedWorkspaceNode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
        enum Raw {
            #[serde(rename_all = "camelCase")]
            Section {
                id: String,
                label: Option<String>,
                text: Option<String>,
            },
            #[serde(rename_all = "camelCase")]
            Text {
                id: String,
                label: Option<String>,
                text: String,
            },
            #[serde(rename_all = "camelCase")]
            FieldValue {
                id: String,
                label: Option<String>,
                value: Option<ProjectedFieldValue>,
                show_empty: bool,
            },
            #[serde(rename_all = "camelCase")]
            FieldList {
                id: String,
                label: Option<String>,
                max_items: Option<i64>,
                values: Vec<ProjectedFieldValue>,
            },
            #[serde(rename_all = "camelCase")]
            Link {
                id: String,
                label: String,
                url: String,
                new_tab: bool,
            },
            #[serde(rename_all = "camelCase")]
            Status {
                id: String,
                label: Option<String>,
                true_label: Option<String>,
                false_label: Option<String>,
                value: Option<bool>,
            },
            #[serde(rename_all = "camelCase")]
            Form {
                id: String,
                label: Option<String>,
                field_ids: Vec<String>,
            },
        }
        let node = match Raw::deserialize(deserializer)? {
            Raw::Section { id, label, text } => Self::Section { id, label, text },
            Raw::Text { id, label, text } => Self::Text { id, label, text },
            Raw::FieldValue {
                id,
                label,
                value,
                show_empty,
            } => Self::FieldValue {
                id,
                label,
                value,
                show_empty,
            },
            Raw::FieldList {
                id,
                label,
                max_items,
                values,
            } => Self::FieldList {
                id,
                label,
                max_items,
                values,
            },
            Raw::Link {
                id,
                label,
                url,
                new_tab,
            } => Self::Link {
                id,
                label,
                url,
                new_tab,
            },
            Raw::Status {
                id,
                label,
                true_label,
                false_label,
                value,
            } => Self::Status {
                id,
                label,
                true_label,
                false_label,
                value,
            },
            Raw::Form {
                id,
                label,
                field_ids,
            } => Self::Form {
                id,
                label,
                field_ids,
            },
        };
        if !node_ok(&node) {
            return Err(D::Error::custom("invalid projected workspace node"));
        }
        Ok(node)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectedWorkspacePage {
    pub id: String,
    pub title: String,
    pub route: String,
    pub nodes: Vec<ProjectedWorkspaceNode>,
}

impl<'de> Deserialize<'de> for ProjectedWorkspacePage {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            id: String,
            title: String,
            route: String,
            nodes: Vec<ProjectedWorkspaceNode>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let page = Self {
            id: raw.id,
            title: raw.title,
            route: raw.route,
            nodes: raw.nodes,
        };
        let mut node_ids = BTreeSet::new();
        if !id_ok(&page.id)
            || !title_ok(&page.title)
            || !route_ok(&page.route)
            || route_core(&page.route)
            || page.nodes.is_empty()
            || page.nodes.len() > MAX_NODES
            || page
                .nodes
                .iter()
                .any(|node| !node_ids.insert(node.id().to_owned()))
        {
            return Err(D::Error::custom("invalid projected workspace page"));
        }
        let field_value_ids: BTreeSet<&str> = page
            .nodes
            .iter()
            .filter_map(|node| match node {
                ProjectedWorkspaceNode::FieldValue { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let mut claimed_field_ids = BTreeSet::new();
        for node in &page.nodes {
            let ProjectedWorkspaceNode::Form { id, field_ids, .. } = node else {
                continue;
            };
            if field_ids.contains(id)
                || field_ids
                    .iter()
                    .any(|field_id| !field_value_ids.contains(field_id.as_str()))
                || field_ids
                    .iter()
                    .any(|field_id| !claimed_field_ids.insert(field_id.clone()))
            {
                return Err(D::Error::custom("invalid projected workspace page"));
            }
        }
        Ok(page)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectedWorkspaceDocument {
    pub id: String,
    pub title: String,
    pub version: i64,
    pub pages: Vec<ProjectedWorkspacePage>,
}

impl<'de> Deserialize<'de> for ProjectedWorkspaceDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            id: String,
            title: String,
            version: i64,
            pages: Vec<ProjectedWorkspacePage>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let document = Self {
            id: raw.id,
            title: raw.title,
            version: raw.version,
            pages: raw.pages,
        };
        validate(&document).map_err(|error| D::Error::custom(error.to_string()))?;
        Ok(document)
    }
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
}

fn title_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_TITLE_CHARS
        && !value.chars().any(char::is_control)
}

fn label_ok(value: &Option<String>) -> bool {
    value
        .as_ref()
        .is_none_or(|label| bounded(label, MAX_LABEL_CHARS))
}

fn value_ok(value: &ProjectedFieldValue) -> bool {
    match value {
        ProjectedFieldValue::Text(text) => bounded(text, MAX_TEXT_CHARS),
        ProjectedFieldValue::Number(_) | ProjectedFieldValue::Boolean(_) => true,
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return None;
                }
                let high = hex_value(bytes[index + 1])?;
                let low = hex_value(bytes[index + 2])?;
                decoded.push(high * 16 + low);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn has_encoded_traversal(path: &str) -> bool {
    path.split('/').any(|segment| {
        if !segment.contains('%') {
            return false;
        }
        match percent_decode_segment(segment) {
            None => true,
            Some(decoded) => {
                decoded == ".."
                    || decoded.contains('/')
                    || decoded.contains('\\')
                    || decoded.contains('%')
                    || decoded
                        .chars()
                        .any(|character| character.is_control() || character.is_whitespace())
            }
        }
    })
}

fn is_core_link_path(path: &str) -> bool {
    let rest = path.strip_prefix('/').unwrap_or(path);
    let first = rest.split(['/', '?', '#']).next().unwrap_or_default();
    match percent_decode_segment(first) {
        Some(decoded) => decoded.eq_ignore_ascii_case("core"),
        None => first.eq_ignore_ascii_case("core"),
    }
}

fn url_path_ok(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("//")
        && !path.contains('\\')
        && !has_encoded_traversal(path)
        && path.split('/').all(|segment| segment != "..")
        && path.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'.'
                        | b'_'
                        | b'~'
                        | b'/'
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
}

pub fn safe_href(url: &str) -> bool {
    if url.is_empty()
        || url.chars().count() > 500
        || url.contains('\\')
        || url
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }
    if let Some(path) = url.strip_prefix('/') {
        return !path.starts_with('/') && !is_core_link_path(url) && url_path_ok(url);
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let path = &rest[authority_end..];
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return false;
    }
    let mut parts = authority.split(':');
    let host = parts.next().unwrap_or_default();
    let port_ok = match parts.next() {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u32>().is_ok_and(|value| value <= 65_535)
                && parts.next().is_none()
        }
    };
    let host_ok = !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    port_ok
        && host_ok
        && !is_core_link_path(path)
        && (path.is_empty() || url_path_ok(path))
}

fn pct_once(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or_default();
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn ent_char(body: &str) -> Option<char> {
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
        "tab" => Some('\t'),
        "newline" => Some('\n'),
        "nbsp" => Some('\u{00a0}'),
        "colon" => Some(':'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "sol" => Some('/'),
        "bsol" => Some('\\'),
        "semi" => Some(';'),
        "period" => Some('.'),
        "dash" => Some('-'),
        "quest" => Some('?'),
        "num" => Some('#'),
        "commat" => Some('@'),
        "percnt" => Some('%'),
        _ => None,
    }
}

fn ent_decode(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '&' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end - index <= 10 && chars[end] != ';' {
            end += 1;
        }
        if end >= chars.len() || chars[end] != ';' || end == index + 1 {
            out.push('&');
            index += 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        match ent_char(&body) {
            Some(character) => {
                out.push(character);
                index = end + 1;
            }
            None => {
                out.push('&');
                index += 1;
            }
        }
    }
    out
}

fn squash(value: &str) -> String {
    let mut text = value.to_owned();
    loop {
        let next = ent_decode(&pct_once(&text));
        if next == text {
            break;
        }
        text = next;
    }
    text.chars()
        .filter(|character| {
            !character.is_whitespace()
                && !character.is_control()
                && *character != '+'
                && !matches!(
                    *character,
                    '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{00ad}' | '\u{feff}'
                )
        })
        .collect()
}

fn route_ok(route: &str) -> bool {
    route.chars().count() <= MAX_ROUTE_CHARS
        && !route.chars().any(char::is_whitespace)
        && !route
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .ends_with('/')
        && url_path_ok(route)
}

fn folded(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|character| {
            if ('\u{ff01}'..='\u{ff5e}').contains(&character) {
                char::from_u32(character as u32 - 0xfee0).unwrap_or(character)
            } else if character == '\u{3000}' {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn menu_ent_char(body: &str) -> Option<char> {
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

fn menu_ent_decode(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] != '&' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end - index <= 10 && chars[end] != ';' {
            end += 1;
        }
        if end >= chars.len() || chars[end] != ';' || end == index + 1 {
            out.push('&');
            index += 1;
            continue;
        }
        let body: String = chars[index + 1..end].iter().collect();
        match menu_ent_char(&body) {
            Some(character) => {
                out.push(character);
                index = end + 1;
            }
            None => {
                out.push('&');
                index += 1;
            }
        }
    }
    out
}

fn norm(value: &str) -> String {
    let mut text = folded(value);
    loop {
        let decoded = menu_ent_decode(&pct_once(&text));
        if decoded == text {
            break;
        }
        text = decoded;
    }
    folded(&text)
        .chars()
        .map(|character| if character == '\\' || character == '/' { '.' } else { character })
        .collect()
}

fn core_reference(value: &str) -> bool {
    norm(value).split('.').any(|segment| {
        segment
            .split(|character: char| !character.is_alphanumeric())
            .find(|token| !token.is_empty())
            == Some("core")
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

fn route_core(route: &str) -> bool {
    let path = route.split(['?', '#']).next().unwrap_or_default();
    path.split('/').any(core_segment)
        || core_reference(&path.replace('/', "."))
        || core_reference(&squash(path).replace('/', "."))
}

fn route_key(route: &str) -> String {
    squash(route)
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_lowercase()
        .chars()
        .map(|character| if character == '/' || character == '\\' { '.' } else { character })
        .collect()
}

fn node_ok(node: &ProjectedWorkspaceNode) -> bool {
    if !id_ok(node.id()) {
        return false;
    }
    match node {
        ProjectedWorkspaceNode::Section { label, text, .. } => {
            label_ok(label) && text.as_ref().is_none_or(|text| bounded(text, MAX_TEXT_CHARS))
        }
        ProjectedWorkspaceNode::Text { label, text, .. } => {
            label_ok(label) && bounded(text, MAX_TEXT_CHARS)
        }
        ProjectedWorkspaceNode::FieldValue {
            label, value, ..
        } => label_ok(label) && value.as_ref().is_none_or(value_ok),
        ProjectedWorkspaceNode::FieldList {
            label,
            max_items,
            values,
            ..
        } => {
            label_ok(label)
                && max_items
                    .is_none_or(|items| (1..=MAX_FIELD_LIST_ITEMS).contains(&items))
                && values.len() <= MAX_VALUES
                && values.iter().all(value_ok)
        }
        ProjectedWorkspaceNode::Link { label, url, .. } => {
            !label.trim().is_empty()
                && label.trim() == label.as_str()
                && bounded(label, MAX_LABEL_CHARS)
                && safe_href(url)
        }
        ProjectedWorkspaceNode::Status {
            label,
            true_label,
            false_label,
            ..
        } => label_ok(label) && label_ok(true_label) && label_ok(false_label),
        ProjectedWorkspaceNode::Form {
            id,
            label,
            field_ids,
        } => {
            label_ok(label)
                && !field_ids.is_empty()
                && field_ids.len() <= MAX_FORM_FIELDS
                && field_ids.iter().all(|field_id| id_ok(field_id))
                && field_ids.iter().all(|field_id| field_id != id)
                && {
                    let mut seen = BTreeSet::new();
                    field_ids.iter().all(|field_id| seen.insert(field_id))
                }
        }
    }
}

fn validate(document: &ProjectedWorkspaceDocument) -> Result<(), ProjectedParseError> {
    if !id_ok(&document.id)
        || !title_ok(&document.title)
        || !(1..=MAX_SAFE_VERSION).contains(&document.version)
        || document.pages.len() > MAX_PAGES
    {
        return Err(invalid("invalid projected workspace document"));
    }
    let mut page_ids = BTreeSet::new();
    let mut routes = BTreeSet::new();
    for page in &document.pages {
        if !id_ok(&page.id)
            || !title_ok(&page.title)
            || !route_ok(&page.route)
            || route_core(&page.route)
            || page.nodes.is_empty()
            || page.nodes.len() > MAX_NODES
            || !page_ids.insert(page.id.clone())
            || !routes.insert(route_key(&page.route))
        {
            return Err(invalid("invalid projected workspace page"));
        }
        let mut node_ids = BTreeSet::new();
        if page
            .nodes
            .iter()
            .any(|node| !node_ok(node) || !node_ids.insert(node.id().to_owned()))
        {
            return Err(invalid("invalid projected workspace node"));
        }
        let field_value_ids: BTreeSet<&str> = page
            .nodes
            .iter()
            .filter_map(|node| match node {
                ProjectedWorkspaceNode::FieldValue { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let mut claimed_field_ids = BTreeSet::new();
        for node in &page.nodes {
            let ProjectedWorkspaceNode::Form { id, field_ids, .. } = node else {
                continue;
            };
            if field_ids.contains(id)
                || field_ids
                    .iter()
                    .any(|field_id| !field_value_ids.contains(field_id.as_str()))
                || field_ids
                    .iter()
                    .any(|field_id| !claimed_field_ids.insert(field_id.clone()))
            {
                return Err(invalid("invalid projected workspace form"));
            }
        }
    }
    Ok(())
}

fn wire_object<'a>(
    value: &'a Value,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, ProjectedParseError> {
    match value.as_object() {
        Some(map) if map.keys().all(|key| allowed.contains(&key.as_str())) => Ok(map),
        Some(_) => Err(invalid("unknown field in projected workspace wire")),
        None => Err(invalid("expected object in projected workspace wire")),
    }
}

fn check_node(node: &Value) -> Result<(), ProjectedParseError> {
    let object = node
        .as_object()
        .ok_or_else(|| invalid("expected object in projected workspace wire"))?;
    let allowed: &[&str] = match object.get("kind").and_then(Value::as_str) {
        Some("section") => &["kind", "id", "label", "text"],
        Some("text") => &["kind", "id", "label", "text"],
        Some("fieldValue") => &["kind", "id", "label", "value", "showEmpty"],
        Some("fieldList") => &["kind", "id", "label", "maxItems", "values"],
        Some("link") => &["kind", "id", "label", "url", "newTab"],
        Some("status") => &["kind", "id", "label", "trueLabel", "falseLabel", "value"],
        Some("form") => &["kind", "id", "label", "fieldIds"],
        _ => return Err(invalid("unknown projected workspace node kind")),
    };
    if object.keys().all(|key| allowed.contains(&key.as_str())) {
        Ok(())
    } else {
        Err(invalid("unknown field in projected workspace wire"))
    }
}

fn check_wire(value: &Value) -> Result<(), ProjectedParseError> {
    let document = wire_object(value, &["id", "title", "version", "pages"])?;
    if let Some(pages) = document.get("pages").and_then(Value::as_array) {
        for page in pages {
            let page = wire_object(page, &["id", "title", "route", "nodes"])?;
            if let Some(nodes) = page.get("nodes").and_then(Value::as_array) {
                for node in nodes {
                    check_node(node)?;
                }
            }
        }
    }
    Ok(())
}

const MAX_WIRE_DEPTH: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WireExpect {
    KeyOrEnd,
    ValueOrEnd,
    Key,
    Colon,
    Value,
    CommaOrEnd,
}

enum WireFrame {
    Object {
        keys: BTreeSet<String>,
        expect: WireExpect,
    },
    Array {
        expect: WireExpect,
    },
}

enum WireContext {
    Root,
    Done,
    Invalid,
    ObjectKey(bool),
    ObjectColon,
    ObjectValue,
    ObjectAfterValue,
    ArrayValue(bool),
    ArrayAfterValue,
}

fn skip_wire_ws(input: &str, index: &mut usize) {
    let bytes = input.as_bytes();
    while matches!(bytes.get(*index).copied(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        *index += 1;
    }
}

fn scan_hex_unit(input: &str, index: &mut usize) -> Result<u32, ProjectedParseError> {
    let bytes = input.as_bytes();
    let mut value: u32 = 0;
    for _ in 0..4 {
        let byte = *bytes.get(*index).ok_or_else(|| {
            invalid("unterminated unicode escape in projected workspace wire")
        })?;
        let digit = hex_value(byte)
            .ok_or_else(|| invalid("invalid unicode escape in projected workspace wire"))?;
        value = value * 16 + u32::from(digit);
        *index += 1;
    }
    Ok(value)
}

fn scan_wire_string(input: &str, index: &mut usize) -> Result<String, ProjectedParseError> {
    let bytes = input.as_bytes();
    if bytes.get(*index) != Some(&b'"') {
        return Err(invalid("expected string in projected workspace wire"));
    }
    *index += 1;
    let mut output = String::new();
    loop {
        let byte = *bytes
            .get(*index)
            .ok_or_else(|| invalid("unterminated string in projected workspace wire"))?;
        match byte {
            b'"' => {
                *index += 1;
                return Ok(output);
            }
            b'\\' => {
                *index += 1;
                let escape = *bytes.get(*index).ok_or_else(|| {
                    invalid("unterminated escape in projected workspace wire")
                })?;
                *index += 1;
                match escape {
                    b'"' => output.push('"'),
                    b'\\' => output.push('\\'),
                    b'/' => output.push('/'),
                    b'b' => output.push('\u{8}'),
                    b'f' => output.push('\u{c}'),
                    b'n' => output.push('\n'),
                    b'r' => output.push('\r'),
                    b't' => output.push('\t'),
                    b'u' => {
                        let unit = scan_hex_unit(input, index)?;
                        if (0xd800..0xdc00).contains(&unit) {
                            if bytes.get(*index) != Some(&b'\\')
                                || bytes.get(*index + 1) != Some(&b'u')
                            {
                                return Err(invalid(
                                    "unpaired surrogate in projected workspace wire",
                                ));
                            }
                            *index += 2;
                            let low = scan_hex_unit(input, index)?;
                            if !(0xdc00..0xe000).contains(&low) {
                                return Err(invalid(
                                    "unpaired surrogate in projected workspace wire",
                                ));
                            }
                            let combined =
                                0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00);
                            output.push(char::from_u32(combined).ok_or_else(|| {
                                invalid("invalid unicode escape in projected workspace wire")
                            })?);
                        } else if (0xdc00..0xe000).contains(&unit) {
                            return Err(invalid(
                                "unpaired surrogate in projected workspace wire",
                            ));
                        } else {
                            output.push(char::from_u32(unit).ok_or_else(|| {
                                invalid("invalid unicode escape in projected workspace wire")
                            })?);
                        }
                    }
                    _ => return Err(invalid("invalid escape in projected workspace wire")),
                }
            }
            0x00..=0x1f => {
                return Err(invalid("control character in projected workspace wire string"))
            }
            _ => {
                let tail = input
                    .get(*index..)
                    .ok_or_else(|| invalid("invalid utf-8 in projected workspace wire"))?;
                let character = tail.chars().next().ok_or_else(|| {
                    invalid("unterminated string in projected workspace wire")
                })?;
                output.push(character);
                *index += character.len_utf8();
            }
        }
    }
}

fn scan_wire_literal(
    input: &str,
    index: &mut usize,
    word: &str,
) -> Result<(), ProjectedParseError> {
    let bytes = input.as_bytes();
    if bytes.get(*index..*index + word.len()) != Some(word.as_bytes()) {
        return Err(invalid("invalid literal in projected workspace wire"));
    }
    *index += word.len();
    Ok(())
}

fn scan_value_start(
    input: &str,
    index: &mut usize,
    stack: &mut Vec<WireFrame>,
) -> Result<bool, ProjectedParseError> {
    skip_wire_ws(input, index);
    let bytes = input.as_bytes();
    let byte = *bytes
        .get(*index)
        .ok_or_else(|| invalid("unexpected end of projected workspace wire"))?;
    match byte {
        b'{' => {
            if stack.len() >= MAX_WIRE_DEPTH {
                return Err(invalid("projected workspace wire nested too deeply"));
            }
            *index += 1;
            stack.push(WireFrame::Object {
                keys: BTreeSet::new(),
                expect: WireExpect::KeyOrEnd,
            });
            Ok(false)
        }
        b'[' => {
            if stack.len() >= MAX_WIRE_DEPTH {
                return Err(invalid("projected workspace wire nested too deeply"));
            }
            *index += 1;
            stack.push(WireFrame::Array {
                expect: WireExpect::ValueOrEnd,
            });
            Ok(false)
        }
        b'"' => {
            scan_wire_string(input, index)?;
            Ok(true)
        }
        b't' => {
            scan_wire_literal(input, index, "true")?;
            Ok(true)
        }
        b'f' => {
            scan_wire_literal(input, index, "false")?;
            Ok(true)
        }
        b'n' => {
            scan_wire_literal(input, index, "null")?;
            Ok(true)
        }
        b'-' | b'0'..=b'9' => {
            while matches!(
                bytes.get(*index).copied(),
                Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
            ) {
                *index += 1;
            }
            Ok(true)
        }
        _ => Err(invalid("invalid value in projected workspace wire")),
    }
}

fn set_wire_expect(stack: &mut [WireFrame], expect: WireExpect) {
    match stack.last_mut() {
        Some(WireFrame::Object { expect: slot, .. }) => *slot = expect,
        Some(WireFrame::Array { expect: slot }) => *slot = expect,
        None => {}
    }
}

fn complete_wire_value(stack: &mut [WireFrame], root_done: &mut bool) {
    match stack.last_mut() {
        Some(WireFrame::Object { expect, .. }) => *expect = WireExpect::CommaOrEnd,
        Some(WireFrame::Array { expect }) => *expect = WireExpect::CommaOrEnd,
        None => *root_done = true,
    }
}

fn wire_context(stack: &[WireFrame], root_done: bool) -> WireContext {
    match stack.last() {
        None => {
            if root_done {
                WireContext::Done
            } else {
                WireContext::Root
            }
        }
        Some(WireFrame::Object {
            expect: WireExpect::KeyOrEnd,
            ..
        }) => WireContext::ObjectKey(true),
        Some(WireFrame::Object {
            expect: WireExpect::Key,
            ..
        }) => WireContext::ObjectKey(false),
        Some(WireFrame::Object {
            expect: WireExpect::Colon,
            ..
        }) => WireContext::ObjectColon,
        Some(WireFrame::Object {
            expect: WireExpect::Value,
            ..
        }) => WireContext::ObjectValue,
        Some(WireFrame::Object {
            expect: WireExpect::CommaOrEnd,
            ..
        }) => WireContext::ObjectAfterValue,
        Some(WireFrame::Array {
            expect: WireExpect::ValueOrEnd,
        }) => WireContext::ArrayValue(true),
        Some(WireFrame::Array {
            expect: WireExpect::Value,
        }) => WireContext::ArrayValue(false),
        Some(WireFrame::Array {
            expect: WireExpect::CommaOrEnd,
        }) => WireContext::ArrayAfterValue,
        Some(_) => WireContext::Invalid,
    }
}

fn reject_duplicate_keys(input: &str) -> Result<(), ProjectedParseError> {
    let bytes = input.as_bytes();
    let mut index = 0usize;
    let mut stack: Vec<WireFrame> = Vec::new();
    let mut root_done = false;
    loop {
        skip_wire_ws(input, &mut index);
        match wire_context(&stack, root_done) {
            WireContext::Done => {
                return if index >= bytes.len() {
                    Ok(())
                } else {
                    Err(invalid("trailing data in projected workspace wire"))
                };
            }
            WireContext::Invalid => {
                return Err(invalid("invalid projected workspace wire"));
            }
            WireContext::Root => {
                if scan_value_start(input, &mut index, &mut stack)? {
                    root_done = true;
                }
            }
            WireContext::ObjectKey(first) => match bytes.get(index).copied() {
                Some(b'"') => {
                    let key = scan_wire_string(input, &mut index)?;
                    let Some(WireFrame::Object { keys, expect }) = stack.last_mut() else {
                        return Err(invalid("invalid projected workspace wire"));
                    };
                    if !keys.insert(key) {
                        return Err(invalid("duplicate key in projected workspace wire"));
                    }
                    *expect = WireExpect::Colon;
                }
                Some(b'}') if first => {
                    index += 1;
                    stack.pop();
                    complete_wire_value(&mut stack, &mut root_done);
                }
                _ => {
                    return Err(invalid("expected object key in projected workspace wire"))
                }
            },
            WireContext::ObjectColon => {
                if bytes.get(index) == Some(&b':') {
                    index += 1;
                    set_wire_expect(&mut stack, WireExpect::Value);
                } else {
                    return Err(invalid("expected ':' in projected workspace wire"));
                }
            }
            WireContext::ObjectValue | WireContext::ArrayValue(false) => {
                if scan_value_start(input, &mut index, &mut stack)? {
                    complete_wire_value(&mut stack, &mut root_done);
                }
            }
            WireContext::ArrayValue(true) => {
                if bytes.get(index) == Some(&b']') {
                    index += 1;
                    stack.pop();
                    complete_wire_value(&mut stack, &mut root_done);
                } else if scan_value_start(input, &mut index, &mut stack)? {
                    complete_wire_value(&mut stack, &mut root_done);
                }
            }
            WireContext::ObjectAfterValue => match bytes.get(index).copied() {
                Some(b',') => {
                    index += 1;
                    set_wire_expect(&mut stack, WireExpect::Key);
                }
                Some(b'}') => {
                    index += 1;
                    stack.pop();
                    complete_wire_value(&mut stack, &mut root_done);
                }
                _ => return Err(invalid("expected ',' or '}' in projected workspace wire")),
            },
            WireContext::ArrayAfterValue => match bytes.get(index).copied() {
                Some(b',') => {
                    index += 1;
                    set_wire_expect(&mut stack, WireExpect::Value);
                }
                Some(b']') => {
                    index += 1;
                    stack.pop();
                    complete_wire_value(&mut stack, &mut root_done);
                }
                _ => return Err(invalid("expected ',' or ']' in projected workspace wire")),
            },
        }
    }
}

pub fn parse_projected_document(
    input: &str,
) -> Result<ProjectedWorkspaceDocument, ProjectedParseError> {
    if input.len() > MAX_BYTES {
        return Err(ProjectedParseError::TooLarge);
    }
    reject_duplicate_keys(input)?;
    let value: Value = serde_json::from_str(input)
        .map_err(|error| ProjectedParseError::Invalid(error.to_string()))?;
    check_wire(&value)?;
    let document: ProjectedWorkspaceDocument = serde_json::from_value(value)
        .map_err(|error| ProjectedParseError::Invalid(error.to_string()))?;
    validate(&document)?;
    Ok(document)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedWorkspace {
    pub menu_version: i64,
    pub page_id: String,
    pub document: ProjectedWorkspaceDocument,
}

impl<'de> Deserialize<'de> for PublishedWorkspace {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            menu_version: i64,
            page_id: String,
            document: ProjectedWorkspaceDocument,
        }
        let raw = Raw::deserialize(deserializer)?;
        let workspace = Self {
            menu_version: raw.menu_version,
            page_id: raw.page_id,
            document: raw.document,
        };
        validate_published(&workspace).map_err(|error| D::Error::custom(error.to_string()))?;
        Ok(workspace)
    }
}

fn validate_published(workspace: &PublishedWorkspace) -> Result<(), ProjectedParseError> {
    if !(1..=MAX_SAFE_VERSION).contains(&workspace.menu_version) || !id_ok(&workspace.page_id) {
        return Err(invalid("invalid published workspace envelope"));
    }
    validate(&workspace.document)?;
    if !workspace
        .document
        .pages
        .iter()
        .any(|page| page.id == workspace.page_id)
    {
        return Err(invalid("published workspace page not found"));
    }
    Ok(())
}

fn check_published_wire(value: &Value) -> Result<(), ProjectedParseError> {
    let envelope = wire_object(value, &["menuVersion", "pageId", "document"])?;
    if let Some(document) = envelope.get("document") {
        check_wire(document)?;
    }
    Ok(())
}

pub fn parse_published_workspace(
    input: &str,
) -> Result<PublishedWorkspace, ProjectedParseError> {
    if input.len() > MAX_BYTES {
        return Err(ProjectedParseError::TooLarge);
    }
    reject_duplicate_keys(input)?;
    let value: Value = serde_json::from_str(input)
        .map_err(|error| ProjectedParseError::Invalid(error.to_string()))?;
    check_published_wire(&value)?;
    let workspace: PublishedWorkspace = serde_json::from_value(value)
        .map_err(|error| ProjectedParseError::Invalid(error.to_string()))?;
    validate_published(&workspace)?;
    Ok(workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ProjectedWorkspaceDocument {
        ProjectedWorkspaceDocument {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![ProjectedWorkspacePage {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                nodes: vec![
                    ProjectedWorkspaceNode::Section {
                        id: "node-details".to_owned(),
                        label: Some("Public details".to_owned()),
                        text: Some("Summary".to_owned()),
                    },
                    ProjectedWorkspaceNode::Text {
                        id: "node-intro".to_owned(),
                        label: None,
                        text: "Shift summary".to_owned(),
                    },
                    ProjectedWorkspaceNode::FieldValue {
                        id: "node-hours".to_owned(),
                        label: Some("Hours worked".to_owned()),
                        value: Some(ProjectedFieldValue::Number(987)),
                        show_empty: false,
                    },
                    ProjectedWorkspaceNode::FieldList {
                        id: "node-notes".to_owned(),
                        label: Some("Notes".to_owned()),
                        max_items: Some(2),
                        values: vec![
                            ProjectedFieldValue::Text("first".to_owned()),
                            ProjectedFieldValue::Number(2),
                            ProjectedFieldValue::Boolean(true),
                        ],
                    },
                    ProjectedWorkspaceNode::Link {
                        id: "node-open".to_owned(),
                        label: "Open record".to_owned(),
                        url: "/menus/shift".to_owned(),
                        new_tab: false,
                    },
                    ProjectedWorkspaceNode::Status {
                        id: "node-reviewed".to_owned(),
                        label: Some("Reviewed".to_owned()),
                        true_label: Some("Done".to_owned()),
                        false_label: Some("Open".to_owned()),
                        value: Some(true),
                    },
                    ProjectedWorkspaceNode::FieldValue {
                        id: "node-minutes".to_owned(),
                        label: Some("Minutes".to_owned()),
                        value: Some(ProjectedFieldValue::Number(30)),
                        show_empty: true,
                    },
                    ProjectedWorkspaceNode::Form {
                        id: "node-form".to_owned(),
                        label: Some("Shift times".to_owned()),
                        field_ids: vec!["node-hours".to_owned(), "node-minutes".to_owned()],
                    },
                ],
            }],
        }
    }

    fn wire(document: &ProjectedWorkspaceDocument) -> String {
        serde_json::to_string(document).unwrap()
    }

    fn value() -> Value {
        serde_json::to_value(sample()).unwrap()
    }

    fn parse_value(value: &Value) -> Result<ProjectedWorkspaceDocument, ProjectedParseError> {
        parse_projected_document(&value.to_string())
    }

    #[test]
    fn roundtrip_preserves_typed_document() {
        let document = sample();
        let text = wire(&document);
        let parsed = parse_projected_document(&text).unwrap();
        assert_eq!(parsed, document);
        assert_eq!(wire(&parsed), text);
        let value = serde_json::to_value(&document).unwrap();
        assert_eq!(value["pages"][0]["nodes"][0]["kind"], serde_json::json!("section"));
        assert_eq!(value["pages"][0]["nodes"][2]["kind"], serde_json::json!("fieldValue"));
        assert_eq!(value["pages"][0]["nodes"][2]["showEmpty"], serde_json::json!(false));
        assert_eq!(value["pages"][0]["nodes"][3]["kind"], serde_json::json!("fieldList"));
        assert_eq!(value["pages"][0]["nodes"][3]["maxItems"], serde_json::json!(2));
        assert_eq!(value["pages"][0]["nodes"][5]["trueLabel"], serde_json::json!("Done"));
        assert_eq!(value["pages"][0]["nodes"][7]["kind"], serde_json::json!("form"));
        assert_eq!(
            value["pages"][0]["nodes"][7]["fieldIds"],
            serde_json::json!(["node-hours", "node-minutes"])
        );
    }

    #[test]
    fn display_and_id_match_existing_shape() {
        assert_eq!(ProjectedFieldValue::Text("plain".to_owned()).display(), "plain");
        assert_eq!(ProjectedFieldValue::Number(-42).display(), "-42");
        assert_eq!(ProjectedFieldValue::Boolean(true).display(), "Yes");
        assert_eq!(ProjectedFieldValue::Boolean(false).display(), "No");
        let document = sample();
        let ids: Vec<&str> = document.pages[0]
            .nodes
            .iter()
            .map(ProjectedWorkspaceNode::id)
            .collect();
        assert_eq!(
            ids,
            vec![
                "node-details",
                "node-intro",
                "node-hours",
                "node-notes",
                "node-open",
                "node-reviewed",
                "node-minutes",
                "node-form"
            ]
        );
    }

    #[test]
    fn none_options_roundtrip_as_null() {
        let document = ProjectedWorkspaceDocument {
            id: "workspace-empty".to_owned(),
            title: "Empty".to_owned(),
            version: 1,
            pages: vec![ProjectedWorkspacePage {
                id: "page-empty".to_owned(),
                title: "Page".to_owned(),
                route: "ext/empty".to_owned(),
                nodes: vec![
                    ProjectedWorkspaceNode::Section {
                        id: "node-section".to_owned(),
                        label: None,
                        text: None,
                    },
                    ProjectedWorkspaceNode::FieldValue {
                        id: "node-value".to_owned(),
                        label: None,
                        value: None,
                        show_empty: true,
                    },
                    ProjectedWorkspaceNode::Status {
                        id: "node-status".to_owned(),
                        label: None,
                        true_label: None,
                        false_label: None,
                        value: None,
                    },
                ],
            }],
        };
        let text = wire(&document);
        assert!(text.contains("\"value\":null"), "{text}");
        assert_eq!(parse_projected_document(&text).unwrap(), document);
    }

    #[test]
    fn rejects_unknown_kind_and_unknown_fields() {
        {
            let mut value = value();
            value["pages"][0]["nodes"][0]["kind"] = serde_json::json!("bogus");
            assert!(parse_value(&value).is_err());
        }

        {
            let mut value = value();
            let _ = value
                .as_object_mut()
                .unwrap()
                .insert("extra".to_owned(), serde_json::json!(1));
            assert!(parse_value(&value).is_err());
        }

        {
            let mut value = value();
            let _ = value["pages"][0]["nodes"][1]
                .as_object_mut()
                .unwrap()
                .insert("extra".to_owned(), serde_json::json!(1));
            assert!(parse_value(&value).is_err());
        }

        {
            let mut value = value();
            let _ = value["pages"][0]
                .as_object_mut()
                .unwrap()
                .insert("extra".to_owned(), serde_json::json!(1));
            assert!(parse_value(&value).is_err());
        }
    }

    #[test]
    fn rejects_unsafe_urls_and_accepts_safe_urls() {
        for url in [
            "",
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
            "/menus\\shift",
        ] {
            let mut value = value();
            value["pages"][0]["nodes"][4]["url"] = serde_json::json!(url);
            assert!(parse_value(&value).is_err(), "{url}");
        }
        for url in [
            "https://example.com/menus/shift?x=1#top",
            "https://sub.example.com:8443/a-b_c.d~e",
            "/menus/shift",
            "/",
        ] {
            let mut value = value();
            value["pages"][0]["nodes"][4]["url"] = serde_json::json!(url);
            let parsed = parse_value(&value).unwrap();
            assert!(matches!(
                &parsed.pages[0].nodes[4],
                ProjectedWorkspaceNode::Link { url: link_url, .. } if link_url.as_str() == url
            ));
        }
    }

    #[test]
    fn rejects_oversized_wire_and_counts() {
        assert_eq!(
            parse_projected_document(&" ".repeat(MAX_BYTES + 1)),
            Err(ProjectedParseError::TooLarge)
        );

        let mut document = sample();
        document.pages = (0..=MAX_PAGES)
            .map(|index| ProjectedWorkspacePage {
                id: format!("page-{index}"),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                nodes: Vec::new(),
            })
            .collect();
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        document.pages[0].nodes = (0..=MAX_NODES)
            .map(|index| ProjectedWorkspaceNode::Text {
                id: format!("node-{index}"),
                label: None,
                text: "note".to_owned(),
            })
            .collect();
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        if let ProjectedWorkspaceNode::FieldList { values, .. } = &mut document.pages[0].nodes[3] {
            *values = vec![ProjectedFieldValue::Boolean(true); MAX_VALUES + 1];
        }
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        document.title = "x".repeat(MAX_TITLE_CHARS + 1);
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        if let ProjectedWorkspaceNode::Text { text, .. } = &mut document.pages[0].nodes[1] {
            *text = "x".repeat(MAX_TEXT_CHARS + 1);
        }
        assert!(parse_projected_document(&wire(&document)).is_err());
    }

    #[test]
    fn rejects_invalid_wire_shapes() {
        assert!(parse_projected_document("{").is_err());
        assert!(parse_projected_document("[]").is_err());
        assert!(parse_projected_document("").is_err());

        {
            let mut value = value();
            value["pages"][0]["nodes"][2]["value"] = serde_json::json!(1.5);
            assert!(parse_value(&value).is_err());
        }

        {
            let mut value = value();
            assert!(value.as_object_mut().unwrap().remove("title").is_some());
            assert!(parse_value(&value).is_err());
        }

        let mut document = sample();
        document.version = 0;
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        document.title = "Bad\u{1}title".to_owned();
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        document.pages[0].route = "../secret".to_owned();
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        let page = document.pages[0].clone();
        document.pages.push(page);
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        let node = document.pages[0].nodes[1].clone();
        document.pages[0].nodes.push(node);
        assert!(parse_projected_document(&wire(&document)).is_err());
    }

    #[test]
    fn rejects_duplicate_keys_at_all_levels() {
        for wire in [
            r#"{"id":"workspace-shift","id":"other","title":"Shift workspace","version":1,"pages":[]}"#,
            r#"{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","id":"other","title":"Main","route":"ext/shift-record","nodes":[]}]}"#,
            r#"{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"text","kind":"section","id":"node-1","label":null,"text":"hi"}]}]}"#,
            r#"{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"fieldValue","id":"node-1","label":null,"value":{"x":1,"x":2},"showEmpty":false}]}]}"#,
            r#"{"id":"workspace-shift","\u0069d":"other","title":"Shift workspace","version":1,"pages":[]}"#,
        ] {
            assert!(parse_projected_document(wire).is_err(), "{wire}");
        }
        let escaped =
            r#"{"\u0069d":"workspace-shift","title":"Shift workspace","version":1,"pages":[]}"#;
        let parsed = parse_projected_document(escaped).unwrap();
        assert_eq!(parsed.id, "workspace-shift");
        assert!(parse_projected_document(&format!("{}x", wire(&sample()))).is_err());
        let mut deep = String::from(r#"{"id":"w","title":"T","version":1,"pages":"#);
        deep.push_str(&"[".repeat(100));
        deep.push_str(&"]".repeat(100));
        deep.push('}');
        assert!(parse_projected_document(&deep).is_err());
    }

    #[test]
    fn rejects_core_encoded_and_unsafe_external_links() {
        for url in [
            "/core",
            "/core/shift-record",
            "/CORE/shift-record",
            "/%63ore/shift-record",
            "https://example.com/core/shift-record",
            "https://example.com/CorE",
            "/%2e%2e/secret",
            "/%2E%2E/secret",
            "/menus/%2e%2e/secret",
            "/menus/..%2fsecret",
            "/menus/%2e./secret",
            "/menus/.%2e/secret",
            "/menus/%252e%252e/secret",
            "/menus%5c..%5csecret",
            "/%2e%2e%2fsecret",
            "/%2f%2fevil.example/menus",
            "https://example.com/%2e%2e/secret",
            "https://example.com/menus/%2e%2e%2fsecret",
            "https://user@example.com/menus",
            "https://example.com@evil.example/menus",
            "https://example.com%40evil.example/menus",
            "https://example.com:99999/menus",
            "https://example.com:8443:443/menus",
            "https://exam_ple.com/menus",
            "https://example..com/menus",
            "https://-example.com/menus",
            "https://example-.com/menus",
            "https://example.com./menus",
            "https://example.com\\menus",
        ] {
            assert!(!safe_href(url), "{url}");
            let mut value = value();
            value["pages"][0]["nodes"][4]["url"] = serde_json::json!(url);
            assert!(parse_value(&value).is_err(), "{url}");
        }
        for url in [
            "https://example.com/menus/shift?x=1#top",
            "https://sub.example.com:8443/a-b_c.d~e",
            "https://example.com:8443/menus",
            "/menus/shift",
            "/menus/core",
            "/corex/shift",
            "/",
        ] {
            assert!(safe_href(url), "{url}");
            let mut value = value();
            value["pages"][0]["nodes"][4]["url"] = serde_json::json!(url);
            assert!(parse_value(&value).is_ok(), "{url}");
        }
        {
            let mut value = value();
            value["pages"][0]["route"] = serde_json::json!("ext/%2e%2e/secret");
            assert!(parse_value(&value).is_err());
        }
        {
            let mut value = value();
            value["pages"][0]["route"] = serde_json::json!("ext/%252e%252e/secret");
            assert!(parse_value(&value).is_err());
        }
    }

    #[test]
    fn shared_types_reject_unknown_fields_when_deserialized_directly() {
        let mut document_value = value();
        document_value
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(
            serde_json::from_value::<ProjectedWorkspaceDocument>(document_value).is_err()
        );
        let mut page_value = value();
        page_value["pages"][0]
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<ProjectedWorkspaceDocument>(page_value).is_err());
        for index in 0..8 {
            let mut node = value()["pages"][0]["nodes"][index].clone();
            node["extra"] = serde_json::json!(1);
            assert!(serde_json::from_value::<ProjectedWorkspaceNode>(node.clone()).is_err());
            assert!(serde_json::from_str::<ProjectedWorkspaceNode>(&node.to_string()).is_err());
            let mut doc = value();
            doc["pages"][0]["nodes"][index]["extra"] = serde_json::json!(1);
            assert!(serde_json::from_value::<ProjectedWorkspaceDocument>(doc).is_err());
        }
    }

    #[test]
    fn form_accepts_valid_references_in_any_order() {
        let mut document = sample();
        let form = document.pages[0].nodes.remove(7);
        document.pages[0].nodes.insert(0, form);
        if let ProjectedWorkspaceNode::Form { label, field_ids, .. } =
            &mut document.pages[0].nodes[0]
        {
            *label = None;
            *field_ids = vec!["node-minutes".to_owned()];
        }
        let parsed = parse_projected_document(&wire(&document)).unwrap();
        assert_eq!(parsed, document);
        assert!(matches!(
            &parsed.pages[0].nodes[0],
            ProjectedWorkspaceNode::Form { label: None, field_ids, .. }
                if field_ids.len() == 1 && field_ids[0] == "node-minutes"
        ));
        let mut document = sample();
        document.pages[0].nodes.truncate(2);
        document.pages[0].nodes.extend((0..MAX_FORM_FIELDS).map(|index| {
            ProjectedWorkspaceNode::FieldValue {
                id: format!("field-{index}"),
                label: None,
                value: None,
                show_empty: true,
            }
        }));
        document.pages[0].nodes.push(ProjectedWorkspaceNode::Form {
            id: "node-full-form".to_owned(),
            label: None,
            field_ids: (0..MAX_FORM_FIELDS).map(|index| format!("field-{index}")).collect(),
        });
        assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);
    }

    #[test]
    fn form_rejects_invalid_field_ids() {
        for field_ids in [
            vec![],
            vec!["node-hours".to_owned(), "node-hours".to_owned()],
            vec!["".to_owned()],
            vec![" node-hours".to_owned()],
            vec!["node-hours ".to_owned()],
            vec!["node\u{1}hours".to_owned()],
            vec!["x".repeat(MAX_ID_CHARS + 1)],
            vec!["node-missing".to_owned()],
            vec!["node-details".to_owned()],
            vec!["node-intro".to_owned()],
            vec!["node-notes".to_owned()],
            vec!["node-open".to_owned()],
            vec!["node-reviewed".to_owned()],
            vec!["node-form".to_owned()],
            vec!["node-hours".to_owned(), "node-missing".to_owned()],
        ] {
            let mut document = sample();
            if let ProjectedWorkspaceNode::Form { field_ids: ids, .. } =
                &mut document.pages[0].nodes[7]
            {
                *ids = field_ids.clone();
            }
            assert!(
                parse_projected_document(&wire(&document)).is_err(),
                "{field_ids:?}"
            );
        }
        let mut document = sample();
        document.pages[0].nodes.truncate(2);
        document.pages[0].nodes.extend((0..=MAX_FORM_FIELDS).map(|index| {
            ProjectedWorkspaceNode::FieldValue {
                id: format!("field-{index}"),
                label: None,
                value: None,
                show_empty: true,
            }
        }));
        document.pages[0].nodes.push(ProjectedWorkspaceNode::Form {
            id: "node-wide-form".to_owned(),
            label: None,
            field_ids: (0..=MAX_FORM_FIELDS).map(|index| format!("field-{index}")).collect(),
        });
        assert!(parse_projected_document(&wire(&document)).is_err());
        for case in 0..5 {
            let mut wire_value = value();
            let node = wire_value["pages"][0]["nodes"][7].as_object_mut().unwrap();
            match case {
                0 => {
                    let _ = node.remove("fieldIds");
                }
                1 => {
                    node.insert("fieldIds".to_owned(), serde_json::json!("node-hours"));
                }
                2 => {
                    node.insert("fieldIds".to_owned(), serde_json::json!([1]));
                }
                3 => {
                    let _ = node.remove("fieldIds");
                    node.insert("field_ids".to_owned(), serde_json::json!(["node-hours"]));
                }
                _ => {
                    node.insert("extra".to_owned(), serde_json::json!(1));
                }
            }
            assert!(parse_value(&wire_value).is_err());
        }
    }

    #[test]
    fn form_rejects_reuse_across_forms_and_preserves_old_documents() {
        let mut document = sample();
        document.pages[0].nodes.push(ProjectedWorkspaceNode::Form {
            id: "node-form-2".to_owned(),
            label: None,
            field_ids: vec!["node-hours".to_owned()],
        });
        assert!(parse_projected_document(&wire(&document)).is_err());
        let mut document = sample();
        document.pages.push(ProjectedWorkspacePage {
            id: "page-other".to_owned(),
            title: "Other".to_owned(),
            route: "ext/other".to_owned(),
            nodes: vec![ProjectedWorkspaceNode::Form {
                id: "node-other-form".to_owned(),
                label: None,
                field_ids: vec!["node-hours".to_owned()],
            }],
        });
        assert!(parse_projected_document(&wire(&document)).is_err());
        let old = r#"{"id":"workspace-old","title":"Old","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"fieldValue","id":"node-hours","label":null,"value":987,"showEmpty":false},{"kind":"status","id":"node-reviewed","label":null,"trueLabel":null,"falseLabel":null,"value":true}]}]}"#;
        let parsed = parse_projected_document(old).unwrap();
        assert_eq!(parsed.pages[0].nodes.len(), 2);
        assert!(!wire(&parsed).contains("\"form\""));
    }

    #[test]
    fn direct_deserialization_rejects_malicious_fields() {
        let mut url_value = value();
        url_value["pages"][0]["nodes"][4]["url"] = serde_json::json!("javascript:alert(1)");
        assert!(
            serde_json::from_value::<ProjectedWorkspaceDocument>(url_value.clone()).is_err()
        );
        assert!(
            serde_json::from_str::<ProjectedWorkspaceDocument>(&url_value.to_string()).is_err()
        );
        assert!(serde_json::from_value::<ProjectedWorkspaceNode>(
            url_value["pages"][0]["nodes"][4].clone()
        )
        .is_err());
        let mut version_value = value();
        version_value["version"] = serde_json::json!(0);
        assert!(serde_json::from_value::<ProjectedWorkspaceDocument>(version_value).is_err());
        let mut max_items_value = value();
        max_items_value["pages"][0]["nodes"][3]["maxItems"] = serde_json::json!(-1);
        assert!(
            serde_json::from_value::<ProjectedWorkspaceDocument>(max_items_value.clone()).is_err()
        );
        assert!(serde_json::from_value::<ProjectedWorkspaceNode>(
            max_items_value["pages"][0]["nodes"][3].clone()
        )
        .is_err());
        let long = "x".repeat(MAX_TEXT_CHARS + 1);
        assert!(
            serde_json::from_value::<ProjectedFieldValue>(serde_json::json!(long)).is_err()
        );
    }

    #[test]
    fn direct_deserialization_retains_n_minus_1_documents() {
        let document = sample();
        assert_eq!(
            serde_json::from_str::<ProjectedWorkspaceDocument>(&wire(&document)).unwrap(),
            document
        );
        assert_eq!(
            serde_json::from_value::<ProjectedWorkspaceDocument>(value()).unwrap(),
            sample()
        );
        let old = r#"{"id":"workspace-old","title":"Old","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"fieldValue","id":"node-hours","label":null,"value":987,"showEmpty":false},{"kind":"fieldList","id":"node-notes","label":null,"maxItems":null,"values":["first"]}]}]}"#;
        assert!(serde_json::from_str::<ProjectedWorkspaceDocument>(old).is_ok());
        assert_eq!(parse_projected_document(old).unwrap().pages[0].nodes.len(), 2);
    }

    #[test]
    fn field_list_rejects_unsupported_max_items() {
        for max_items in [-1, 0, 101] {
            let mut document = sample();
            if let ProjectedWorkspaceNode::FieldList {
                max_items: items, ..
            } = &mut document.pages[0].nodes[3]
            {
                *items = Some(max_items);
            }
            assert!(parse_projected_document(&wire(&document)).is_err(), "{max_items}");
        }
        for max_items in [1, 100] {
            let mut document = sample();
            if let ProjectedWorkspaceNode::FieldList {
                max_items: items, ..
            } = &mut document.pages[0].nodes[3]
            {
                *items = Some(max_items);
            }
            assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);
        }
        let mut document = sample();
        if let ProjectedWorkspaceNode::FieldList {
            max_items: items, ..
        } = &mut document.pages[0].nodes[3]
        {
            *items = None;
        }
        assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);
    }

    fn published_value() -> Value {
        serde_json::json!({
            "menuVersion": 3,
            "pageId": "page-main",
            "document": value(),
        })
    }

    fn parse_published_value(
        value: &Value,
    ) -> Result<PublishedWorkspace, ProjectedParseError> {
        parse_published_workspace(&value.to_string())
    }

    #[test]
    fn published_workspace_roundtrip_preserves_n_minus_1_document() {
        let workspace = PublishedWorkspace {
            menu_version: 3,
            page_id: "page-main".to_owned(),
            document: sample(),
        };
        let text = serde_json::to_string(&workspace).unwrap();
        let parsed = parse_published_workspace(&text).unwrap();
        assert_eq!(parsed, workspace);
        assert_eq!(serde_json::to_string(&parsed).unwrap(), text);
        assert_eq!(parsed.document, sample());
        assert!(text.contains("\"menuVersion\":3"), "{text}");
        assert!(text.contains("\"pageId\":\"page-main\""), "{text}");
        assert_eq!(
            parse_projected_document(&wire(&parsed.document)).unwrap(),
            sample()
        );
        assert_eq!(
            serde_json::from_value::<PublishedWorkspace>(published_value()).unwrap(),
            PublishedWorkspace {
                menu_version: 3,
                page_id: "page-main".to_owned(),
                document: sample(),
            }
        );
    }

    #[test]
    fn published_workspace_rejects_malformed_envelopes() {
        assert_eq!(
            parse_published_workspace(&" ".repeat(MAX_BYTES + 1)),
            Err(ProjectedParseError::TooLarge)
        );
        for menu_version in [0, -1] {
            let mut value = published_value();
            value["menuVersion"] = serde_json::json!(menu_version);
            assert!(parse_published_value(&value).is_err(), "{menu_version}");
            assert!(serde_json::from_value::<PublishedWorkspace>(value).is_err());
        }
        {
            let mut value = published_value();
            value["menuVersion"] = serde_json::json!(1.5);
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            value["menuVersion"] = serde_json::json!("3");
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            assert!(value
                .as_object_mut()
                .unwrap()
                .remove("menuVersion")
                .is_some());
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            value["pageId"] = serde_json::json!("page-missing");
            assert!(parse_published_value(&value).is_err());
            assert!(serde_json::from_value::<PublishedWorkspace>(value).is_err());
        }
        {
            let mut value = published_value();
            value["pageId"] = serde_json::json!("");
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            value["pageId"] = serde_json::json!(42);
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            assert!(value.as_object_mut().unwrap().remove("pageId").is_some());
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            assert!(value.as_object_mut().unwrap().remove("document").is_some());
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            value["document"] = serde_json::json!(null);
            assert!(parse_published_value(&value).is_err());
        }
        {
            let mut value = published_value();
            let _ = value
                .as_object_mut()
                .unwrap()
                .insert("extra".to_owned(), serde_json::json!(1));
            assert!(parse_published_value(&value).is_err());
            assert!(serde_json::from_value::<PublishedWorkspace>(value).is_err());
        }
        {
            let mut value = published_value();
            let _ = value["document"]
                .as_object_mut()
                .unwrap()
                .insert("extra".to_owned(), serde_json::json!(1));
            assert!(parse_published_value(&value).is_err());
        }
        assert!(parse_published_workspace("{").is_err());
        assert!(parse_published_workspace("[]").is_err());
        assert!(parse_published_workspace("").is_err());
        let mut duplicate =
            String::from(r#"{"menuVersion":1,"menuVersion":2,"pageId":"page-main","document":"#);
        duplicate.push_str(&wire(&sample()));
        duplicate.push('}');
        assert!(parse_published_workspace(&duplicate).is_err());
    }

    #[test]
    fn rejects_duplicate_page_routes() {
        let mut document = sample();
        let mut second = document.pages[0].clone();
        second.id = "page-other".to_owned();
        document.pages.push(second);
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        let mut second = document.pages[0].clone();
        second.id = "page-other".to_owned();
        second.route = "EXT/shift-record".to_owned();
        document.pages.push(second);
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        let mut second = document.pages[0].clone();
        second.id = "page-other".to_owned();
        second.route = "ext/other-record".to_owned();
        document.pages.push(second);
        assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);

        let mut document = sample();
        document.pages[0].route = "ext/shiftrecord".to_owned();
        let mut second = document.pages[0].clone();
        second.id = "page-other".to_owned();
        second.route = "ext/shift+record".to_owned();
        document.pages.push(second);
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        let mut second = document.pages[0].clone();
        second.id = "page-other".to_owned();
        second.route = "ext/shift&#45;record".to_owned();
        document.pages.push(second);
        assert!(parse_projected_document(&wire(&document)).is_err());
    }

    #[test]
    fn rejects_core_page_routes_and_empty_pages() {
        for route in [
            "core/shift-record",
            "CORE/shift-record",
            "ext/core-shift",
            "ext/core_shift",
            "ext/shift.core",
            "ext/a.core.b",
            "ext/_core",
            "ext/-core",
            "ext/core:shift",
            "ext/co+re",
            "ext/shift-record/",
        ] {
            let mut document = sample();
            document.pages[0].route = route.to_owned();
            assert!(parse_projected_document(&wire(&document)).is_err(), "{route}");
        }
        for route in ["ext/shift-core-record", "ext/coreward-record"] {
            let mut document = sample();
            document.pages[0].route = route.to_owned();
            assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);
        }

        let mut document = sample();
        document.pages[0].nodes.clear();
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut value = value();
        value["pages"][0]["nodes"] = serde_json::json!([]);
        assert!(serde_json::from_value::<ProjectedWorkspaceDocument>(value).is_err());
    }

    #[test]
    fn rejects_versions_above_safe_integer() {
        let mut document = sample();
        document.version = MAX_SAFE_VERSION + 1;
        assert!(parse_projected_document(&wire(&document)).is_err());

        let mut document = sample();
        document.version = MAX_SAFE_VERSION;
        assert_eq!(parse_projected_document(&wire(&document)).unwrap(), document);

        let mut value = published_value();
        value["menuVersion"] = serde_json::json!(MAX_SAFE_VERSION + 1);
        assert!(parse_published_value(&value).is_err());

        let mut value = published_value();
        value["menuVersion"] = serde_json::json!(MAX_SAFE_VERSION);
        assert!(parse_published_value(&value).is_ok());
    }
}
