use crate::supplementary_menu::application_supplementary_menu::{MenuGenerationFunding, MenuGenerationPorts};
use crate::quota::domain_quota::{AiRatedCostPlusCharge, FundingSource, QuotaOutcome};
use crate::supplementary_menu::schema_projection::{FieldAccess, ProjectedSchema, project_schema};
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, MenuFieldKind,
};
use crate::supplementary_menu::synthetic_rows::{SyntheticRow, synthetic_rows};
use crate::transport::domain_transport::{AiEndpoint, AiGatewayScope, AiMessage, loopback_base_url};
use crate::workspace::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

pub const WORKSPACE_GENERATION_FEATURE: &str = "workspace-generation";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDraftProvenance {
    pub snapshot_id: String,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub source_version: i64,
    pub menu_version: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDraftRecord {
    pub definition: WorkspaceDocument,
    pub provenance: WorkspaceDraftProvenance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGenerationInput {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub request_id: String,
    pub source_menu: MenuDefinition,
    pub source_document: WorkspaceDocument,
    pub field_access: BTreeMap<String, FieldAccess>,
    pub money_read: bool,
    pub approved_extension_fields: BTreeSet<String>,
    pub instruction: String,
    pub synthetic_row_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGenerationRecord {
    pub draft: WorkspaceDraftRecord,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_attribution: WorkspaceCostAttribution,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceCostAttribution {
    PendingEvidence {
        funding_source: FundingSource,
        request_id: String,
    },
    NotChargeable {
        funding_source: Option<FundingSource>,
    },
}

impl WorkspaceCostAttribution {
    pub fn rate_cost_plus(
        &self,
        reconciled: bool,
        provider_statement_id: &str,
        verified_provider_cost_satang: i64,
        markup_percent: Option<i64>,
        price_revision_id: Option<&str>,
    ) -> Result<AiRatedCostPlusCharge, BusinessError> {
        match self {
            Self::PendingEvidence {
                funding_source,
                request_id,
            } => funding_source.rate_cost_plus(
                QuotaOutcome::Succeeded,
                reconciled,
                request_id,
                provider_statement_id,
                verified_provider_cost_satang,
                markup_percent,
                price_revision_id,
            ),
            Self::NotChargeable {
                funding_source: Some(source),
            } => source.rate_cost_plus(
                QuotaOutcome::Succeeded,
                reconciled,
                "",
                provider_statement_id,
                verified_provider_cost_satang,
                markup_percent,
                price_revision_id,
            ),
            Self::NotChargeable {
                funding_source: None,
            } => Err(BusinessError::new(
                FailureKind::Conflict,
                "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE",
                "Only ERPX-funded AI provider cost can be rated as an ERPX AI charge.",
            )),
        }
    }
}

pub trait WorkspaceGenerationStore: Send {
    type Error: From<BusinessError> + Send;

    fn save_workspace_draft(
        &mut self,
        draft: &WorkspaceDraftRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

fn generation_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_GENERATION_INVALID", message)
}

fn snapshot_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_SNAPSHOT_CHANGED",
        "The AI provider selection changed while the draft was being generated. Review the provider and generate again.",
    )
}

fn identity_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_IDENTITY_MISMATCH",
        "The generated draft does not match the requested supplementary workspace.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_VERSION_MISMATCH",
        "The generated draft does not match the requested supplementary workspace version.",
    )
}

fn not_draft() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_GENERATION_NOT_DRAFT",
        "A generated supplementary workspace draft must remain in draft state.",
    )
}

fn menu_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_MENU_DISABLED",
        "Generate workspace drafts only for an active supplementary menu.",
    )
}

fn unprojected_field() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_UNPROJECTED_FIELD",
        "The generated draft references a field outside the permitted projected schema.",
    )
}

fn source_unprojected_field() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_UNPROJECTED_FIELD",
        "The source workspace references a field outside the permitted projected schema.",
    )
}

fn outbound_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_OUTBOUND_REJECTED",
        "The generation request contains data outside the approved projected schema or synthetic fixtures and was not sent to the AI provider.",
    )
}

const OUTBOUND_KEYS: [&str; 8] = [
    "instruction",
    "workspaceId",
    "companyId",
    "menuId",
    "sourceVersion",
    "menuVersion",
    "projectedSchema",
    "syntheticRows",
];

fn hex_at(chars: &[char], start: usize, len: usize) -> Option<u32> {
    if start + len > chars.len() {
        return None;
    }
    let mut value = 0u32;
    for &c in &chars[start..start + len] {
        value = value.checked_mul(16)?.checked_add(c.to_digit(16)?)?;
    }
    Some(value)
}

fn unescape_once(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            if (n == 'u' || n == 'U') && i + 5 < chars.len() {
                if let Some(code) = hex_at(&chars, i + 2, 4) {
                    if (0xD800..0xDC00).contains(&code)
                        && i + 11 < chars.len()
                        && chars[i + 6] == '\\'
                        && (chars[i + 7] == 'u' || chars[i + 7] == 'U')
                    {
                        if let Some(low) = hex_at(&chars, i + 8, 4)
                            .filter(|l| (0xDC00..0xE000).contains(l))
                        {
                            let cp =
                                0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                            }
                            i += 12;
                            continue;
                        }
                    }
                    if let Some(ch) = char::from_u32(code) {
                        out.push(ch);
                    }
                    i += 6;
                    continue;
                }
            }
            if n == 'x' {
                if let Some(code) =
                    hex_at(&chars, i + 2, 2).and_then(char::from_u32)
                {
                    out.push(code);
                    i += 4;
                    continue;
                }
            }
            out.push(match n {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                other => other,
            });
            i += 2;
            continue;
        }
        if c == '%' && i + 2 < chars.len() {
            if let Some(code) = hex_at(&chars, i + 1, 2)
                .and_then(char::from_u32)
                .filter(|ch| ch.is_ascii_graphic() || *ch == ' ')
            {
                out.push(code);
                i += 3;
                continue;
            }
        }
        if c == '&' {
            let span = 11.min(chars.len() - i);
            if let Some(end) =
                chars[i..i + span].iter().position(|&ch| ch == ';')
            {
                let body: String = if end >= 2 {
                    chars[i + 1..i + end].iter().collect()
                } else {
                    String::new()
                };
                let parsed = body
                    .strip_prefix("#x")
                    .or_else(|| body.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| {
                        body.strip_prefix('#')
                            .and_then(|d| d.parse::<u32>().ok())
                    })
                    .and_then(char::from_u32)
                    .or_else(|| match body.as_str() {
                        "Tab" => Some('\t'),
                        "NewLine" => Some('\n'),
                        "amp" => Some('&'),
                        "apos" => Some('\''),
                        "ast" => Some('*'),
                        "bsol" => Some('\\'),
                        "colon" => Some(':'),
                        "comma" => Some(','),
                        "dollar" => Some('$'),
                        "equals" => Some('='),
                        "grave" => Some('`'),
                        "gt" => Some('>'),
                        "lcub" => Some('{'),
                        "lpar" => Some('('),
                        "lowbar" => Some('_'),
                        "lsqb" => Some('['),
                        "lt" => Some('<'),
                        "minus" | "hyphen" | "dash" | "ndash" | "mdash" => Some('-'),
                        "nbsp" => Some(' '),
                        "num" => Some('#'),
                        "percnt" => Some('%'),
                        "period" => Some('.'),
                        "plus" => Some('+'),
                        "quot" => Some('"'),
                        "rcub" => Some('}'),
                        "rpar" => Some(')'),
                        "rsqb" => Some(']'),
                        "semi" => Some(';'),
                        "sol" => Some('/'),
                        _ => None,
                    });
                if let Some(ch) = parsed {
                    out.push(ch);
                    i += end + 1;
                    continue;
                }
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn canonical(text: &str) -> String {
    let mut cur = text.to_owned();
    for _ in 0..4 {
        let next = unescape_once(&cur);
        if next == cur {
            break;
        }
        cur = next;
    }
    cur.chars()
        .filter(|c| {
            !matches!(
                *c,
                '\u{00ad}'
                    | '\u{061c}'
                    | '\u{180e}'
                    | '\u{200b}'
                    | '\u{200c}'
                    | '\u{200d}'
                    | '\u{200e}'
                    | '\u{200f}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{feff}'
                    | '\u{fff9}'..='\u{fffb}'
            )
        })
        .flat_map(|c| {
            let c = match c {
                '\u{3000}' => ' ',
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
                other => other,
            };
            c.to_lowercase()
        })
        .collect()
}

fn unescaped(text: &str, passes: usize) -> (String, bool) {
    let mut cur = text.to_owned();
    for _ in 0..passes {
        let next = unescape_once(&cur);
        if next == cur {
            return (cur, true);
        }
        cur = next;
    }
    let complete = unescape_once(&cur) == cur;
    (cur, complete)
}

fn incomplete_normalization(text: &str) -> bool {
    !unescaped(text, 4).1
}

fn has_hidden_format(text: &str) -> bool {
    let chars: Vec<char> = unescaped(text, 4).0.chars().collect();
    chars.iter().enumerate().any(|(at, &c)| match c {
        '\u{200c}' | '\u{200d}' => {
            let joined = at > 0
                && at + 1 < chars.len()
                && (chars[at - 1].is_alphanumeric() || !chars[at - 1].is_ascii())
                && (chars[at + 1].is_alphanumeric() || !chars[at + 1].is_ascii());
            !joined
        }
        '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}'
        | '\u{feff}' | '\u{fff9}'..='\u{fffb}' => true,
        _ => false,
    })
}

fn normalization_blocked(text: &str) -> bool {
    incomplete_normalization(text) || has_hidden_format(text)
}

fn token_span(hay: &str, needle: &str) -> Option<(usize, usize)> {
    let h: Vec<char> = hay.chars().collect();
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    let word = |c: char| c.is_alphanumeric() || c == '_';
    for i in 0..=h.len() - n.len() {
        if h[i..i + n.len()] != n[..] {
            continue;
        }
        let lok = if i == 0 || !word(n[0]) {
            true
        } else {
            let p = h[i - 1];
            if word(p) {
                false
            } else if p == '.' || p == '-' {
                i < 2 || !word(h[i - 2])
            } else {
                true
            }
        };
        let j = i + n.len();
        let rok = if j == h.len() || !word(n[n.len() - 1]) {
            true
        } else {
            let q = h[j];
            if word(q) {
                false
            } else if q == '.' || q == '-' {
                j + 1 >= h.len() || !word(h[j + 1])
            } else {
                true
            }
        };
        if lok && rok {
            return Some((i, n.len()));
        }
    }
    None
}

fn token_hit(hay: &str, needle: &str) -> bool {
    token_span(hay, needle).is_some()
}

fn split_digit_spans(text: &str) -> Vec<(String, usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let sep = |c: char| matches!(c, '_' | '-' | '.' | ',' | '/') || c.is_whitespace();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() && !sep(chars[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || sep(chars[i])) {
            i += 1;
        }
        let mut end = i;
        while end > start && sep(chars[end - 1]) {
            end -= 1;
        }
        let Some(first) = (start..end).find(|&at| chars[at].is_ascii_digit()) else {
            continue;
        };
        let segment = &chars[first..end];
        if segment.iter().any(|&c| sep(c)) {
            out.push((
                segment.iter().filter(|c| c.is_ascii_digit()).collect(),
                first,
                end - first,
            ));
        }
    }
    out
}

fn split_digit_runs(text: &str) -> Vec<String> {
    split_digit_spans(text)
        .into_iter()
        .map(|(run, _, _)| run)
        .collect()
}

fn decimal_digits(dec: &str) -> String {
    let (mantissa, exp) = match dec.find(['e', 'E']) {
        Some(at) => (&dec[..at], dec[at + 1..].parse::<i64>().unwrap_or(0)),
        None => (dec, 0),
    };
    let mut digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    if exp > 0 {
        let target = usize::try_from(exp).unwrap_or(0).saturating_add(1);
        if target <= 10000 {
            while digits.len() < target {
                digits.push('0');
            }
        }
    }
    digits
}

fn split_decimal_hit(hay: &str, target: &str) -> bool {
    let digits = decimal_digits(target);
    digits.len() >= 2
        && split_digit_runs(hay)
            .iter()
            .any(|run| run == &digits || normalize_decimal(run) == target)
}

fn split_text_hit(hay: &str, needle: &str) -> bool {
    let digits: String = needle.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.len() >= 4
        && split_digit_runs(hay)
            .iter()
            .any(|run| run.contains(digits.as_str()))
}

fn decimal_spans(text: &str, target: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for source in [false, true] {
        for (dec, start, len) in scan_decimals(text, source) {
            if dec == target && !out.contains(&(start, len)) {
                out.push((start, len));
            }
        }
    }
    out
}

fn decimal_token(text: &str) -> bool {
    let body = text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('+'))
        .unwrap_or(text);
    let parts = scan_decimals(body, true);
    parts.len() == 1 && parts[0].1 == 0 && parts[0].2 == body.chars().count()
}

fn hard_hit(hay: &str, needle: &str) -> bool {
    if token_hit(hay, needle) {
        return true;
    }
    if needle.chars().count() < 8
        && !needle
            .chars()
            .any(|c| c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | ' '))
    {
        return false;
    }
    let exponent = decimal_token(needle) && needle.chars().any(|c| matches!(c, 'e' | 'E'));
    if !exponent {
        return hay.contains(needle) || split_text_hit(hay, needle);
    }
    let h: Vec<char> = hay.chars().collect();
    let n: Vec<char> = needle.chars().collect();
    if n.is_empty() || n.len() > h.len() {
        return false;
    }
    (0..=h.len() - n.len()).any(|i| {
        if h[i..i + n.len()] != n[..] {
            return false;
        }
        let before = i > 0
            && (h[i - 1].is_ascii_digit()
                || ((h[i - 1] == ',' || h[i - 1] == '.')
                    && i > 1
                    && h[i - 2].is_ascii_digit())
                || (matches!(h[i - 1], 'e' | 'E' | '+' | '-')
                    && i > 1
                    && (h[i - 2].is_ascii_digit() || matches!(h[i - 2], 'e' | 'E'))));
        let j = i + n.len();
        let k = if j < h.len() && matches!(h[j], 'e' | 'E') {
            let mut k = j + 1;
            if k < h.len() && matches!(h[k], '+' | '-') {
                k += 1;
            }
            k
        } else {
            j
        };
        let after = j < h.len()
            && (h[j].is_ascii_digit()
                || ((h[j] == ',' || h[j] == '.')
                    && j + 1 < h.len()
                    && h[j + 1].is_ascii_digit())
                || (matches!(h[j], 'e' | 'E') && k < h.len() && h[k].is_ascii_digit()));
        !before && !after
    })
}

fn hard_decimal_hit(hay: &str, target: &str) -> bool {
    decimal_span(hay, target).is_some()
        || scan_decimals(hay, true)
            .iter()
            .any(|(dec, _, _)| dec == target)
        || split_decimal_hit(hay, target)
}

fn distinctive(text: &str) -> bool {
    text.chars().any(|c| !c.is_lowercase())
}

fn cmp_mag(a: &str, b: &str) -> std::cmp::Ordering {
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => a.cmp(b),
        other => other,
    }
}

fn add_mag(a: &str, b: &str) -> String {
    let mut out = Vec::new();
    let (mut i, mut j, mut carry) = (a.len(), b.len(), 0u8);
    while i > 0 || j > 0 || carry > 0 {
        let da = if i > 0 {
            i -= 1;
            a.as_bytes()[i] - b'0'
        } else {
            0
        };
        let db = if j > 0 {
            j -= 1;
            b.as_bytes()[j] - b'0'
        } else {
            0
        };
        let sum = da + db + carry;
        out.push(b'0' + sum % 10);
        carry = sum / 10;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn sub_mag(a: &str, b: &str) -> String {
    let mut out = Vec::new();
    let (mut i, mut j, mut borrow) = (a.len(), b.len(), 0i16);
    while i > 0 {
        i -= 1;
        let db = if j > 0 {
            j -= 1;
            i16::from(b.as_bytes()[j] - b'0')
        } else {
            0
        };
        let mut diff = i16::from(a.as_bytes()[i] - b'0') - db - borrow;
        if diff < 0 {
            diff += 10;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(b'0' + diff as u8);
    }
    while out.len() > 1 && out.last() == Some(&b'0') {
        out.pop();
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn add_delta(exp: &str, delta: i64) -> String {
    use std::cmp::Ordering;
    let (exp_neg, exp_digits) = match exp.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, exp.strip_prefix('+').unwrap_or(exp)),
    };
    let trimmed = exp_digits.trim_start_matches('0');
    let (neg, mag) = if trimmed.is_empty() {
        (false, "0")
    } else {
        (exp_neg, trimmed)
    };
    let d_neg = delta < 0;
    let d_mag = delta.unsigned_abs().to_string();
    if mag == "0" {
        return if d_neg && d_mag != "0" {
            format!("-{d_mag}")
        } else {
            d_mag
        };
    }
    if neg == d_neg {
        let sum = add_mag(mag, &d_mag);
        return if neg && sum != "0" {
            format!("-{sum}")
        } else {
            sum
        };
    }
    match cmp_mag(mag, &d_mag) {
        Ordering::Greater => {
            let diff = sub_mag(mag, &d_mag);
            if neg && diff != "0" {
                format!("-{diff}")
            } else {
                diff
            }
        }
        Ordering::Less => {
            let diff = sub_mag(&d_mag, mag);
            if d_neg && diff != "0" {
                format!("-{diff}")
            } else {
                diff
            }
        }
        Ordering::Equal => "0".to_owned(),
    }
}

fn normalize_decimal(raw: &str) -> String {
    let stripped: String = raw.chars().filter(|c| *c != ',').collect();
    let cleaned = stripped.strip_prefix('-').unwrap_or(&stripped);
    let (mantissa, exp_str) = match cleaned.find(['e', 'E']) {
        Some(at) => {
            let exp_part = &cleaned[at + 1..];
            let exp_digits = exp_part
                .strip_prefix('+')
                .or_else(|| exp_part.strip_prefix('-'))
                .unwrap_or(exp_part);
            if exp_digits.is_empty()
                || !exp_digits.bytes().all(|b| b.is_ascii_digit())
            {
                return cleaned.to_lowercase();
            }
            (&cleaned[..at], exp_part)
        }
        None => (cleaned, "0"),
    };
    if mantissa.matches('.').count() > 1
        || !mantissa.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        || !mantissa.bytes().any(|b| b.is_ascii_digit())
    {
        return cleaned.to_lowercase();
    }
    let (int, frac) = match mantissa.split_once('.') {
        Some((i, f)) => (i, f),
        None => (mantissa, ""),
    };
    let digits = format!("{int}{frac}");
    let Some(first) = digits.bytes().position(|b| b != b'0') else {
        return "0e0".to_owned();
    };
    let sig = digits[first..].trim_end_matches('0');
    let delta = int.len() as i64 - first as i64 - 1;
    let exp = add_delta(exp_str, delta);
    if sig.len() == 1 {
        format!("{sig}e{exp}")
    } else {
        format!("{}.{}e{exp}", &sig[..1], &sig[1..])
    }
}

fn decimal_of_number(number: &serde_json::Number) -> Option<String> {
    let dec = normalize_decimal(&number.to_string());
    (!dec.is_empty()).then_some(dec)
}

fn parse_decimal_str(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if body.is_empty() {
        return None;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for c in body.chars() {
        match c {
            '0'..='9' | ',' => {
                seen_digit = seen_digit || c.is_ascii_digit();
            }
            '.' if !seen_dot => {
                seen_dot = true;
            }
            _ => return None,
        }
    }
    seen_digit.then(|| normalize_decimal(body))
}

fn significant_digits(dec: &str) -> usize {
    let Some(at) = dec.find(['e', 'E']) else {
        return dec
            .chars()
            .filter(|c| c.is_ascii_digit())
            .skip_while(|c| *c == '0')
            .count();
    };
    let mantissa_digits: String = dec[..at]
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let sig_len = mantissa_digits.trim_start_matches('0').len();
    let exp_part = &dec[at + 1..];
    let (neg, exp_digits) = match exp_part.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, exp_part.strip_prefix('+').unwrap_or(exp_part)),
    };
    let mut exp: i128 = 0;
    for b in exp_digits.bytes().filter(|b| b.is_ascii_digit()) {
        exp = (exp * 10 + i128::from(b - b'0')).min(1_000_000);
    }
    if neg && exp > 0 {
        return sig_len;
    }
    i128::try_from(sig_len).unwrap_or(0).max(exp + 1) as usize
}

fn integer_token(dec: &str) -> Option<String> {
    let at = dec.find(['e', 'E'])?;
    let exp: i64 = dec[at + 1..].parse().ok()?;
    if exp < 0 {
        return Some("0e0".to_owned());
    }
    let sig: String = dec[..at]
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    let e = usize::try_from(exp).ok()?;
    if e + 1 >= sig.len() {
        return None;
    }
    let prefix = sig[..e + 1].trim_end_matches('0');
    if prefix.is_empty() {
        return Some("0e0".to_owned());
    }
    let mant = if prefix.len() == 1 {
        prefix.to_owned()
    } else {
        format!("{}.{}", &prefix[..1], &prefix[1..])
    };
    Some(format!("{mant}e{e}"))
}

fn scan_decimals(text: &str, source: bool) -> Vec<(String, usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == ',') {
            i += 1;
        }
        if i < chars.len()
            && chars[i] == '.'
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
        {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
            let mut j = i + 1;
            if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                j += 1;
            }
            if j < chars.len() && chars[j].is_ascii_digit() {
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let prev_ok = source || start == 0 || {
            let p = chars[start - 1];
            !(p.is_alphanumeric() || p == '_' || p == '.' || p == ',')
        };
        if prev_ok {
            let raw: String = chars[start..i].iter().collect();
            out.push((normalize_decimal(&raw), start, i - start));
        }
    }
    out
}

fn decimal_span(text: &str, target: &str) -> Option<(usize, usize)> {
    scan_decimals(text, false)
        .into_iter()
        .find(|(dec, _, _)| dec == target)
        .map(|(_, start, len)| (start, len))
}

fn numeric_tokens(text: &str, set: &mut BTreeSet<String>) {
    for (dec, _, _) in scan_decimals(text, false) {
        if let Some(int) = integer_token(&dec) {
            set.insert(int);
        }
        set.insert(dec);
    }
}

fn words_with_spans(text: &str) -> Vec<(String, usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphanumeric() || chars[i] == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push((chars[start..i].iter().collect(), start, i - start));
        } else {
            i += 1;
        }
    }
    out
}

fn copy_context(words: &[(String, usize, usize)], span: (usize, usize)) -> bool {
    let end = span.0 + span.1;
    let before: Vec<&str> = words
        .iter()
        .filter(|w| w.1 + w.2 <= span.0)
        .map(|w| w.0.as_str())
        .collect();
    let after: Vec<&str> = words
        .iter()
        .filter(|w| w.1 >= end)
        .map(|w| w.0.as_str())
        .collect();
    const STRONG: [&str; 27] = [
        "use",
        "using",
        "used",
        "set",
        "sets",
        "setting",
        "assign",
        "assigned",
        "default",
        "defaults",
        "defaulted",
        "initial",
        "initialize",
        "fill",
        "filled",
        "prefill",
        "populate",
        "insert",
        "copy",
        "copied",
        "paste",
        "enter",
        "write",
        "cap",
        "capped",
        "limit",
        "limited",
    ];
    if before.iter().rev().take(4).any(|w| STRONG.contains(w)) {
        return true;
    }
    if let Some(last) = before.last() {
        if ["to", "at", "with", "into", "as", "is", "be", "equals", "equal", "for", "from"]
            .contains(last)
        {
            return true;
        }
    }
    after
        .iter()
        .take(2)
        .any(|w| ["as", "is", "equals", "equal", "default", "defaults"].contains(w))
}

fn near_context(
    words: &[(String, usize, usize)],
    span: (usize, usize),
    ctx: &[String],
) -> bool {
    if ctx.is_empty() {
        return false;
    }
    let end = span.0 + span.1;
    let mut window: Vec<&str> = words
        .iter()
        .filter(|w| w.1 + w.2 <= span.0)
        .map(|w| w.0.as_str())
        .collect();
    let before_len = window.len();
    for w in words.iter().filter(|w| w.1 >= end) {
        window.push(w.0.as_str());
    }
    let count = window.len();
    let lo = before_len.saturating_sub(4);
    let hi = (before_len + 4).min(count);
    ctx.iter()
        .any(|c| window[lo..hi].iter().any(|w| *w == c.as_str()))
}

fn sensitive_alias(text: &str) -> bool {
    let compact: String = canonical(text)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    compact == "auth"
        || compact == "pin"
        || compact == "otp"
        || compact == "cvv"
        || [
            "password",
            "passwd",
            "secret",
            "token",
            "apikey",
            "accesskey",
            "privatekey",
            "credential",
            "credentials",
            "authorization",
            "bankaccount",
            "iban",
            "salary",
            "wage",
            "payroll",
        ]
        .iter()
        .any(|a| compact.contains(*a))
}

fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
        || [
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "github_pat_",
            "xoxb-",
            "xoxp-",
            "xoxa-",
            "xoxr-",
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
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .filter(|c| c.is_ascii_alphanumeric())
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
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    let mut from = 0;
    while let Some(scheme) = lower[from..].find("://") {
        let start = from + scheme;
        let rest = &lower[start + 3..];
        let end = rest.find('/').unwrap_or(rest.len());
        if rest[..end].contains('@') {
            return true;
        }
        from = start + 3;
    }
    const KEYS: [&str; 20] = [
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesskey",
        "auth_token",
        "secret_key",
        "secret-key",
        "secretkey",
        "client_secret",
        "private_key",
        "privatekey",
        "token",
        "secret",
        "authorization",
        "credential",
        "credentials",
    ];
    KEYS.iter().any(|key| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let mut rest = lower[from + at + key.len()..].trim_start();
            if rest.starts_with(['"', '\'', '`']) {
                rest = rest[1..].trim_start();
            }
            if rest.starts_with('=') || rest.starts_with(':') {
                return true;
            }
            from += at + key.len();
        }
        false
    })
}

fn document_texts(nodes: &[DocumentNode], out: &mut Vec<String>) {
    for node in nodes {
        if let Some(text) = &node.text {
            out.push(text.clone());
        }
        if let Some(label) = &node.label {
            out.push(label.clone());
        }
        for value in node.props.values() {
            match value {
                NodePropValue::Text(text) => out.push(text.clone()),
                NodePropValue::Number(number) => out.push(number.to_string()),
                NodePropValue::Boolean(_) => {}
            }
        }
        document_texts(&node.children, out);
    }
}

fn validate_outbound(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
    endpoint: &AiEndpoint,
) -> Result<(), BusinessError> {
    let request = workspace_generation_request_with_key(
        input,
        projected,
        rows,
        endpoint.api_key.as_deref().filter(|key| !key.is_empty()),
    );
    let object = request.as_object().ok_or_else(outbound_rejected)?;
    if object.len() != OUTBOUND_KEYS.len()
        || OUTBOUND_KEYS.iter().any(|key| !object.contains_key(*key))
    {
        return Err(outbound_rejected());
    }
    let approved =
        ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    let expected = project_schema(
        &input.source_menu,
        &approved,
        &input.field_access,
        input.money_read,
    )
    .map_err(|_| outbound_rejected())?;
    if *projected != expected {
        return Err(outbound_rejected());
    }
    let expected_rows =
        synthetic_rows(&projected.fields, rows.len()).map_err(|_| outbound_rejected())?;
    if rows != expected_rows.as_slice() {
        return Err(outbound_rejected());
    }
    if instruction_leaks(
        input,
        projected,
        rows,
        endpoint.api_key.as_deref().filter(|key| !key.is_empty()),
    ) {
        return Err(outbound_rejected());
    }
    Ok(())
}

fn instruction_leaks(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
    api_key: Option<&str>,
) -> bool {
    if incomplete_normalization(&input.instruction) {
        return true;
    }
    let projected_names: BTreeSet<&str> = projected
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut trusted: BTreeSet<String> = BTreeSet::new();
    for field in &projected.fields {
        trusted.insert(canonical(&field.name));
        trusted.insert(canonical(&field.extension_field));
    }
    for row in rows {
        trusted.insert(canonical(&row.id));
        for value in row.values.values() {
            if let Some(text) = value.as_str() {
                trusted.insert(canonical(text));
            }
        }
    }
    trusted.insert(canonical(&input.source_document.id));
    trusted.insert(canonical(&input.company_id));
    trusted.insert(canonical(&input.source_menu.id));
    let mut trusted_nums: BTreeSet<String> = BTreeSet::new();
    numeric_tokens(
        &serde_json::to_string(projected).unwrap_or_default(),
        &mut trusted_nums,
    );
    numeric_tokens(
        &serde_json::to_string(rows).unwrap_or_default(),
        &mut trusted_nums,
    );
    numeric_tokens(
        &input.source_document.version.to_string(),
        &mut trusted_nums,
    );
    numeric_tokens(&input.source_menu.version.to_string(), &mut trusted_nums);
    let hay = canonical(&input.instruction);
    if credential_shaped(&hay) {
        return true;
    }
    if let Some(key) = api_key {
        if normalization_blocked(key) {
            return true;
        }
        if token_hit(&hay, &canonical(key)) {
            return true;
        }
        let trimmed = key.trim();
        if trimmed.chars().count() >= 8 {
            let needle = canonical(trimmed);
            if !needle.is_empty() && hay.contains(&needle) {
                return true;
            }
        }
    }
    fn collect(
        value: &Value,
        force_hard: bool,
        ctx: &[String],
        texts: &mut Vec<String>,
        hard_nums: &mut Vec<String>,
        soft_texts: &mut Vec<(String, Vec<String>)>,
        soft_nums: &mut Vec<(String, Vec<String>)>,
        blocked: &mut bool,
    ) {
        match value {
            Value::String(s) => {
                if normalization_blocked(s) {
                    *blocked = true;
                }
                let c = canonical(s);
                for (dec, _, _) in scan_decimals(&c, true) {
                    if force_hard || significant_digits(&dec) >= 4 {
                        hard_nums.push(dec);
                    } else {
                        soft_nums.push((dec, ctx.to_vec()));
                    }
                }
                if !c.is_empty() {
                    if force_hard || distinctive(s) {
                        texts.push(c);
                    } else if c.chars().count() >= 2 {
                        soft_texts.push((c, ctx.to_vec()));
                    }
                }
                if let Some(dec) = parse_decimal_str(s) {
                    if force_hard || significant_digits(&dec) >= 4 {
                        hard_nums.push(dec);
                    } else {
                        soft_nums.push((dec, ctx.to_vec()));
                    }
                }
            }
            Value::Number(n) => {
                if let Some(dec) = decimal_of_number(n) {
                    if force_hard || significant_digits(&dec) >= 4 {
                        hard_nums.push(dec);
                    } else {
                        soft_nums.push((dec, ctx.to_vec()));
                    }
                }
            }
            Value::Bool(b) => {
                let t = if *b { "true" } else { "false" }.to_owned();
                if force_hard {
                    texts.push(t);
                } else {
                    soft_texts.push((t, ctx.to_vec()));
                }
            }
            Value::Array(items) => {
                for item in items {
                    collect(
                        item,
                        force_hard,
                        ctx,
                        texts,
                        hard_nums,
                        soft_texts,
                        soft_nums,
                        blocked,
                    );
                }
            }
            Value::Object(entries) => {
                for (key, entry) in entries {
                    if normalization_blocked(key) {
                        *blocked = true;
                    }
                    let alias = sensitive_alias(key);
                    let kc = canonical(key);
                    if !alias && distinctive(key) && kc.chars().count() >= 4 {
                        texts.push(kc.clone());
                    }
                    let mut child_ctx = ctx.to_vec();
                    child_ctx.push(kc);
                    collect(
                        entry,
                        force_hard || alias,
                        &child_ctx,
                        texts,
                        hard_nums,
                        soft_texts,
                        soft_nums,
                        blocked,
                    );
                }
            }
            _ => {}
        }
    }
    let mut blocked = false;
    let mut hard: Vec<String> = Vec::new();
    for field in &projected.fields {
        if normalization_blocked(&field.label) {
            blocked = true;
        }
        let label = canonical(&field.label);
        if !label.is_empty()
            && label != canonical(&field.name)
            && label != canonical(&field.extension_field)
        {
            hard.push(label);
        }
        for source in input
            .source_menu
            .fields
            .iter()
            .filter(|source| source.name == field.name)
        {
            if normalization_blocked(&source.label) {
                blocked = true;
            }
            let label = canonical(&source.label);
            if !label.is_empty()
                && label != canonical(&field.name)
                && label != canonical(&field.extension_field)
                && label != canonical(&source.name)
                && label != canonical(&source.extension_field)
            {
                hard.push(label);
            }
        }
    }
    let mut defaults: Vec<String> = Vec::new();
    let mut hard_nums: Vec<String> = Vec::new();
    let mut soft_texts: Vec<(String, Vec<String>)> = Vec::new();
    let mut soft_nums: Vec<(String, Vec<String>)> = Vec::new();
    for field in &input.source_menu.fields {
        for tag in field
            .audience
            .iter()
            .chain(field.read_audience.iter())
            .chain(field.export_audience.iter())
        {
            if normalization_blocked(tag) {
                blocked = true;
            }
            let t = canonical(tag);
            if t.chars().count() >= 4 {
                hard.push(t);
            }
        }
        if let Some(default) = field.default.as_ref() {
            let mut ctx: Vec<String> = Vec::new();
            let sensitive_field = !projected_names.contains(field.name.as_str())
                || field.kind == MenuFieldKind::Money
                || sensitive_alias(&field.name)
                || sensitive_alias(&field.label)
                || sensitive_alias(&field.extension_field);
            if sensitive_field {
                for part in [&field.name, &field.label, &field.extension_field] {
                    ctx.extend(
                        words_with_spans(&canonical(part))
                            .into_iter()
                            .map(|(w, _, _)| w),
                    );
                }
                ctx.extend(
                    [
                        "amount",
                        "money",
                        "salary",
                        "wage",
                        "pay",
                        "payroll",
                        "charge",
                        "price",
                        "cost",
                        "secret",
                        "token",
                        "password",
                        "credential",
                        "bank",
                        "account",
                        "private",
                        "key",
                    ]
                    .iter()
                    .map(|w| w.to_string()),
                );
            }
            collect(
                default,
                false,
                &ctx,
                &mut defaults,
                &mut hard_nums,
                &mut soft_texts,
                &mut soft_nums,
                &mut blocked,
            );
        }
        if !projected_names.contains(field.name.as_str()) {
            for cand in [field.label.as_str(), field.extension_field.as_str()] {
                if normalization_blocked(cand) {
                    blocked = true;
                }
                let t = canonical(cand);
                if t.chars().count() >= 4
                    || (t.chars().count() >= 2 && sensitive_alias(cand))
                {
                    hard.push(t);
                }
            }
            if normalization_blocked(&field.name) {
                blocked = true;
            }
            let t = canonical(&field.name);
            if t.chars().count() >= 2 {
                hard.push(t);
            }
            if let Some(rule) = &field.validation {
                for bound in [
                    rule.min_length,
                    rule.max_length,
                    rule.min_value,
                    rule.max_value,
                ]
                .into_iter()
                .flatten()
                {
                    let dec = normalize_decimal(&bound.to_string());
                    if significant_digits(&dec) >= 4 {
                        hard_nums.push(dec);
                    }
                }
            }
        }
    }
    let mut doc_texts_all: Vec<String> = vec![
        input.source_document.title.clone(),
        input.source_menu.title.clone(),
        input.source_menu.storage.collection.clone(),
    ];
    for page in &input.source_document.pages {
        doc_texts_all.push(page.title.clone());
        document_texts(&page.children, &mut doc_texts_all);
    }
    let mut doc_nums: BTreeSet<String> = BTreeSet::new();
    for text in &doc_texts_all {
        let t = canonical(text);
        numeric_tokens(&t, &mut doc_nums);
        if t.chars().count() >= 8 && distinctive(text) && !trusted.contains(&t) {
            hard.push(t);
        }
    }
    if blocked {
        return true;
    }
    if hard
        .iter()
        .chain(defaults.iter())
        .any(|n| !trusted.contains(n) && hard_hit(&hay, n))
    {
        return true;
    }
    if hard_nums
        .iter()
        .any(|d| !trusted_nums.contains(d) && hard_decimal_hit(&hay, d))
    {
        return true;
    }
    if doc_nums
        .iter()
        .any(|d| {
            !trusted_nums.contains(d)
                && significant_digits(d) >= 4
                && hard_decimal_hit(&hay, d)
        })
    {
        return true;
    }
    let words = words_with_spans(&hay);
    for (text, ctx) in &soft_texts {
        if trusted.contains(text) {
            continue;
        }
        if let Some(span) = token_span(&hay, text) {
            if copy_context(&words, span) || near_context(&words, span, ctx) {
                return true;
            }
        }
    }
    let split_runs = split_digit_spans(&hay);
    for (dec, ctx) in &soft_nums {
        if trusted_nums.contains(dec) {
            continue;
        }
        for span in decimal_spans(&hay, dec) {
            if copy_context(&words, span) || near_context(&words, span, ctx) {
                return true;
            }
        }
        let digits = decimal_digits(dec);
        for (run, start, len) in &split_runs {
            if run == &digits || normalize_decimal(run) == *dec {
                let span = (*start, *len);
                if copy_context(&words, span) || near_context(&words, span, ctx) {
                    return true;
                }
            }
        }
    }
    false
}

fn descriptive(label: &str, name: &str) -> bool {
    let label = label.trim();
    !label.is_empty() && label != name
}

fn rows_suppressed(input: &WorkspaceGenerationInput, projected: &ProjectedSchema) -> bool {
    projected.fields.iter().any(|field| {
        field.default.is_some()
            || descriptive(&field.label, &field.name)
            || input.source_menu.fields.iter().any(|source| {
                source.name == field.name
                    && (source.default.is_some() || descriptive(&source.label, &source.name))
            })
    })
}

fn funding_source(funding: MenuGenerationFunding) -> Option<FundingSource> {
    match funding {
        MenuGenerationFunding::Erpx => Some(FundingSource::Erpx),
        MenuGenerationFunding::Byok => Some(FundingSource::Byok),
        MenuGenerationFunding::Local => Some(FundingSource::Local),
        MenuGenerationFunding::Simulation => None,
    }
}

fn cost_attribution(
    funding: MenuGenerationFunding,
    request_id: &str,
) -> WorkspaceCostAttribution {
    match funding_source(funding) {
        Some(FundingSource::Erpx) => WorkspaceCostAttribution::PendingEvidence {
            funding_source: FundingSource::Erpx,
            request_id: request_id.to_owned(),
        },
        other => WorkspaceCostAttribution::NotChargeable {
            funding_source: other,
        },
    }
}

const WORKSPACE_GENERATION_SYSTEM_PROMPT: &str = "You are ERPX's supplementary-workspace designer. Return only a valid JSON object, without Markdown fences, describing one declarative supplementary workspace document with id, companyId, title, version, state, menuId, and pages[].id, pages[].title, pages[].route, and pages[].children nodes using only approved section, text, menu_field_value, menu_field_list, menu_link, menu_status, and menu_form version 1 components bound only to fields present in the projected schema. A menu_form may carry only an optional label, must not bind a field directly, and must contain between 1 and 32 direct menu_field_value leaf children, each bound to a distinct field present in the projected schema and with no nested children. A menu_form must never carry URLs, actions, scripts, executable content, live records, or field names outside the projected schema. Use only extension routes and field bindings present in the projected schema. Never reference a Core screen, command, route, or table, and never include executable content. Base the draft only on the supplied projected schema and synthetic example rows, which contain no production data.";

const WORKSPACE_FALLBACK_INSTRUCTION: &str =
    "Design a workspace from the projected schema and synthetic rows only.";

#[cfg(test)]
fn workspace_generation_request(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Value {
    workspace_generation_request_with_key(input, projected, rows, None)
}

pub fn workspace_generation_request_with_key(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
    api_key: Option<&str>,
) -> Value {
    let keep: BTreeSet<&str> = projected.fields.iter().map(|field| field.name.as_str()).collect();
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    let mut projected = match project_schema(
        &input.source_menu,
        &approved,
        &input.field_access,
        input.money_read,
    ) {
        Ok(expected) => {
            let fields = expected
                .fields
                .into_iter()
                .filter(|field| keep.contains(field.name.as_str()))
                .collect();
            ProjectedSchema {
                fields,
                field_types: expected.field_types,
            }
        }
        Err(_) => ProjectedSchema {
            fields: Vec::new(),
            field_types: Vec::new(),
        },
    };
    for field in &mut projected.fields {
        field.default = None;
        field.audience.clear();
        field.read_audience.clear();
        field.export_audience.clear();
    }
    projected
        .field_types
        .retain(|descriptor| projected.fields.iter().any(|field| field.kind == descriptor.kind));
    let rows: Vec<SyntheticRow> = if rows_suppressed(input, &projected) {
        Vec::new()
    } else {
        match synthetic_rows(&projected.fields, rows.len()) {
            Ok(expected) if expected.as_slice() == rows => expected,
            _ => Vec::new(),
        }
    };
    let instruction = if input.instruction.trim().is_empty()
        || instruction_leaks(
            input,
            &projected,
            &rows,
            api_key.filter(|key| !key.is_empty()),
        )
    {
        WORKSPACE_FALLBACK_INSTRUCTION.to_owned()
    } else {
        input.instruction.clone()
    };
    for field in &mut projected.fields {
        field.label = field.name.clone();
    }
    json!({
        "instruction": instruction,
        "workspaceId": input.source_document.id,
        "companyId": input.company_id,
        "menuId": input.source_menu.id,
        "sourceVersion": input.source_document.version,
        "menuVersion": input.source_menu.version,
        "projectedSchema": projected,
        "syntheticRows": rows,
    })
}

#[cfg(test)]
fn workspace_generation_messages(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Vec<AiMessage> {
    workspace_generation_messages_with_key(input, projected, rows, None)
}

pub fn workspace_generation_messages_with_key(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
    api_key: Option<&str>,
) -> Vec<AiMessage> {
    vec![
        AiMessage::system(WORKSPACE_GENERATION_SYSTEM_PROMPT),
        AiMessage::user(
            workspace_generation_request_with_key(input, projected, rows, api_key).to_string(),
        ),
    ]
}

fn workspace_generation_schema_only_prompt() -> String {
    format!(
        "{WORKSPACE_GENERATION_SYSTEM_PROMPT} This attempt is schema-only: no example rows are supplied, so base the draft only on the projected schema, the instruction, and the supplied identifiers."
    )
}

fn workspace_generation_schema_only_messages(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    api_key: Option<&str>,
) -> Vec<AiMessage> {
    vec![
        AiMessage::system(workspace_generation_schema_only_prompt()),
        AiMessage::user(workspace_generation_request_with_key(input, projected, &[], api_key).to_string()),
    ]
}

fn bound_fields(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) {
    for node in nodes {
        if let Some(field) = &node.field {
            bound.insert(field.clone());
        }
        if let Some(NodePropValue::Text(field)) = node.props.get("field") {
            bound.insert(field.clone());
        }
        bound_fields(&node.children, bound);
    }
}

const MENU_FORM_COMPONENT: &str = "menu_form";
const MENU_FORM_LEAF_COMPONENT: &str = "menu_field_value";
const MENU_FORM_MAX_LEAVES: usize = 32;

fn menu_form_invalid() -> BusinessError {
    generation_invalid(
        "A generated menu_form must carry only an optional label, bind no field directly, and contain 1 to 32 direct menu_field_value leaves with distinct projected field bindings and no nested children, URLs, or actions.",
    )
}

fn node_field(node: &DocumentNode) -> Option<&str> {
    match (&node.field, node.props.get("field")) {
        (Some(field), Some(NodePropValue::Text(prop))) if field == prop => Some(field),
        (Some(field), None) => Some(field),
        (None, Some(NodePropValue::Text(prop))) => Some(prop),
        _ => None,
    }
}

fn validate_menu_form(node: &DocumentNode) -> Result<(), BusinessError> {
    let label_ok = match node.props.get("label") {
        None | Some(NodePropValue::Text(_)) => true,
        Some(_) => false,
    };
    if node.field.is_some()
        || node.text.is_some()
        || !label_ok
        || node.props.keys().any(|name| name.as_str() != "label")
    {
        return Err(menu_form_invalid());
    }
    if node.children.is_empty() || node.children.len() > MENU_FORM_MAX_LEAVES {
        return Err(menu_form_invalid());
    }
    let mut fields = BTreeSet::new();
    for child in &node.children {
        if child.component != MENU_FORM_LEAF_COMPONENT || !child.children.is_empty() {
            return Err(menu_form_invalid());
        }
        let Some(field) = node_field(child) else {
            return Err(menu_form_invalid());
        };
        if field.trim().is_empty() || !fields.insert(field.to_owned()) {
            return Err(menu_form_invalid());
        }
    }
    Ok(())
}

fn validate_menu_forms(nodes: &[DocumentNode]) -> Result<(), BusinessError> {
    for node in nodes {
        if node.component == MENU_FORM_COMPONENT {
            validate_menu_form(node)?;
        } else {
            validate_menu_forms(&node.children)?;
        }
    }
    Ok(())
}

fn nodes_clean(nodes: &[DocumentNode]) -> bool {
    nodes.iter().all(|node| {
        !credential_shaped(&node.id)
            && !credential_shaped(&node.component)
            && node.field.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.label.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.text.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.props.iter().all(|(key, value)| {
                !credential_shaped(key)
                    && !matches!(value, NodePropValue::Text(text) if credential_shaped(text))
            })
            && nodes_clean(&node.children)
    })
}

fn draft_clean(draft: &WorkspaceDocument) -> bool {
    !credential_shaped(&draft.id)
        && !credential_shaped(&draft.company_id)
        && !credential_shaped(&draft.menu_id)
        && !credential_shaped(&draft.title)
        && draft.pages.iter().all(|page| {
            !credential_shaped(&page.id)
                && !credential_shaped(&page.title)
                && !credential_shaped(&page.route)
                && nodes_clean(&page.children)
        })
}

pub fn validate_workspace_draft(
    draft: &WorkspaceDocument,
    source_document: &WorkspaceDocument,
    source_menu: &MenuDefinition,
    approved: &ApprovedFields,
    projected: &ProjectedSchema,
) -> Result<(), BusinessError> {
    if draft.id != source_document.id
        || draft.company_id != source_document.company_id
        || draft.menu_id != source_menu.id
    {
        return Err(identity_mismatch());
    }
    if draft.version != source_document.version {
        return Err(version_mismatch());
    }
    if draft.state != MenuDefinitionState::Draft {
        return Err(not_draft());
    }
    if source_menu.state == MenuDefinitionState::Disabled {
        return Err(menu_disabled());
    }
    if !draft_clean(draft) {
        return Err(generation_invalid("Provide a valid workspace generation draft."));
    }
    draft.validate(source_menu, approved)?;
    for page in &draft.pages {
        validate_menu_forms(&page.children)?;
    }
    let permitted: BTreeSet<&str> = projected
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut bound = BTreeSet::new();
    for page in &draft.pages {
        bound_fields(&page.children, &mut bound);
    }
    if bound
        .iter()
        .any(|field| !permitted.contains(field.as_str()))
    {
        return Err(unprojected_field());
    }
    Ok(())
}

pub async fn generate_workspace_draft<G: MenuGenerationPorts, S: WorkspaceGenerationStore>(
    generation: &mut G,
    store: &mut S,
    input: &WorkspaceGenerationInput,
) -> Result<WorkspaceGenerationRecord, S::Error> {
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.holding_id, 180)
        || !bounded(&input.company_id, 180)
        || !bounded(&input.request_id, 180)
        || input.instruction.trim().is_empty()
        || input.instruction.chars().count() > 4000
        || input.instruction.chars().any(char::is_control)
        || input.source_menu.company_id != input.company_id
        || input.source_document.company_id != input.company_id
        || input.source_document.menu_id != input.source_menu.id
    {
        return Err(generation_invalid(
            "Provide a bounded workspace generation request for the selected Company.",
        )
        .into());
    }
    if input.source_menu.state == MenuDefinitionState::Disabled {
        return Err(menu_disabled().into());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    input
        .source_document
        .validate(&input.source_menu, &approved)?;
    let projected = project_schema(
        &input.source_menu,
        &approved,
        &input.field_access,
        input.money_read,
    )?;
    if projected.fields.is_empty() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_NO_PERMITTED_FIELDS",
            "No readable supplementary menu fields are available to base a draft on.",
        )
        .into());
    }
    let permitted: BTreeSet<&str> = projected
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut bound = BTreeSet::new();
    for page in &input.source_document.pages {
        bound_fields(&page.children, &mut bound);
    }
    if bound
        .iter()
        .any(|field| !permitted.contains(field.as_str()))
    {
        return Err(source_unprojected_field().into());
    }
    let suppressed = rows_suppressed(input, &projected);
    let rows = if suppressed {
        Vec::new()
    } else {
        synthetic_rows(&projected.fields, input.synthetic_row_count)?
    };
    let resolved = generation.resolve().await?;
    if resolved.snapshot.company_id != input.company_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_COMPANY_MISMATCH",
            "The selected AI provider belongs to another Company scope.",
        )
        .into());
    }
    let endpoint_mismatch = match resolved.snapshot.funding {
        MenuGenerationFunding::Local => loopback_base_url(&resolved.endpoint.base_url).is_err(),
        MenuGenerationFunding::Byok | MenuGenerationFunding::Erpx => {
            loopback_base_url(&resolved.endpoint.base_url).is_ok()
        }
        MenuGenerationFunding::Simulation => false,
    };
    if endpoint_mismatch {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_ENDPOINT_MISMATCH",
            "The AI provider endpoint does not match the selected provider funding.",
        )
        .into());
    }
    if credential_shaped(&resolved.snapshot.snapshot_id)
        || credential_shaped(&resolved.snapshot.provider)
        || credential_shaped(&resolved.snapshot.model)
        || resolved
            .snapshot
            .connection_id
            .as_deref()
            .is_some_and(credential_shaped)
    {
        return Err(generation_invalid("Provide a valid workspace generation draft.").into());
    }
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let mut endpoint = resolved.endpoint.clone();
    if let Some(funding) = funding_source(resolved.snapshot.funding) {
        endpoint = endpoint.with_gateway(AiGatewayScope {
            holding_id: input.holding_id.clone(),
            company_id: input.company_id.clone(),
            branch_id: input.branch_id.clone(),
            connection_id: resolved.snapshot.connection_id.clone(),
            funding_source: funding,
            feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
            request_id: input.request_id.clone(),
            usage_id: None,
        });
    }
    validate_outbound(input, &projected, &rows, &endpoint)?;
    let messages = if suppressed {
        workspace_generation_schema_only_messages(
            input,
            &projected,
            endpoint.api_key.as_deref().filter(|key| !key.is_empty()),
        )
    } else {
        workspace_generation_messages_with_key(
            input,
            &projected,
            &rows,
            endpoint.api_key.as_deref().filter(|key| !key.is_empty()),
        )
    };
    let generated = match generation.generate(&endpoint, &messages).await {
        Ok(generated) => generated,
        Err(error) if error.kind == FailureKind::Unavailable => {
            if !generation.snapshot_holds(&resolved.snapshot).await? {
                return Err(snapshot_changed().into());
            }
            validate_outbound(input, &projected, &[], &endpoint)?;
            let retry_messages = workspace_generation_schema_only_messages(
                input,
                &projected,
                endpoint.api_key.as_deref().filter(|key| !key.is_empty()),
            );
            generation.generate(&endpoint, &retry_messages).await?
        }
        Err(error) => return Err(error.into()),
    };
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let draft = WorkspaceDocument::parse(&generated.result)?;
    validate_workspace_draft(
        &draft,
        &input.source_document,
        &input.source_menu,
        &approved,
        &projected,
    )?;
    let provenance = WorkspaceDraftProvenance {
        snapshot_id: resolved.snapshot.snapshot_id.clone(),
        funding: resolved.snapshot.funding,
        provider: resolved.snapshot.provider.clone(),
        model: resolved.snapshot.model.clone(),
        feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
        connection_id: resolved.snapshot.connection_id.clone(),
        revision: resolved.snapshot.revision,
        settings_version: resolved.snapshot.settings_version,
        source_version: input.source_document.version,
        menu_version: input.source_menu.version,
    };
    let record = WorkspaceDraftRecord {
        definition: draft,
        provenance,
    };
    store.save_workspace_draft(&record).await?;
    Ok(WorkspaceGenerationRecord {
        funding: record.provenance.funding,
        provider: record.provenance.provider.clone(),
        model: record.provenance.model.clone(),
        input_tokens: generated.input_tokens,
        output_tokens: generated.output_tokens,
        cost_attribution: cost_attribution(record.provenance.funding, &input.request_id),
        draft: record,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::application_supplementary_menu::{MenuProviderSnapshot, MenuResolvedEndpoint};
    use crate::transport::application_transport::GeneratedJson;
    use crate::supplementary_menu::schema_projection::FieldAccess;
    use crate::supplementary_menu::domain_supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuFieldRule, MenuStorageBinding,
    };
    use crate::transport::domain_transport::{AiEndpoint, AiMessageContent, host_of};
    use serde_json::json;

    struct MockGeneration {
        resolved: MenuResolvedEndpoint,
        holds: Vec<bool>,
        failures: Vec<BusinessError>,
        result: Value,
        resolve_calls: usize,
        endpoints: Vec<AiEndpoint>,
        messages: Vec<Vec<AiMessage>>,
    }

    impl MenuGenerationPorts for MockGeneration {
        async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
            self.resolve_calls += 1;
            Ok(self.resolved.clone())
        }

        async fn snapshot_holds(
            &mut self,
            _snapshot: &MenuProviderSnapshot,
        ) -> Result<bool, BusinessError> {
            if self.holds.is_empty() {
                Ok(true)
            } else {
                Ok(self.holds.remove(0))
            }
        }

        async fn generate(
            &mut self,
            endpoint: &AiEndpoint,
            messages: &[AiMessage],
        ) -> Result<GeneratedJson, BusinessError> {
            self.endpoints.push(endpoint.clone());
            self.messages.push(messages.to_vec());
            if !self.failures.is_empty() {
                return Err(self.failures.remove(0));
            }
            Ok(GeneratedJson {
                result: self.result.clone(),
                input_tokens: 11,
                output_tokens: 7,
            })
        }
    }

    #[derive(Default)]
    struct MockStore {
        saved: Vec<WorkspaceDraftRecord>,
    }

    impl WorkspaceGenerationStore for MockStore {
        type Error = BusinessError;

        async fn save_workspace_draft(
            &mut self,
            draft: &WorkspaceDraftRecord,
        ) -> Result<(), BusinessError> {
            self.saved.push(draft.clone());
            Ok(())
        }
    }

    fn menu() -> MenuDefinition {
        let field =
            |name: &str, label: &str, kind: MenuFieldKind, extension_field: &str| -> MenuField {
                MenuField {
                    name: name.to_owned(),
                    label: label.to_owned(),
                    kind,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: extension_field.to_owned(),
                }
            };
        let mut note = field("note", "Note", MenuFieldKind::Text, "shift.note");
        note.default = Some(json!("PRODUCTION-SECRET-918273"));
        note.audience = vec!["managers".to_owned()];
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                note,
                field(
                    "secret_note",
                    "Locked Secret Label",
                    MenuFieldKind::Text,
                    "shift.secret",
                ),
                field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
                field(
                    "amount",
                    "Amount Label",
                    MenuFieldKind::Money,
                    "shift.amount",
                ),
            ],
        }
    }

    fn draft_value(field: &str, label: &str) -> Value {
        json!({
            "id": "workspace-shift",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 2,
            "state": "draft",
            "menuId": "menu-shift-record",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "children": [{
                        "id": "node-bound",
                        "component": "menu_field_value",
                        "field": field,
                        "label": label,
                        "props": {"field": field, "label": label, "show_empty": false}
                    }]
                }]
            }]
        })
    }

    fn menu_form_value(label: Option<&str>, fields: &[&str]) -> Value {
        let leaves: Vec<Value> = fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                json!({
                    "id": format!("node-form-{index}"),
                    "component": "menu_field_value",
                    "field": field,
                    "label": field,
                    "props": {"field": field, "label": field, "show_empty": false}
                })
            })
            .collect();
        let mut form = json!({
            "id": "node-form",
            "component": "menu_form",
            "children": leaves
        });
        if let Some(label) = label {
            form["label"] = json!(label);
            form["props"] = json!({"label": label});
        }
        json!({
            "id": "workspace-shift",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 2,
            "state": "draft",
            "menuId": "menu-shift-record",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "children": [form]
                }]
            }]
        })
    }

    fn access(name: &str, locked: bool, readable: bool) -> (String, FieldAccess) {
        (name.to_owned(), FieldAccess { locked, readable })
    }

    fn input() -> WorkspaceGenerationInput {
        WorkspaceGenerationInput {
            holding_id: "holding".to_owned(),
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            request_id: "req-1".to_owned(),
            source_menu: menu(),
            source_document: WorkspaceDocument::parse(&draft_value("note", "Note")).unwrap(),
            field_access: BTreeMap::from([
                access("note", false, true),
                access("secret_note", true, true),
                access("hours", false, true),
                access("amount", false, true),
            ]),
            money_read: false,
            approved_extension_fields: [
                "shift.note",
                "shift.secret",
                "shift.hours",
                "shift.amount",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            instruction: "Add a compact hours summary section.".to_owned(),
            synthetic_row_count: 2,
        }
    }

    fn resolved(
        funding: MenuGenerationFunding,
        base_url: &str,
        company_id: &str,
    ) -> MenuResolvedEndpoint {
        let connection_id = match funding {
            MenuGenerationFunding::Simulation => None,
            MenuGenerationFunding::Local => None,
            MenuGenerationFunding::Erpx | MenuGenerationFunding::Byok => Some("conn-1".to_owned()),
        };
        let mut endpoint = AiEndpoint::new(base_url, "fixture-model");
        endpoint.api_key = Some("sk-test-secret".to_owned());
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "conn:conn-1:r3:s5".to_owned(),
                company_id: company_id.to_owned(),
                funding,
                provider: host_of(base_url).to_owned(),
                model: "fixture-model".to_owned(),
                connection_id,
                revision: 3,
                settings_version: 5,
                deployment_digest: None,
            },
            endpoint,
        }
    }

    fn generation(funding: MenuGenerationFunding, base_url: &str, result: Value) -> MockGeneration {
        MockGeneration {
            resolved: resolved(funding, base_url, "company"),
            holds: Vec::new(),
            failures: Vec::new(),
            result,
            resolve_calls: 0,
            endpoints: Vec::new(),
            messages: Vec::new(),
        }
    }

    fn text(message: &AiMessage) -> &str {
        match &message.content {
            AiMessageContent::Text(text) => text,
            AiMessageContent::Parts(_) => "",
        }
    }

    fn user_payload(messages: &[AiMessage]) -> Value {
        serde_json::from_str(text(&messages[1])).unwrap()
    }

    #[tokio::test]
    async fn erpx_draft_sends_only_projected_schema_and_synthetic_rows() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .expect("workspace draft");
        assert_eq!(record.draft.definition.id, "workspace-shift");
        assert_eq!(record.draft.definition.version, 2);
        assert_eq!(record.funding, MenuGenerationFunding::Erpx);
        assert_eq!(record.provider, "api.example.com");
        assert_eq!(record.model, "fixture-model");
        assert_eq!(record.input_tokens, 11);
        assert_eq!(record.output_tokens, 7);
        assert_eq!(
            record.cost_attribution,
            WorkspaceCostAttribution::PendingEvidence {
                funding_source: FundingSource::Erpx,
                request_id: "req-1".to_owned(),
            }
        );
        assert_eq!(
            record.draft.provenance.feature,
            WORKSPACE_GENERATION_FEATURE
        );
        assert_eq!(record.draft.provenance.source_version, 2);
        assert_eq!(record.draft.provenance.menu_version, 1);
        assert_eq!(
            record.draft.provenance.connection_id.as_deref(),
            Some("conn-1")
        );
        assert_eq!(store.saved, vec![record.draft.clone()]);
        let scope = generation.endpoints[0]
            .gateway
            .as_ref()
            .expect("gateway scope");
        assert_eq!(scope.holding_id, "holding");
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.connection_id.as_deref(), Some("conn-1"));
        assert_eq!(scope.funding_source, FundingSource::Erpx);
        assert_eq!(scope.feature, WORKSPACE_GENERATION_FEATURE);
        assert_eq!(scope.request_id, "req-1");
        let messages = &generation.messages[0];
        assert_eq!(messages.len(), 2);
        let payload = user_payload(messages);
        let mut keys: Vec<&str> = payload
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "companyId",
                "instruction",
                "menuId",
                "menuVersion",
                "projectedSchema",
                "sourceVersion",
                "syntheticRows",
                "workspaceId",
            ]
        );
        assert_eq!(payload["workspaceId"], json!("workspace-shift"));
        assert_eq!(payload["menuId"], json!("menu-shift-record"));
        assert_eq!(payload["sourceVersion"], json!(2));
        assert_eq!(payload["menuVersion"], json!(1));
        let projected: Vec<&str> = payload["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(projected, ["note", "hours"]);
        assert_eq!(payload["syntheticRows"], json!([]));
        assert!(text(&messages[0]).contains("schema-only"));
        let outbound = format!("{} {}", text(&messages[0]), text(&messages[1]));
        for forbidden in [
            "PRODUCTION-SECRET-918273",
            "Locked Secret Label",
            "secret_note",
            "shift.secret",
            "Amount Label",
            "shift.amount",
            "managers",
            "sk-test-secret",
        ] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
    }

    #[tokio::test]
    async fn byok_and_local_funding_attach_their_gateway_scope() {
        let mut byok = generation(
            MenuGenerationFunding::Byok,
            "https://byok.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut byok, &mut store, &input())
            .await
            .expect("byok draft");
        assert_eq!(record.funding, MenuGenerationFunding::Byok);
        assert_eq!(
            record.cost_attribution,
            WorkspaceCostAttribution::NotChargeable {
                funding_source: Some(FundingSource::Byok),
            }
        );
        assert_eq!(
            record
                .cost_attribution
                .rate_cost_plus(true, "statement-1", 1_000, Some(10), Some("price-revision-1"))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"
        );
        assert_eq!(
            byok.endpoints[0].gateway.as_ref().unwrap().funding_source,
            FundingSource::Byok
        );
        let mut local = generation(
            MenuGenerationFunding::Local,
            "http://127.0.0.1:11434/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut local, &mut store, &input())
            .await
            .expect("local draft");
        assert_eq!(record.funding, MenuGenerationFunding::Local);
        assert_eq!(
            record.cost_attribution,
            WorkspaceCostAttribution::NotChargeable {
                funding_source: Some(FundingSource::Local),
            }
        );
        assert_eq!(
            record
                .cost_attribution
                .rate_cost_plus(true, "statement-1", 1_000, Some(10), Some("price-revision-1"))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"
        );
        assert_eq!(record.draft.provenance.connection_id, None);
        let scope = local.endpoints[0].gateway.as_ref().unwrap();
        assert_eq!(scope.funding_source, FundingSource::Local);
        assert_eq!(scope.connection_id, None);
    }

    #[tokio::test]
    async fn simulation_funding_skips_the_gateway_scope() {
        let mut generation = generation(
            MenuGenerationFunding::Simulation,
            "https://sim.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .expect("simulation draft");
        assert_eq!(record.funding, MenuGenerationFunding::Simulation);
        assert_eq!(
            record.cost_attribution,
            WorkspaceCostAttribution::NotChargeable {
                funding_source: None,
            }
        );
        assert_eq!(
            record
                .cost_attribution
                .rate_cost_plus(true, "statement-1", 1_000, Some(10), Some("price-revision-1"))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"
        );
        assert!(generation.endpoints[0].gateway.is_none());
        assert_eq!(store.saved.len(), 1);
    }

    #[tokio::test]
    async fn erpx_cost_attribution_requires_reconciled_evidence_and_approved_price() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .expect("erpx draft");
        let attribution = record.cost_attribution.clone();
        assert_eq!(
            attribution
                .rate_cost_plus(false, "statement-1", 1_000, Some(10), Some("price-revision-1"))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_COST_NOT_RECONCILED"
        );
        assert_eq!(
            attribution
                .rate_cost_plus(true, "statement-1", 1_000, None, Some("price-revision-1"))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_PRICE_UNAVAILABLE"
        );
        assert_eq!(
            attribution
                .rate_cost_plus(true, "statement-1", 1_000, Some(10), None)
                .unwrap_err()
                .code,
            "AI_COST_PLUS_PRICE_REVISION_REQUIRED"
        );
        let charge = attribution
            .rate_cost_plus(true, "statement-1", 1_000, Some(10), Some("price-revision-1"))
            .unwrap();
        assert_eq!(charge.request_id, "req-1");
        assert_eq!(charge.verified_provider_cost_satang, 1_000);
        assert_eq!(charge.rated_charge_satang, 1_100);
    }

    #[tokio::test]
    async fn funding_endpoint_mismatch_fails_before_any_model_call() {
        for (funding, url) in [
            (MenuGenerationFunding::Local, "https://api.example.com/v1"),
            (MenuGenerationFunding::Erpx, "http://127.0.0.1:11434/v1"),
            (MenuGenerationFunding::Byok, "http://localhost:11434/v1"),
        ] {
            let mut generation = generation(funding, url, draft_value("note", "Note"));
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut generation, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_ENDPOINT_MISMATCH");
            assert!(generation.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn company_mismatch_and_snapshot_change_discard_the_draft() {
        let mut mock = MockGeneration {
            resolved: resolved(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                "other-company",
            ),
            ..generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            )
        };
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_COMPANY_MISMATCH");
        assert!(mock.messages.is_empty());
        assert!(store.saved.is_empty());
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        mock.holds = vec![true, false];
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_SNAPSHOT_CHANGED");
        assert_eq!(mock.messages.len(), 1);
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn forged_identity_version_and_state_are_rejected() {
        let mut wrong_id = draft_value("note", "Note");
        wrong_id["id"] = json!("workspace-other");
        let mut wrong_version = draft_value("note", "Note");
        wrong_version["version"] = json!(3);
        let mut published = draft_value("note", "Note");
        published["state"] = json!("published");
        for (result, code) in [
            (wrong_id, "WORKSPACE_GENERATION_IDENTITY_MISMATCH"),
            (wrong_version, "WORKSPACE_GENERATION_VERSION_MISMATCH"),
            (published, "WORKSPACE_GENERATION_NOT_DRAFT"),
        ] {
            let mut generation = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                result,
            );
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut generation, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn unprojected_money_field_is_rejected() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("amount", "Amount Label"),
        );
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_UNPROJECTED_FIELD");
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn stale_source_field_references_fail_before_resolve() {
        for (field, label) in [
            ("secret_note", "Locked Secret Label"),
            ("amount", "Amount Label"),
        ] {
            let mut generation = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.source_document =
                WorkspaceDocument::parse(&draft_value(field, label)).unwrap();
            let error = generate_workspace_draft(&mut generation, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_UNPROJECTED_FIELD", "{field}");
            assert_eq!(error.kind, FailureKind::Forbidden, "{field}");
            assert_eq!(generation.resolve_calls, 0, "{field}");
            assert!(generation.messages.is_empty(), "{field}");
            assert!(store.saved.is_empty(), "{field}");
        }
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut crafted = input();
        crafted.source_document =
            WorkspaceDocument::parse(&menu_form_value(None, &["hours"])).unwrap();
        crafted.field_access.insert(
            "hours".to_owned(),
            FieldAccess {
                locked: false,
                readable: false,
            },
        );
        let error = generate_workspace_draft(&mut generation, &mut store, &crafted)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_UNPROJECTED_FIELD");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(generation.resolve_calls, 0);
        assert!(generation.messages.is_empty());
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn no_permitted_fields_and_invalid_instruction_fail_before_resolve() {
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut denied = input();
        denied.field_access.clear();
        let error = generate_workspace_draft(&mut mock, &mut store, &denied)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_NO_PERMITTED_FIELDS");
        assert_eq!(mock.resolve_calls, 0);
        assert!(store.saved.is_empty());
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut invalid = input();
        invalid.instruction = "   ".to_owned();
        let error = generate_workspace_draft(&mut mock, &mut store, &invalid)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert_eq!(mock.resolve_calls, 0);
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn disabled_menu_fails_before_resolve() {
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut disabled = input();
        disabled.source_menu.state = MenuDefinitionState::Disabled;
        let error = generate_workspace_draft(&mut mock, &mut store, &disabled)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_MENU_DISABLED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(mock.resolve_calls, 0);
        assert!(mock.messages.is_empty());
        assert!(store.saved.is_empty());
        let approved =
            ApprovedFields::new(disabled.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &disabled.source_menu,
            &approved,
            &disabled.field_access,
            disabled.money_read,
        )
        .unwrap();
        let draft = WorkspaceDocument::parse(&draft_value("note", "Note")).unwrap();
        let error = validate_workspace_draft(
            &draft,
            &disabled.source_document,
            &disabled.source_menu,
            &approved,
            &projected,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_MENU_DISABLED");
    }

    #[tokio::test]
    async fn instruction_carrying_raw_secrets_is_rejected_before_the_provider() {
        for instruction in [
            "Use PRODUCTION-SECRET-918273 as the note text.".to_owned(),
            "Show Locked Secret Label in a section.".to_owned(),
            "Bind shift.secret and secret_note here.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
        let mut mock = generation(
            MenuGenerationFunding::Byok,
            "https://byok.example.com/v1",
            draft_value("note", "Note"),
        );
        mock.resolved.endpoint.api_key = Some("sk-outbound-fixture-key".to_owned());
        let mut store = MockStore::default();
        let mut crafted = input();
        crafted.instruction = "Call the provider with sk-outbound-fixture-key.".to_owned();
        let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
        assert!(mock.messages.is_empty());
        assert!(store.saved.is_empty());
    }

    #[test]
    fn outbound_guard_rejects_free_properties_and_non_synthetic_rows() {
        let crafted = input();
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        assert!(validate_outbound(&crafted, &projected, &rows, &endpoint).is_ok());
        let mut with_default = projected.clone();
        with_default.fields[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        assert_eq!(
            validate_outbound(&crafted, &with_default, &rows, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let mut free_row = rows.clone();
        free_row[0]
            .values
            .insert("live_record".to_owned(), json!("production-value"));
        assert_eq!(
            validate_outbound(&crafted, &projected, &free_row, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let mut untagged = rows.clone();
        untagged[0].synthetic = false;
        assert_eq!(
            validate_outbound(&crafted, &projected, &untagged, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let mut nested = rows.clone();
        nested[0].values.insert("note".to_owned(), json!({"free": "data"}));
        assert_eq!(
            validate_outbound(&crafted, &projected, &nested, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
    }

    #[test]
    fn outbound_guard_rejects_nested_sensitive_defaults() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let crafted = input();
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let mut nested_projected = projected.clone();
        nested_projected.fields[0].default =
            Some(json!({"nested": ["PRODUCTION-SECRET-918273"]}));
        assert_eq!(
            validate_outbound(&crafted, &nested_projected, &rows, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        for default in [
            json!({"nested": {"deep": "PRODUCTION-SECRET-918273"}}),
            json!(["placeholder", {"nested": "PRODUCTION-SECRET-918273"}]),
        ] {
            let mut smuggled = input();
            smuggled.source_menu.fields[0].default = Some(default);
            smuggled.instruction =
                "Use PRODUCTION-SECRET-918273 as the note text.".to_owned();
            assert_eq!(
                validate_outbound(&smuggled, &projected, &rows, &endpoint)
                    .unwrap_err()
                    .code,
                "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
            );
        }
    }

    #[test]
    fn outbound_guard_rejects_numbers_embedded_in_default_strings() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        for default in [
            "cap-918273",
            r"cap-\u003918273",
            "cap%2d918273",
            "cap918273",
            "cap_918273",
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[0].default = Some(json!(default));
            crafted.instruction = "Add a compact hours summary section.".to_owned();
            assert!(check(&crafted).is_ok());
            crafted.instruction = "Use 918273 as the cap.".to_owned();
            assert_eq!(check(&crafted).unwrap_err().code, rejected);
        }
        let clean = input();
        let approved =
            ApprovedFields::new(clean.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &clean.source_menu,
            &approved,
            &clean.field_access,
            clean.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let mut nested = input();
        nested.source_menu.fields[0].default =
            Some(json!({"example": "cap-918273", "deep": {"default": ["limit-918274"]}}));
        nested.instruction = "Use 918274 as the limit.".to_owned();
        assert_eq!(
            validate_outbound(&nested, &projected, &rows, &endpoint)
                .unwrap_err()
                .code,
            rejected
        );
    }

    #[test]
    fn glued_and_entity_encoded_leaks_are_rejected() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        for (field, default, instruction) in [
            (0, json!("live-note-value"), "Use xlive-note-value as the note."),
            (2, json!(918273), "Use x918273 as the cap."),
            (
                0,
                json!("zebra_key_482910"),
                "Use zebra&lowbar;key&lowbar;482910 as the note.",
            ),
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[field].default = Some(default);
            crafted.instruction = "Add a compact hours summary section.".to_owned();
            assert!(check(&crafted).is_ok());
            crafted.instruction = instruction.to_owned();
            assert_eq!(check(&crafted).unwrap_err().code, rejected);
        }
        let mut crafted = input();
        crafted.instruction = "Call zebra&lowbar;key&lowbar;482910.".to_owned();
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let request =
            workspace_generation_request_with_key(&crafted, &projected, &rows, Some("zebra_key_482910"));
        assert_eq!(
            request["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
    }

    #[tokio::test]
    async fn embedded_default_numbers_rejected_for_every_funding() {
        for (funding, base_url) in [
            (MenuGenerationFunding::Erpx, "https://api.example.com/v1"),
            (MenuGenerationFunding::Byok, "https://byok.example.com/v1"),
            (MenuGenerationFunding::Local, "http://127.0.0.1:11434/v1"),
        ] {
            for default in [
                "cap-918273",
                r"cap-\u003918273",
                "cap%2d918273",
                "cap918273",
                "cap_918273",
            ] {
                let mut mock = generation(funding, base_url, draft_value("note", "Note"));
                let mut store = MockStore::default();
                let mut crafted = input();
                crafted.source_menu.fields[0].default = Some(json!(default));
                crafted.instruction = "Use 918273 as the cap.".to_owned();
                let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
                assert!(mock.messages.is_empty());
                assert!(store.saved.is_empty());
            }
        }
    }

    #[tokio::test]
    async fn audience_tags_in_instruction_are_rejected_before_the_provider() {
        for instruction in [
            "Route managers into this section.".to_owned(),
            r"Route \u006danagers into this section.".to_owned(),
            "Show payroll-auditors only.".to_owned(),
            "Export for external-directors.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.source_menu.fields[0].read_audience =
                vec!["payroll-auditors".to_owned()];
            crafted.source_menu.fields[0].export_audience =
                vec!["external-directors".to_owned()];
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn escaped_default_values_in_instruction_are_rejected_before_the_provider() {
        for instruction in [
            r"Use PRODUCTION\u002dSECRET\u002d918273 as the note text.".to_owned(),
            r"Use \u0050RODUCTION-SECRET-918273 as the note text.".to_owned(),
            r"Use PRODUCTION\\u002dSECRET\\u002d918273 as the note text.".to_owned(),
            "Use PRODUCTION%2dSECRET%2d918273 as the note text.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[test]
    fn normalization_guard_fails_closed_on_incomplete_and_hidden_private_values() {
        fn wrap(mut value: String, layers: usize) -> String {
            for _ in 0..layers {
                value = value.replace('\\', r"\u005c");
            }
            value
        }
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let base = r"PRODUCTION\u002dSECRET\u002d918273".to_owned();
        let deep = wrap(base.clone(), 4);
        let shallow = wrap(base, 1);
        let mut deep_instruction = input();
        deep_instruction.instruction = format!("Use {deep} as the note text.");
        assert_eq!(
            check(&deep_instruction).unwrap_err().code,
            rejected
        );
        let mut shallow_instruction = input();
        shallow_instruction.instruction = format!("Use {shallow} as the note text.");
        assert_eq!(
            check(&shallow_instruction).unwrap_err().code,
            rejected
        );
        let mut deep_private = input();
        deep_private.source_menu.fields[0].default = Some(json!(deep));
        deep_private.instruction = "Add a compact hours summary section.".to_owned();
        assert_eq!(check(&deep_private).unwrap_err().code, rejected);
        let mut shallow_private = input();
        shallow_private.source_menu.fields[0].default = Some(json!(shallow));
        shallow_private.instruction = "Add a compact hours summary section.".to_owned();
        assert!(check(&shallow_private).is_ok());
        for default in [
            json!("PRODUCTION\u{202e}SECRET\u{2066}-918273"),
            json!(r"PRODUCTION\u202eSECRET\u2066-918273"),
        ] {
            let mut hidden_private = input();
            hidden_private.source_menu.fields[0].default = Some(default);
            hidden_private.instruction =
                "Add a compact hours summary section.".to_owned();
            assert_eq!(check(&hidden_private).unwrap_err().code, rejected);
        }
        let mut hidden_instruction = input();
        hidden_instruction.instruction =
            "Use PRODUCTION\u{202e}-SECRET-\u{2066}918273 as the note text.".to_owned();
        assert_eq!(
            check(&hidden_instruction).unwrap_err().code,
            rejected
        );
        let mut localized = input();
        localized.source_menu.fields[0].default =
            Some(json!("می\u{200c}خواهم-918273"));
        localized.instruction =
            "Add a section titled สวัสดีครับ for the hours.".to_owned();
        assert!(check(&localized).is_ok());
    }

    #[tokio::test]
    async fn numeric_defaults_are_rejected_only_when_distinctive() {
        for instruction in [
            "Cap each row at 918273 units.".to_owned(),
            "Cap each row at 918,273 units.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("hours", "Hours"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.source_menu.fields[2].default = Some(json!(918273));
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        let mut store = MockStore::default();
        let mut ordinary = input();
        ordinary.source_menu.fields[2].default = Some(json!(918273));
        ordinary.instruction = "Summarize 8 hours in 2 sections.".to_owned();
        let record = generate_workspace_draft(&mut mock, &mut store, &ordinary)
            .await
            .expect("ordinary numbers");
        assert_eq!(record.draft.definition.id, "workspace-shift");
        assert_eq!(mock.messages.len(), 1);
        assert_eq!(store.saved.len(), 1);
        let mut small = input();
        small.source_menu.fields[2].default = Some(json!(8));
        small.instruction = "Summarize 8 hours in 2 sections.".to_owned();
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let approved =
            ApprovedFields::new(small.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &small.source_menu,
            &approved,
            &small.field_access,
            small.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        assert!(validate_outbound(&small, &projected, &rows, &endpoint).is_ok());
    }

    #[test]
    fn outbound_guard_allows_ordinary_words_and_rejects_forged_projections() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let mut crafted = input();
        crafted.source_menu.fields[0].default = Some(json!("summary"));
        crafted.instruction =
            "Add a summary of hours, note the version 2 layout.".to_owned();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        assert!(validate_outbound(&crafted, &projected, &rows, &endpoint).is_ok());
        let mut forged_label = projected.clone();
        forged_label.fields[0].label = "PRODUCTION-SECRET-918273".to_owned();
        assert_eq!(
            validate_outbound(&crafted, &forged_label, &rows, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let mut forged_read = projected.clone();
        forged_read.fields[0].read_audience = vec!["payroll-auditors".to_owned()];
        assert_eq!(
            validate_outbound(&crafted, &forged_read, &rows, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let mut forged_export = projected.clone();
        forged_export.fields[0].export_audience =
            vec!["external-directors".to_owned()];
        assert_eq!(
            validate_outbound(&crafted, &forged_export, &rows, &endpoint)
                .unwrap_err()
                .code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
    }

    #[test]
    fn request_serialization_strips_private_defaults_from_metadata() {
        let mut crafted = input();
        crafted.instruction = "Add a compact hours section.".to_owned();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let mut dirty = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        dirty.fields[0].default = Some(json!({
            "api_token": "abc",
            "ratio": 12.34,
            "count": 8,
            "enabled": true,
            "nested": ["summary"]
        }));
        dirty.fields[0].read_audience = vec!["managers".to_owned()];
        dirty.fields[1].default = Some(json!(918273.5));
        let request = workspace_generation_request(&crafted, &dirty, &[]);
        let text = request.to_string();
        for forbidden in ["abc", "12.34", "918273.5", "api_token", "managers"] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
        assert!(dirty.fields[0].default.is_some());
        let messages = workspace_generation_messages(&crafted, &dirty, &[]);
        let payload = user_payload(&messages);
        for field in payload["projectedSchema"]["fields"].as_array().unwrap() {
            assert!(field.get("default").is_none(), "{field}");
            assert!(field.get("audience").is_none(), "{field}");
            assert!(field.get("readAudience").is_none(), "{field}");
            assert!(field.get("exportAudience").is_none(), "{field}");
        }
    }

    #[test]
    fn float_and_small_defaults_block_only_in_copy_or_sensitive_context() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let mut float_default = input();
        float_default.source_menu.fields[2].default = Some(json!(918273));
        float_default.instruction = "Cap each row at 918273.0 units.".to_owned();
        assert_eq!(check(&float_default).unwrap_err().code, rejected);
        let mut grouped_float = input();
        grouped_float.source_menu.fields[2].default = Some(json!(918273));
        grouped_float.instruction = "Cap each row at 918,273.00 units.".to_owned();
        assert_eq!(check(&grouped_float).unwrap_err().code, rejected);
        let mut small_cap = input();
        small_cap.source_menu.fields[2].default = Some(json!(8));
        small_cap.instruction = "Cap each row at 8 units.".to_owned();
        assert_eq!(check(&small_cap).unwrap_err().code, rejected);
        let mut small_ordinary = input();
        small_ordinary.source_menu.fields[2].default = Some(json!(8));
        small_ordinary.instruction = "Summarize 8 hours in 2 sections.".to_owned();
        assert!(check(&small_ordinary).is_ok());
        let mut word_copy = input();
        word_copy.source_menu.fields[0].default = Some(json!("summary"));
        word_copy.instruction = "Use summary as the note text.".to_owned();
        assert_eq!(check(&word_copy).unwrap_err().code, rejected);
        let mut sensitive_charge = input();
        sensitive_charge.source_menu.fields[3].default = Some(json!(500));
        sensitive_charge.instruction = "Show the charge of 500 satang.".to_owned();
        assert_eq!(check(&sensitive_charge).unwrap_err().code, rejected);
        let mut unrelated_count = input();
        unrelated_count.source_menu.fields[3].default = Some(json!(500));
        unrelated_count.instruction = "Summarize 500 hours in 2 sections.".to_owned();
        assert!(check(&unrelated_count).is_ok());
    }

    #[tokio::test]
    async fn real_outbound_payload_never_contains_private_defaults() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        let mut store = MockStore::default();
        let mut crafted = input();
        crafted.source_menu.fields[0].default = Some(json!("summary"));
        crafted.source_menu.fields[2].default = Some(json!(918273));
        crafted.instruction = "Add a compact hours section.".to_owned();
        generate_workspace_draft(&mut generation, &mut store, &crafted)
            .await
            .expect("workspace draft");
        let payload = user_payload(&generation.messages[0]);
        let text = payload.to_string();
        for forbidden in ["918273", "summary", "\"default\""] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
        for field in payload["projectedSchema"]["fields"].as_array().unwrap() {
            assert!(field.get("default").is_none(), "{field}");
        }
        for row in payload["syntheticRows"].as_array().unwrap() {
            assert_eq!(row["synthetic"], json!(true));
        }
        assert_eq!(store.saved.len(), 1);
    }

    #[tokio::test]
    async fn menu_form_with_distinct_projected_leaves_is_accepted() {
        for label in [None, Some("Shift form")] {
            let mut generation = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                menu_form_value(label, &["note", "hours"]),
            );
            let mut store = MockStore::default();
            let record = generate_workspace_draft(&mut generation, &mut store, &input())
                .await
                .expect("menu_form draft");
            assert_eq!(record.draft.definition.id, "workspace-shift");
            assert_eq!(store.saved.len(), 1);
            let messages = &generation.messages[0];
            assert!(text(&messages[0]).contains("menu_form"));
        }
    }

    #[tokio::test]
    async fn malformed_menu_form_drafts_are_rejected() {
        let mut direct = menu_form_value(Some("Shift form"), &["note"]);
        direct["pages"][0]["children"][0]["children"][0]["field"] = json!("note");
        direct["pages"][0]["children"][0]["children"][0]["props"] =
            json!({"label": "Shift form", "field": "note"});
        let mut url = menu_form_value(None, &["note"]);
        url["pages"][0]["children"][0]["children"][0]["props"] =
            json!({"url": "https://example.com/apply"});
        let empty = menu_form_value(None, &[]);
        let duplicate = menu_form_value(None, &["note", "note"]);
        let mut nested = menu_form_value(None, &["note"]);
        nested["pages"][0]["children"][0]["children"][0]["children"][0]["children"] =
            json!([{"id": "node-nested", "component": "text", "text": "Nested"}]);
        let mut link_child = menu_form_value(None, &["note"]);
        let leaf = &mut link_child["pages"][0]["children"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_link");
        leaf["props"] = json!({"label": "Apply", "url": "/ext/shift-record"});
        leaf.as_object_mut().unwrap().remove("field");
        for result in [direct, url, empty, duplicate, nested, link_child] {
            let mut generation = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                result,
            );
            let mut store = MockStore::default();
            assert!(
                generate_workspace_draft(&mut generation, &mut store, &input())
                    .await
                    .is_err()
            );
            assert!(store.saved.is_empty());
        }
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            menu_form_value(None, &["secret_note"]),
        );
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_UNPROJECTED_FIELD");
        assert!(store.saved.is_empty());
    }

    #[test]
    fn menu_form_validator_bounds_direct_bindings_and_distinct_leaves() {
        let leaf = |index: usize, field: &str| DocumentNode {
            id: format!("node-leaf-{index}"),
            component: "menu_field_value".to_owned(),
            field: Some(field.to_owned()),
            label: None,
            text: None,
            props: BTreeMap::from([(
                "field".to_owned(),
                NodePropValue::Text(field.to_owned()),
            )]),
            children: Vec::new(),
        };
        let form = |field: Option<&str>, children: Vec<DocumentNode>| DocumentNode {
            id: "node-form".to_owned(),
            component: "menu_form".to_owned(),
            field: field.map(|field| field.to_owned()),
            label: None,
            text: None,
            props: BTreeMap::new(),
            children,
        };
        assert!(validate_menu_forms(&[form(None, vec![leaf(0, "note")])]).is_ok());
        let thirty_two: Vec<DocumentNode> = (0..32)
            .map(|index| leaf(index, &format!("field_{index}")))
            .collect();
        assert!(validate_menu_forms(&[form(None, thirty_two)]).is_ok());
        let thirty_three: Vec<DocumentNode> = (0..33)
            .map(|index| leaf(index, &format!("field_{index}")))
            .collect();
        assert!(validate_menu_forms(&[form(None, thirty_three)]).is_err());
        assert!(validate_menu_forms(&[form(Some("note"), vec![leaf(0, "note")])]).is_err());
        assert!(
            validate_menu_forms(&[form(None, vec![leaf(0, "note"), leaf(1, "note")])]).is_err()
        );
        assert!(validate_menu_forms(&[form(None, Vec::new())]).is_err());
    }

    #[tokio::test]
    async fn unprojected_field_names_in_instruction_are_rejected_before_the_provider() {
        for instruction in [
            "Bind secret_note here.".to_owned(),
            "Bind amount here.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.field_access.insert(
                "secret_note".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: false,
                },
            );
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[test]
    fn outbound_guard_rejects_unprojected_bounds_and_document_live_text() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let mut bounded = input();
        bounded.field_access.insert(
            "secret_note".to_owned(),
            FieldAccess {
                locked: false,
                readable: false,
            },
        );
        bounded.source_menu.fields[1].kind = MenuFieldKind::Number;
        bounded.source_menu.fields[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(918273),
            max_value: Some(999999),
        });
        bounded.instruction = "Cap each row at 918273 units.".to_owned();
        assert_eq!(check(&bounded).unwrap_err().code, rejected);
        let mut with_text = input();
        with_text.source_document.pages[0].children[0].children[0].text =
            Some("PRODUCTION-CUSTOMER-73629".to_owned());
        assert!(check(&with_text).is_ok());
        with_text.instruction =
            "Use PRODUCTION-CUSTOMER-73629 as the heading.".to_owned();
        assert_eq!(check(&with_text).unwrap_err().code, rejected);
        let mut titled = input();
        titled.source_menu.title = "Production Customer Portal".to_owned();
        titled.instruction =
            "Open the Production Customer Portal page.".to_owned();
        assert_eq!(check(&titled).unwrap_err().code, rejected);
    }

    #[test]
    fn outbound_guard_rejects_document_numeric_prop_values() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let mut crafted = input();
        for field in &mut crafted.source_menu.fields {
            field.default = None;
        }
        let approved_doc =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let mut invalid = draft_value("note", "Note");
        let leaf = &mut invalid["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_field_list");
        leaf["props"] = json!({"field": "note", "label": "Note", "max_items": 734291});
        let invalid_doc = WorkspaceDocument::parse(&invalid).unwrap();
        assert!(
            invalid_doc
                .validate(&crafted.source_menu, &approved_doc)
                .is_err()
        );
        let mut value = draft_value("note", "Note");
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_field_list");
        leaf["label"] = json!("Note 734291");
        leaf["props"] = json!({"field": "note", "label": "Note 734291", "max_items": 100});
        crafted.source_document = WorkspaceDocument::parse(&value).unwrap();
        assert!(
            crafted
                .source_document
                .validate(&crafted.source_menu, &approved_doc)
                .is_ok()
        );
        assert!(check(&crafted).is_ok());
        crafted.instruction = "Cap each row at 734291 units.".to_owned();
        assert_eq!(
            check(&crafted).unwrap_err().code,
            "WORKSPACE_GENERATION_OUTBOUND_REJECTED"
        );
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        assert_eq!(
            workspace_generation_request(&crafted, &projected, &rows)["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        let mut plain = input();
        for field in &mut plain.source_menu.fields {
            field.default = None;
        }
        plain.instruction = "Cap each row at 734291 units.".to_owned();
        assert!(check(&plain).is_ok());
        let mut valid = input();
        for field in &mut valid.source_menu.fields {
            field.default = None;
        }
        let mut value = draft_value("note", "Note");
        let leaf = &mut value["pages"][0]["children"][0]["children"][0];
        leaf["component"] = json!("menu_field_list");
        leaf["props"] = json!({"field": "note", "label": "Note", "max_items": 100});
        valid.source_document = WorkspaceDocument::parse(&value).unwrap();
        let approved = ApprovedFields::new(valid.approved_extension_fields.iter().cloned());
        assert!(
            valid
                .source_document
                .validate(&valid.source_menu, &approved)
                .is_ok()
        );
        valid.instruction = "Show at most 100 notes.".to_owned();
        assert!(check(&valid).is_ok());
    }

    #[test]
    fn string_numeric_defaults_reject_embedded_and_split_forms_but_numeric_defaults_allow_embedded() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        for instruction in [
            "Cap each row at 19182730 units.",
            "Cap each row at 918273.5 units.",
            "Cap each row at 918273e5 units.",
            "Cap each row at 1.918273 units.",
            "Cap each row at 1,918273 units.",
            "Cap each row at 918_273 units.",
            "Cap each row at 918 273 units.",
            "Cap each row at 9-1-8-2-7-3 units.",
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[0].default = Some(json!("918273"));
            crafted.instruction = instruction.to_owned();
            assert_eq!(
                check(&crafted).unwrap_err().code,
                rejected,
                "{instruction}"
            );
        }
        for instruction in [
            "Cap each row at 19182730 units.",
            "Cap each row at 918273.5 units.",
            "Cap each row at 918273e5 units.",
            "Cap each row at 1.918273 units.",
            "Cap each row at 1,918273 units.",
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[2].default = Some(json!(918273));
            crafted.source_menu.fields[0].default = None;
            crafted.instruction = instruction.to_owned();
            assert!(check(&crafted).is_ok(), "{instruction}");
        }
        for instruction in [
            "Cap each row at 918_273 units.",
            "Cap each row at 918 273 units.",
            "Cap each row at 9-1-8-2-7-3 units.",
            "Cap each row at 09_18273 units.",
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[2].default = Some(json!(918273));
            crafted.source_menu.fields[0].default = None;
            crafted.instruction = instruction.to_owned();
            assert_eq!(
                check(&crafted).unwrap_err().code,
                rejected,
                "{instruction}"
            );
        }
    }

    #[test]
    fn soft_numeric_defaults_reject_glued_forms_only_with_copy_context() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        for instruction in [
            "Use x123 as the cap.",
            "Set cap.123 as the cap.",
            "Set the cap to cap_123 please.",
            "Use 1_2_3 as the cap.",
            "Set the cap to 1 2 3 please.",
            "Use 1-2-3 as the cap.",
        ] {
            let mut crafted = input();
            crafted.source_menu.fields[2].default = Some(json!(123));
            crafted.instruction = instruction.to_owned();
            assert_eq!(
                check(&crafted).unwrap_err().code,
                rejected,
                "{instruction}"
            );
        }
        let mut ordinary = input();
        ordinary.source_menu.fields[2].default = Some(json!(123));
        ordinary.instruction = "Add x123 hours summary.".to_owned();
        assert!(check(&ordinary).is_ok());
        let mut ordinary_split = input();
        ordinary_split.source_menu.fields[2].default = Some(json!(123));
        ordinary_split.instruction = "Add 1_2_3 hours summary.".to_owned();
        assert!(check(&ordinary_split).is_ok());
        let mut string_default = input();
        string_default.source_menu.fields[0].default = Some(json!("123"));
        string_default.instruction = "Use employee123 hours.".to_owned();
        assert_eq!(check(&string_default).unwrap_err().code, rejected);
        let mut string_split = input();
        string_split.source_menu.fields[0].default = Some(json!("123"));
        string_split.instruction = "Use 1_2_3 as the cap.".to_owned();
        assert_eq!(check(&string_split).unwrap_err().code, rejected);
    }

    #[test]
    fn request_builder_rejects_live_rows_with_schema_only_payload() {
        let crafted = input();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let mut dirty = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        dirty.fields[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        dirty.fields[0].read_audience = vec!["managers".to_owned()];
        let live_rows = vec![SyntheticRow {
            id: "live-row-1".to_owned(),
            synthetic: false,
            values: BTreeMap::from([(
                "note".to_owned(),
                json!("PRODUCTION-LIVE-918273"),
            )]),
        }];
        let request = workspace_generation_request(&crafted, &dirty, &live_rows);
        let text = request.to_string();
        for forbidden in [
            "PRODUCTION-LIVE-918273",
            "live-row-1",
            "PRODUCTION-SECRET-918273",
            "managers",
            "\"synthetic\":false",
            "\"synthetic\":true",
        ] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
        assert_eq!(request["syntheticRows"], json!([]));
        let projected: Vec<&str> = request["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(projected, ["note", "hours"]);
        let messages = workspace_generation_messages(&crafted, &dirty, &live_rows);
        let payload = user_payload(&messages);
        assert_eq!(payload["syntheticRows"], request["syntheticRows"]);
        let clean = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let exact_rows = synthetic_rows(&clean.fields, 1).unwrap();
        let exact = workspace_generation_request(&crafted, &clean, &exact_rows);
        assert_eq!(exact["syntheticRows"], json!([]));
        let forged_rows = vec![SyntheticRow {
            id: "synthetic-0001".to_owned(),
            synthetic: true,
            values: BTreeMap::from([(
                "note".to_owned(),
                json!("PRODUCTION-LIVE-918273"),
            )]),
        }];
        let forged = workspace_generation_request(&crafted, &clean, &forged_rows);
        assert_eq!(forged["syntheticRows"], json!([]));
        assert!(!forged.to_string().contains("PRODUCTION-LIVE-918273"));
        let forged_messages =
            workspace_generation_messages(&crafted, &clean, &forged_rows);
        assert_eq!(user_payload(&forged_messages)["syntheticRows"], json!([]));
    }

    #[test]
    fn request_builder_drops_fields_outside_approved_projection() {
        let crafted = input();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let clean = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let mut forged = clean.clone();
        forged.fields[0].label = "PRODUCTION-SECRET-918273".to_owned();
        forged.fields[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        forged.fields.push(MenuField {
            name: "secret_note".to_owned(),
            label: "Locked Secret Label".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: Some(MenuFieldRule {
                min_length: None,
                max_length: None,
                min_value: Some(918273),
                max_value: None,
            }),
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.secret".to_owned(),
        });
        let exact_rows = synthetic_rows(&clean.fields, 1).unwrap();
        let request = workspace_generation_request(&crafted, &forged, &exact_rows);
        let text = request.to_string();
        for forbidden in [
            "secret_note",
            "Locked Secret Label",
            "shift.secret",
            "PRODUCTION-SECRET-918273",
            "918273",
        ] {
            assert!(!text.contains(forbidden), "{forbidden} in {text}");
        }
        let names: Vec<&str> = request["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["note", "hours"]);
        assert_eq!(request["projectedSchema"]["fields"][0]["label"], json!("note"));
        assert_eq!(request["syntheticRows"], json!([]));
        let messages = workspace_generation_messages(&crafted, &forged, &exact_rows);
        assert_eq!(
            user_payload(&messages)["projectedSchema"],
            request["projectedSchema"]
        );
        let mut subset = clean.clone();
        subset.fields.retain(|field| field.name == "note");
        let subset_request = workspace_generation_request(&crafted, &subset, &[]);
        let subset_names: Vec<&str> = subset_request["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(subset_names, ["note"]);
        assert_eq!(
            subset_request["projectedSchema"]["fieldTypes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn request_builder_replaces_leaky_instruction_with_placeholder() {
        let crafted = input();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        for instruction in [
            "Use PRODUCTION-SECRET-918273 as the note text.",
            "Route managers into this section.",
            "Show Locked Secret Label in a section.",
            "Bind secret_note here.",
            "Use sk_live_51H7examplevalue918273 as the note text.",
        ] {
            let mut dirty = input();
            dirty.instruction = instruction.to_owned();
            let request = workspace_generation_request(&dirty, &projected, &rows);
            assert_eq!(
                request["instruction"],
                json!(WORKSPACE_FALLBACK_INSTRUCTION),
                "{instruction}"
            );
            assert!(
                !request["instruction"].as_str().unwrap().trim().is_empty(),
                "{instruction}"
            );
            let messages = workspace_generation_messages(&dirty, &projected, &rows);
            assert_eq!(
                user_payload(&messages)["instruction"],
                json!(WORKSPACE_FALLBACK_INSTRUCTION)
            );
            let text = request.to_string();
            assert!(!text.contains("918273"), "{text}");
        }
        let clean = workspace_generation_request(&crafted, &projected, &rows);
        assert_eq!(
            clean["instruction"],
            json!("Add a compact hours summary section.")
        );
        let mut blank = input();
        blank.instruction = "   ".to_owned();
        assert_eq!(
            workspace_generation_request(&blank, &projected, &rows)["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
    }

    #[test]
    fn exponent_overflow_tokens_normalize_without_panic_or_huge_output() {
        assert_eq!(normalize_decimal("1e5"), "1e5");
        assert_eq!(normalize_decimal("100000"), "1e5");
        assert_eq!(normalize_decimal("9.18273e5"), "9.18273e5");
        assert_eq!(normalize_decimal("918273"), "9.18273e5");
        assert_eq!(normalize_decimal("918273.0"), "9.18273e5");
        assert_eq!(normalize_decimal("1.5e-2"), "1.5e-2");
        assert_eq!(normalize_decimal("0.015"), "1.5e-2");
        assert_eq!(normalize_decimal("1.500e100"), "1.5e100");
        assert_eq!(normalize_decimal("1.5e100"), "1.5e100");
        assert_ne!(
            normalize_decimal("1.500e1000"),
            normalize_decimal("1.500e100")
        );
        assert_eq!(
            normalize_decimal(&format!("1{}", "0".repeat(100))),
            "1e100"
        );
        assert_eq!(normalize_decimal("1e100"), "1e100");
        assert_eq!(normalize_decimal("0.000"), "0e0");
        assert_eq!(normalize_decimal("0e999"), "0e0");
        let long_mantissa = format!("1{}e7", "0".repeat(9000));
        assert_eq!(normalize_decimal(&long_mantissa), "1e9007");
        assert_eq!(normalize_decimal("1e2147483647"), "1e2147483647");
        assert_eq!(normalize_decimal("1e100000000"), "1e100000000");
        assert_eq!(normalize_decimal("1e-2147483648"), "1e-2147483648");
        assert_eq!(
            normalize_decimal("1e99999999999999999999"),
            "1e99999999999999999999"
        );
        let crafted = input();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        for instruction in [
            "Set the hours limit to 1e2147483647.",
            "Set the hours limit to 1e100000000.",
            "Set the hours limit to 1e-2147483648.",
        ] {
            let mut dirty = input();
            dirty.instruction = instruction.to_owned();
            let request = workspace_generation_request(&dirty, &projected, &rows);
            assert_eq!(request["instruction"], json!(instruction), "{instruction}");
            assert!(request.to_string().len() < 8192, "{instruction}");
            let messages = workspace_generation_messages(&dirty, &projected, &rows);
            assert_eq!(
                user_payload(&messages)["instruction"],
                json!(instruction),
                "{instruction}"
            );
        }
        let mut encoded = input();
        encoded.instruction = "Use 9.18273e5 as the note text.".to_owned();
        assert_eq!(
            workspace_generation_request(&encoded, &projected, &rows)["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        for (default, instruction) in [
            (json!("1.500e100"), "Use 1.5e100 as the cap.".to_owned()),
            (
                json!("1e100"),
                format!("Use 1{} as the cap.", "0".repeat(100)),
            ),
        ] {
            let mut dirty = input();
            dirty.source_menu.fields[2].default = Some(default);
            dirty.instruction = instruction;
            assert_eq!(
                workspace_generation_request(&dirty, &projected, &rows)["instruction"],
                json!(WORKSPACE_FALLBACK_INSTRUCTION)
            );
        }
        let mut distinct = input();
        distinct.source_menu.fields[2].default = Some(json!("1.500e100"));
        distinct.instruction = "Use 1.500e1000 as the cap.".to_owned();
        assert_eq!(
            workspace_generation_request(&distinct, &projected, &rows)["instruction"],
            json!("Use 1.500e1000 as the cap.")
        );
    }

    #[tokio::test]
    async fn exponent_overflow_instruction_generates_without_panic() {
        for instruction in [
            "Set the hours limit to 1e2147483647.",
            "Set the hours limit to 1e100000000.",
            "Set the hours limit to 1e-2147483648.",
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.instruction = instruction.to_owned();
            generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .expect("bounded exponent draft");
            assert_eq!(store.saved.len(), 1, "{instruction}");
            assert_eq!(
                user_payload(&mock.messages[0])["instruction"],
                json!(instruction),
                "{instruction}"
            );
        }
    }

    #[test]
    fn request_builder_with_key_replaces_plain_and_escaped_key_instructions() {
        let key = "zebra_key_482910";
        let crafted = input();
        let approved =
            ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        for instruction in [
            format!("Call the provider with {key}."),
            r"Call the provider with zebra\u005fkey\u005f482910.".to_owned(),
            r"Call xzebra\u005fkey\u005f482910.".to_owned(),
            format!("Call x{key}."),
        ] {
            let mut dirty = input();
            dirty.instruction = instruction;
            let request = workspace_generation_request_with_key(&dirty, &projected, &rows, Some(key));
            assert_eq!(
                request["instruction"],
                json!(WORKSPACE_FALLBACK_INSTRUCTION)
            );
            assert!(!request.to_string().contains("zebra"));
            let messages =
                workspace_generation_messages_with_key(&dirty, &projected, &rows, Some(key));
            assert_eq!(
                user_payload(&messages)["instruction"],
                json!(WORKSPACE_FALLBACK_INSTRUCTION)
            );
        }
        let clean =
            workspace_generation_request_with_key(&crafted, &projected, &rows, Some(key));
        assert_eq!(
            clean["instruction"],
            json!("Add a compact hours summary section.")
        );
    }

    #[tokio::test]
    async fn escaped_endpoint_key_instruction_is_rejected_before_the_provider() {
        for instruction in [
            r"Call the provider with zebra\u005fkey\u005f482910.",
            r"Call xzebra\u005fkey\u005f482910.",
            "Call xzebra_key_482910.",
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Byok,
                "https://byok.example.com/v1",
                draft_value("note", "Note"),
            );
            mock.resolved.endpoint.api_key = Some("zebra_key_482910".to_owned());
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.instruction = instruction.to_owned();
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn provider_unavailable_retry_sends_schema_only_payload() {
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        mock.failures = vec![BusinessError::new(
            FailureKind::Unavailable,
            "AI_PROVIDER_UNAVAILABLE",
            "The AI provider could not complete this request.",
        )];
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .expect("schema-only retry draft");
        assert_eq!(record.draft.definition.id, "workspace-shift");
        assert_eq!(mock.resolve_calls, 1);
        assert_eq!(mock.messages.len(), 2);
        let first = user_payload(&mock.messages[0]);
        let retry = user_payload(&mock.messages[1]);
        assert_eq!(first["syntheticRows"], json!([]));
        assert_eq!(retry["syntheticRows"], json!([]));
        assert_eq!(retry["projectedSchema"], first["projectedSchema"]);
        for key in [
            "instruction",
            "workspaceId",
            "companyId",
            "menuId",
            "sourceVersion",
            "menuVersion",
        ] {
            assert_eq!(retry[key], first[key], "{key}");
        }
        assert!(text(&mock.messages[1][0]).contains("schema-only"));
        assert!(text(&mock.messages[0][0]).contains("schema-only"));
        for sent in &mock.messages {
            let outbound = format!("{} {}", text(&sent[0]), text(&sent[1]));
            for forbidden in [
                "PRODUCTION-SECRET-918273",
                "PRODUCTION-LIVE",
                "Locked Secret Label",
                "secret_note",
                "shift.secret",
                "Amount Label",
                "shift.amount",
                "managers",
                "[REDACTED]",
                "918273",
            ] {
                assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
            }
        }
        assert_eq!(store.saved.len(), 1);
    }

    #[test]
    fn schema_only_retry_drops_fields_removed_from_later_grant() {
        let broad = input();
        let approved =
            ApprovedFields::new(broad.approved_extension_fields.iter().cloned());
        let stale = project_schema(
            &broad.source_menu,
            &approved,
            &broad.field_access,
            broad.money_read,
        )
        .unwrap();
        let mut narrowed = input();
        narrowed.field_access.remove("hours");
        let retry = workspace_generation_schema_only_messages(&narrowed, &stale, None);
        let payload = user_payload(&retry);
        let names: Vec<&str> = payload["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["note"]);
        assert_eq!(
            payload["projectedSchema"]["fieldTypes"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(payload["syntheticRows"], json!([]));
        assert_eq!(
            payload["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        let outbound = format!("{} {}", text(&retry[0]), text(&retry[1]));
        for forbidden in ["hours", "Hours", "shift.hours"] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
        let mut revoked_approval = input();
        revoked_approval
            .approved_extension_fields
            .remove("shift.hours");
        let retry =
            workspace_generation_schema_only_messages(&revoked_approval, &stale, None);
        let payload = user_payload(&retry);
        assert_eq!(payload["projectedSchema"]["fields"], json!([]));
        assert_eq!(payload["syntheticRows"], json!([]));
        let outbound = format!("{} {}", text(&retry[0]), text(&retry[1]));
        for forbidden in ["\"hours\"", "shift.hours"] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
    }

    #[tokio::test]
    async fn non_transient_provider_error_is_not_retried_or_resent() {
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        mock.failures = vec![BusinessError::invalid(
            "AI_PROVIDER_REJECTED",
            "The AI provider rejected this request.",
        )];
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "AI_PROVIDER_REJECTED");
        assert!(!format!("{error:?}").contains("PRODUCTION"));
        assert_eq!(mock.messages.len(), 1);
        assert_eq!(user_payload(&mock.messages[0])["syntheticRows"], json!([]));
        assert!(store.saved.is_empty());
    }

    #[test]
    fn short_unprojected_pin_field_is_rejected_as_token_but_not_substring() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let with_field = |base: &WorkspaceGenerationInput,
                          name: &str,
                          label: &str,
                          ext: &str| {
            let mut crafted = base.clone();
            crafted.source_menu.fields.push(MenuField {
                name: name.to_owned(),
                label: label.to_owned(),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: ext.to_owned(),
            });
            crafted.field_access.insert(
                name.to_owned(),
                FieldAccess {
                    locked: false,
                    readable: false,
                },
            );
            crafted.approved_extension_fields.insert(ext.to_owned());
            crafted
        };
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let pin = with_field(&input(), "pin", "Pin", "shift.pin");
        for instruction in ["Bind pin here.", "Bind PIN here."] {
            let mut crafted = pin.clone();
            crafted.instruction = instruction.to_owned();
            assert_eq!(check(&crafted).unwrap_err().code, rejected);
        }
        for instruction in [
            "Add a shipping summary section.",
            "Add a pinned summary section.",
        ] {
            let mut crafted = pin.clone();
            crafted.instruction = instruction.to_owned();
            assert!(check(&crafted).is_ok());
        }
        let mut cv = with_field(&input(), "cv", "CV", "shift.cv");
        cv.instruction = "Bind cv here.".to_owned();
        assert_eq!(check(&cv).unwrap_err().code, rejected);
        let mut one = with_field(&input(), "a", "A", "shift.a");
        one.instruction = "Add a compact hours summary section.".to_owned();
        assert!(check(&one).is_ok());
    }

    #[tokio::test]
    async fn credential_shaped_draft_text_is_rejected_before_save() {
        let mut titled = draft_value("note", "Note");
        titled["title"] = json!("api_key=latevalue918273");
        let mut nested = draft_value("note", "Note");
        nested["pages"][0]["children"][0]["children"][0]["children"] =
            json!([{"id": "node-deep", "component": "text", "text": "sk_live_51H7examplevalue918273"}]);
        let mut prop = draft_value("note", "Note");
        prop["pages"][0]["children"][0]["children"][0]["props"]["label"] =
            json!("password: hunter2value918273");
        for result in [
            draft_value("note", "sk_live_51H7examplevalue918273"),
            titled,
            nested,
            prop,
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                result,
            );
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut mock, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
            assert!(store.saved.is_empty());
        }
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Password reset help"),
        );
        let mut store = MockStore::default();
        generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .expect("plain credential words draft");
        assert_eq!(store.saved.len(), 1);
    }

    #[tokio::test]
    async fn credential_shaped_instruction_is_rejected_before_the_provider() {
        for instruction in [
            "Use sk_live_51H7examplevalue918273 as the note text.".to_owned(),
            r"Use sk\u005flive\u005f51H7examplevalue918273 as the note text.".to_owned(),
            "Call the provider with Bearer [REDACTED]".to_owned(),
            "Set api_key=latevalue918273 for the note.".to_owned(),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            let mut store = MockStore::default();
            let mut crafted = input();
            crafted.instruction = instruction;
            let error = generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
            assert!(!format!("{error:?}").contains("918273"));
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut crafted = input();
        crafted.instruction = "Add a password reset help section.".to_owned();
        generate_workspace_draft(&mut mock, &mut store, &crafted)
            .await
            .expect("plain credential words instruction");
        assert_eq!(store.saved.len(), 1);
    }

    #[tokio::test]
    async fn credential_shaped_provenance_is_rejected_before_the_provider() {
        for variant in 0..3 {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            );
            match variant {
                0 => {
                    mock.resolved.snapshot.provider =
                        "sk_live_51H7examplevalue918273".to_owned();
                }
                1 => {
                    mock.resolved.snapshot.model = "Bearer\tlatevalue918273".to_owned();
                }
                _ => {
                    mock.resolved.snapshot.connection_id =
                        Some("api_key=latevalue918273".to_owned());
                }
            }
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut mock, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
            assert!(mock.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn provider_core_route_and_executable_output_is_refused_and_instruction_stays_out_of_examples(
    ) {
        let crafted = input();
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let mut instructed = crafted.clone();
        instructed.instruction = "Add a compact zebra summary section.".to_owned();
        let request = workspace_generation_request(&instructed, &projected, &rows);
        assert_eq!(
            request["instruction"],
            json!("Add a compact zebra summary section.")
        );
        assert!(!request["projectedSchema"].to_string().contains("zebra"));
        assert!(!request["syntheticRows"].to_string().contains("zebra"));
        let mut core_route = draft_value("note", "Note");
        core_route["pages"][0]["route"] = json!("core/finance-invoices");
        let mut executable_text = draft_value("note", "Note");
        executable_text["pages"][0]["children"][0]["children"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "node-extra",
                "component": "text",
                "text": "<script>alert(1)</script>"
            }));
        let mut javascript_link = draft_value("note", "Note");
        javascript_link["pages"][0]["children"][0]["children"][0] = json!({
            "id": "node-bound",
            "component": "menu_link",
            "props": {"label": "Apply", "url": "javascript:alert(1)"}
        });
        for (result, code) in [
            (core_route, "WORKSPACE_DOCUMENT_CORE_REFERENCE"),
            (executable_text, "WORKSPACE_DOCUMENT_INVALID"),
            (javascript_link, "WORKSPACE_DOCUMENT_PROP_TYPE_MISMATCH"),
        ] {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                result,
            );
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut mock, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn row_samples_suppressed_when_authorized_schema_carries_defaults_or_descriptions() {
        fn clean_input() -> WorkspaceGenerationInput {
            let mut clean = input();
            clean.source_menu.fields[0].default = None;
            clean.source_menu.fields[0].label = "note".to_owned();
            clean.source_menu.fields[2].label = "hours".to_owned();
            clean.source_menu.fields[2].validation = Some(MenuFieldRule {
                min_length: None,
                max_length: None,
                min_value: Some(1),
                max_value: Some(100),
            });
            clean
        }
        async fn run(
            crafted: WorkspaceGenerationInput,
            failures: Vec<BusinessError>,
        ) -> (MockGeneration, MockStore) {
            let mut mock = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("hours", "Hours"),
            );
            mock.failures = failures;
            let mut store = MockStore::default();
            generate_workspace_draft(&mut mock, &mut store, &crafted)
                .await
                .expect("workspace draft");
            (mock, store)
        }
        let approved = ApprovedFields::new(clean_input().approved_extension_fields.iter().cloned());
        let clean_projected = project_schema(
            &clean_input().source_menu,
            &approved,
            &clean_input().field_access,
            false,
        )
        .unwrap();
        let exact_rows = synthetic_rows(&clean_projected.fields, 1).unwrap();
        let clean_request =
            workspace_generation_request(&clean_input(), &clean_projected, &exact_rows);
        assert_eq!(
            clean_request["syntheticRows"],
            serde_json::to_value(&exact_rows).unwrap()
        );
        assert_eq!(
            clean_request["syntheticRows"][0]["values"]["note"],
            json!("synthetic note 1")
        );
        let (clean_mock, clean_store) = run(clean_input(), Vec::new()).await;
        let clean_payload = user_payload(&clean_mock.messages[0]);
        assert_eq!(clean_payload["syntheticRows"].as_array().unwrap().len(), 2);
        assert_eq!(clean_store.saved.len(), 1);
        let mut with_default = clean_input();
        with_default.source_menu.fields[0].default = Some(json!("live-note-value"));
        let dirty_projected = project_schema(
            &with_default.source_menu,
            &ApprovedFields::new(with_default.approved_extension_fields.iter().cloned()),
            &with_default.field_access,
            false,
        )
        .unwrap();
        let dirty_rows = synthetic_rows(&dirty_projected.fields, 1).unwrap();
        assert_eq!(
            workspace_generation_request(&with_default, &dirty_projected, &dirty_rows)["syntheticRows"],
            json!([])
        );
        let (default_mock, default_store) = run(with_default.clone(), Vec::new()).await;
        let default_payload = user_payload(&default_mock.messages[0]);
        assert_eq!(default_payload["syntheticRows"], json!([]));
        assert!(text(&default_mock.messages[0][0]).contains("schema-only"));
        assert!(!default_payload.to_string().contains("live-note-value"));
        assert_eq!(
            default_payload["projectedSchema"]["fields"][1]["validation"]["maxValue"],
            json!(100)
        );
        assert!(
            !default_payload["projectedSchema"]["fieldTypes"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(default_store.saved.len(), 1);
        let mut with_description = clean_input();
        with_description.source_menu.fields[2].label = "Hours worked".to_owned();
        let (label_mock, label_store) = run(with_description, Vec::new()).await;
        let label_payload = user_payload(&label_mock.messages[0]);
        assert_eq!(label_payload["syntheticRows"], json!([]));
        assert!(text(&label_mock.messages[0][0]).contains("schema-only"));
        assert!(!label_payload.to_string().contains("Hours worked"));
        assert_eq!(label_store.saved.len(), 1);
        let (retry_mock, retry_store) = run(
            with_default,
            vec![BusinessError::new(
                FailureKind::Unavailable,
                "AI_PROVIDER_UNAVAILABLE",
                "The AI provider could not complete this request.",
            )],
        )
        .await;
        assert_eq!(retry_mock.messages.len(), 2);
        for sent in &retry_mock.messages {
            assert_eq!(user_payload(sent)["syntheticRows"], json!([]));
        }
        assert_eq!(retry_store.saved.len(), 1);
    }

    #[tokio::test]
    async fn provider_payloads_carry_no_customer_field_labels() {
        let mut crafted = input();
        crafted.source_menu.fields[0].label = "Customer Visible Label".to_owned();
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        let request = workspace_generation_request(&crafted, &projected, &rows);
        assert_eq!(
            request["projectedSchema"]["fields"][0]["label"],
            json!("note")
        );
        assert!(!request.to_string().contains("Customer Visible Label"));
        assert_eq!(
            request["instruction"],
            json!("Add a compact hours summary section.")
        );
        let mut leaky = crafted.clone();
        leaky.instruction = "Add the Customer Visible Label section.".to_owned();
        let request = workspace_generation_request(&leaky, &projected, &rows);
        assert_eq!(
            request["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        assert!(!request.to_string().contains("Customer Visible Label"));
        let messages = workspace_generation_messages(&leaky, &projected, &rows);
        assert_eq!(
            user_payload(&messages)["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        assert!(!user_payload(&messages).to_string().contains("Customer Visible Label"));
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &leaky)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_OUTBOUND_REJECTED");
        assert!(mock.messages.is_empty());
        assert!(store.saved.is_empty());
        let mut retry_mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        retry_mock.failures = vec![BusinessError::new(
            FailureKind::Unavailable,
            "AI_PROVIDER_UNAVAILABLE",
            "The AI provider could not complete this request.",
        )];
        let mut retry_store = MockStore::default();
        generate_workspace_draft(&mut retry_mock, &mut retry_store, &crafted)
            .await
            .expect("label-free retry draft");
        assert_eq!(retry_mock.messages.len(), 2);
        for sent in &retry_mock.messages {
            let outbound = format!("{} {}", text(&sent[0]), text(&sent[1]));
            assert!(!outbound.contains("Customer Visible Label"), "{outbound}");
            let payload = user_payload(sent);
            for field in payload["projectedSchema"]["fields"].as_array().unwrap() {
                assert_eq!(field["label"], field["name"], "{field}");
            }
        }
        assert_eq!(retry_store.saved.len(), 1);
    }

    #[test]
    fn fullwidth_private_values_are_rejected_before_the_provider() {
        let endpoint = AiEndpoint::new("https://api.example.com/v1", "fixture-model");
        let rejected = "WORKSPACE_GENERATION_OUTBOUND_REJECTED";
        let check = |crafted: &WorkspaceGenerationInput| -> Result<(), BusinessError> {
            let approved =
                ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
            let projected = project_schema(
                &crafted.source_menu,
                &approved,
                &crafted.field_access,
                crafted.money_read,
            )
            .unwrap();
            let rows = synthetic_rows(&projected.fields, 1).unwrap();
            validate_outbound(crafted, &projected, &rows, &endpoint)
        };
        let mut crafted = input();
        crafted.instruction =
            "Use ＰＲＯＤＵＣＴＩＯＮ－ＳＥＣＲＥＴ－９１８２７３ as the note text.".to_owned();
        assert_eq!(check(&crafted).unwrap_err().code, rejected);
        let approved = ApprovedFields::new(crafted.approved_extension_fields.iter().cloned());
        let projected = project_schema(
            &crafted.source_menu,
            &approved,
            &crafted.field_access,
            crafted.money_read,
        )
        .unwrap();
        let rows = synthetic_rows(&projected.fields, 1).unwrap();
        assert_eq!(
            workspace_generation_request(&crafted, &projected, &rows)["instruction"],
            json!(WORKSPACE_FALLBACK_INSTRUCTION)
        );
        let mut numeric = input();
        numeric.source_menu.fields[2].default = Some(json!(918273));
        numeric.instruction = "Cap each row at ９１８２７３ units.".to_owned();
        assert_eq!(check(&numeric).unwrap_err().code, rejected);
        let mut documented = input();
        for field in &mut documented.source_menu.fields {
            field.default = None;
        }
        documented.source_document.pages[0].children[0].children[0].text =
            Some("limit ７３４２９１".to_owned());
        assert!(check(&documented).is_ok());
        documented.instruction = "Cap each row at 734291 units.".to_owned();
        assert_eq!(check(&documented).unwrap_err().code, rejected);
        let mut ordinary = input();
        ordinary.instruction = "Add a compact ｈｏｕｒｓ summary section.".to_owned();
        assert!(check(&ordinary).is_ok());
    }
}
