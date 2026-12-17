//! Native POS initial physical stock inputs and views for the retained
//! `GET|POST /api/v1/holdings/{holdingSlug}/pos/initial-physical-stock/{...path}`
//! route (`modules/pos/ui/.../initial-physical-stock/[[...path]]/route.ts`).
//!
//! The route admits exactly: the workspace read (bare path with an exact
//! warehouse/product/count-date selection query, or one Count id segment),
//! the record Flow read (`{id}/flow`, no query), the create command (bare
//! path), the Flow assignment (`{id}/flow`) and the five Count transitions
//! (`submit|approve|post|reject|cancel`). The input structs, strict key
//! rejection, trims, defaults and result shapes below mirror the retained
//! Zod schemas (`posInitialPhysicalStockCountSchema`,
//! `posInitialPhysicalStockCountActionSchema`,
//! `initialPhysicalStockCountSelectionSchema`,
//! `posInitialPhysicalStockCountFlowSchema`, themselves strict aliases of
//! the generic Inventory Count schemas) and the `PosInitialPhysicalStock-
//! CountView`/`Record` wire types exactly. Session resolution, current
//! authority, purchase admission, the selection source reads, context-key
//! derivation, the native Count create/transition commands and the Flow
//! reads/writes stay with the composition backend behind the HTTP trait;
//! this module performs no I/O and writes nothing.

use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};

/// Retained command marker in the create receipt (`_posInitialPhysicalStockCount`).
pub const MARKER: &str = "_posInitialPhysicalStockCount";
/// Retained proof kind carried by the receipt marker and the source row.
pub const PROOF_KIND: &str = "pos-initial-physical-stock-count";
/// Retained record `sourceKind` in the workspace view.
pub const SOURCE_KIND: &str = "pos-initial-physical-stock-count";
/// Purchased capabilities the command unit admits (TS `posInitialPhysicalStockCapabilities`).
pub const CAPABILITIES: [&str; 3] = ["pos.sales", "inventory.stock-core", "finance.pos-posting"];
/// Maximum lot allocations on the single counted line.
pub const MAX_ALLOCATIONS: usize = 500;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// TS route `missing()`: every unmapped path shape is this exact 404.
pub(crate) fn route_missing() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::NotFound,
        "NOT_FOUND",
        "Pos initial physical stock route not found.",
    )
}

pub(crate) fn selection_query_failed() -> BusinessError {
    invalid("Use one exact warehouse, product and count date selection.")
}

pub(crate) fn flow_query_failed() -> BusinessError {
    invalid("The record Flow does not accept a selection query.")
}

/// TS zod string length counts UTF-16 code units, not UTF-8 bytes.
fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// JavaScript `String.prototype.trim()` parity for Zod `.trim()` fields.
fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

/// Calendar-valid ISO date used by the retained Count schemas (`z.iso.date()`).
pub(crate) fn valid_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if date.chars().count() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year: u32 = date[0..4].parse().unwrap_or(0);
    let month: u32 = date[5..7].parse().unwrap_or(0);
    let day: u32 = date[8..10].parse().unwrap_or(0);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day >= 1 && day <= days
}

fn expected_string(value: &Value) -> BusinessError {
    match value {
        Value::Null => invalid("Invalid input: expected string, received null"),
        Value::Bool(_) => invalid("Invalid input: expected string, received boolean"),
        Value::Number(_) => invalid("Invalid input: expected string, received number"),
        Value::Array(_) => invalid("Invalid input: expected string, received array"),
        Value::Object(_) => invalid("Invalid input: expected string, received object"),
        Value::String(_) => unreachable!("string reads through field helpers"),
    }
}

fn as_object(value: &Value) -> Result<&Map<String, Value>, BusinessError> {
    value.as_object().ok_or_else(|| match value {
        Value::Null => invalid("Invalid input: expected object, received null"),
        Value::Bool(_) => invalid("Invalid input: expected object, received boolean"),
        Value::Number(_) => invalid("Invalid input: expected object, received number"),
        Value::String(_) => invalid("Invalid input: expected object, received string"),
        Value::Array(_) => invalid("Invalid input: expected object, received array"),
        Value::Object(_) => unreachable!("object handled above"),
    })
}

fn strict(obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if obj.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid("Invalid input: unrecognized key"));
    }
    Ok(())
}

fn field<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a Value, BusinessError> {
    obj.get(key)
        .ok_or_else(|| invalid("Invalid input: expected string, received undefined"))
}

/// Required raw string with a UTF-16 length window (no trim).
fn raw_string(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
) -> Result<String, BusinessError> {
    let value = field(obj, key)?;
    let text = value.as_str().ok_or_else(|| expected_string(value))?;
    if js_len(text) < min || js_len(text) > max {
        return Err(invalid(if min == 1 {
            "Invalid input: string must contain at least 1 character(s)"
        } else {
            "Invalid input: string length out of range"
        }));
    }
    Ok(text.to_owned())
}

/// Required trimmed string with a UTF-16 length window on the trimmed text.
fn trimmed_string(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let value = field(obj, key)?;
    let text = value.as_str().ok_or_else(|| expected_string(value))?;
    let trimmed = js_trim(text);
    if js_len(trimmed) < min || js_len(trimmed) > max {
        return Err(invalid(message));
    }
    Ok(trimmed.to_owned())
}

/// Optional raw string: absent yields `None`; present values are
/// length-checked without trimming.
fn optional_raw(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<Option<String>, BusinessError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| expected_string(value))?;
            if js_len(text) < min || js_len(text) > max {
                return Err(invalid(message));
            }
            Ok(Some(text.to_owned()))
        }
    }
}

/// Optional trimmed string: absent yields `None`; present values are
/// trimmed and window-checked.
fn optional_trimmed(
    obj: &Map<String, Value>,
    key: &str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<Option<String>, BusinessError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| expected_string(value))?;
            let trimmed = js_trim(text);
            if js_len(trimmed) < min || js_len(trimmed) > max {
                return Err(invalid(message));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

fn valid_context_key(text: &str) -> bool {
    text.chars().count() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `^\d{1,12}(\.\d{1,max_frac})?$` retained Count decimal wire shape.
fn valid_decimal(text: &str, max_frac: usize) -> bool {
    let (whole, frac) = match text.split_once('.') {
        Some((whole, frac)) => (whole, Some(frac)),
        None => (text, None),
    };
    (1..=12).contains(&whole.chars().count())
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && frac.is_none_or(|frac| {
            !frac.is_empty()
                && frac.chars().count() <= max_frac
                && frac.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn positive_int(value: &Value, message: &'static str) -> Result<i64, BusinessError> {
    value
        .as_i64()
        .filter(|number| *number > 0)
        .ok_or_else(|| invalid(message))
}

/// The five retained Count transitions (TS route `actions` whitelist).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Submit,
    Approve,
    Post,
    Reject,
    Cancel,
}

impl Action {
    /// TS `isAction(path[1])`: exact lowercase segment match only.
    pub fn parse_segment(segment: &str) -> Option<Self> {
        Some(match segment {
            "submit" => Self::Submit,
            "approve" => Self::Approve,
            "post" => Self::Post,
            "reject" => Self::Reject,
            "cancel" => Self::Cancel,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Submit => "submit",
            Self::Approve => "approve",
            Self::Post => "post",
            Self::Reject => "reject",
            Self::Cancel => "cancel",
        }
    }

    /// Retained Count status after this transition (native command receipt).
    pub fn status_after(self) -> &'static str {
        match self {
            Self::Submit => "submitted",
            Self::Approve => "approved",
            Self::Post => "posted",
            Self::Reject => "rejected",
            Self::Cancel => "cancelled",
        }
    }
}

/// `initialPhysicalStockCountSelectionSchema` after strict parsing: at most
/// one selection axis is populated by the route (a Count id from the path,
/// or the warehouse/product/count-date triple from the query).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Selection {
    pub count_id: Option<String>,
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

fn selection_value(pairs: &[(String, String)], key: &str) -> Result<Option<String>, BusinessError> {
    match pairs.iter().find(|(name, _)| name == key) {
        None => Ok(None),
        Some((_, value)) => {
            if value.is_empty() {
                return Err(invalid(
                    "Invalid input: string must contain at least 1 character(s)",
                ));
            }
            Ok(Some(value.clone()))
        }
    }
}

/// Strict selection-schema parse over already shape-checked query pairs.
fn parse_selection(pairs: &[(String, String)]) -> Result<Selection, BusinessError> {
    if pairs.iter().any(|(key, _)| {
        !matches!(
            key.as_str(),
            "countId" | "warehouseId" | "productId" | "countDate"
        )
    }) {
        return Err(invalid("Invalid input: unrecognized key"));
    }
    let count_date = selection_value(pairs, "countDate")?;
    if count_date.as_deref().is_some_and(|date| !valid_date(date)) {
        return Err(invalid("Invalid input: must be a valid ISO date"));
    }
    Ok(Selection {
        count_id: selection_value(pairs, "countId")?,
        warehouse_id: selection_value(pairs, "warehouseId")?,
        product_id: selection_value(pairs, "productId")?,
        count_date,
    })
}

/// Form-style query decoding mirroring `URLSearchParams`: `+` is a space and
/// `%XX` hex bytes decode; malformed escapes stay literal.
fn decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        decoded.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// Ordered query pairs including duplicates (the route rejects duplicates).
pub(crate) fn parse_query(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .map(|part| match part.split_once('=') {
            Some((key, value)) => (decode_component(key), decode_component(value)),
            None => (decode_component(part), String::new()),
        })
        .collect()
}

/// One classified GET dispatch (TS `GET` branch order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GetRoute {
    /// Bare path or `{id}`: the workspace read for this selection.
    Workspace(Selection),
    /// `{id}/flow`: the workflow Flow read for this Count.
    Flow(String),
}

/// Classify a GET path/query exactly like the retained route: `masters`
/// segments and any other multi-segment shape are the route 404, `{id}/flow`
/// rejects any query, `{id}` rejects any query, and the bare path admits
/// only single `warehouseId|productId|countDate` query keys.
pub fn classify_get(path: &[String], query: Option<&str>) -> Result<GetRoute, BusinessError> {
    if path.first().is_some_and(|segment| segment == "masters") {
        return Err(route_missing());
    }
    if path.len() == 2 && path[1] == "flow" {
        if query.is_some() {
            return Err(flow_query_failed());
        }
        return Ok(GetRoute::Flow(path[0].clone()));
    }
    if path.len() > 1 {
        return Err(route_missing());
    }
    if path.len() == 1 {
        if query.is_some() {
            return Err(selection_query_failed());
        }
        return Ok(GetRoute::Workspace(Selection {
            count_id: Some(path[0].clone()),
            warehouse_id: None,
            product_id: None,
            count_date: None,
        }));
    }
    let pairs = parse_query(query.unwrap_or_default());
    let allowed = ["warehouseId", "productId", "countDate"];
    if pairs.iter().any(|(key, _)| {
        !allowed.contains(&key.as_str())
            || pairs.iter().filter(|(seen, _)| seen == key).count() != 1
    }) {
        return Err(selection_query_failed());
    }
    Ok(GetRoute::Workspace(parse_selection(&pairs)?))
}

/// One classified POST dispatch (TS `POST` branch order).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PostRoute {
    /// Bare path: seed and create the draft Count.
    Create,
    /// `{id}/flow`: assign the workflow primary for this Count.
    AssignFlow(String),
    /// `{id}/{action}`: transition this Count.
    Transition(String, Action),
}

/// Classify a POST path exactly like the retained route: any `masters`
/// first segment, a lone segment, or any shape past `{id}/{flow|action}`
/// is the route 404.
pub fn classify_post(path: &[String]) -> Result<PostRoute, BusinessError> {
    if path.is_empty() {
        return Ok(PostRoute::Create);
    }
    if path.len() == 2 && path[0] != "masters" {
        if path[1] == "flow" {
            return Ok(PostRoute::AssignFlow(path[0].clone()));
        }
        if let Some(action) = Action::parse_segment(&path[1]) {
            return Ok(PostRoute::Transition(path[0].clone(), action));
        }
    }
    Err(route_missing())
}

/// One lot/serial allocation (`countSchema` allocation, strict). The two
/// optional lot dates keep their retained wire default `""` after parsing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllocationInput {
    pub lot_id: Option<String>,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: String,
    pub expiry_date: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

/// The single counted line (`lines` has length exactly one for this command).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineInput {
    pub product_id: String,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
    pub allocations: Vec<AllocationInput>,
}

/// `posInitialPhysicalStockCountSchema` after strict parsing: the literal
/// `expectedVersion: 0` is asserted at parse time and not retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateInput {
    pub context_key: String,
    pub warehouse_id: String,
    pub count_date: String,
    pub reason: String,
    pub lines: Vec<LineInput>,
}

fn optional_decimal(
    obj: &Map<String, Value>,
    key: &str,
    max_frac: usize,
) -> Result<Option<String>, BusinessError> {
    match obj.get(key) {
        None => Ok(None),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| expected_string(value))?;
            if !valid_decimal(text, max_frac) {
                return Err(invalid(
                    "Invalid input: must match the count decimal pattern",
                ));
            }
            Ok(Some(text.to_owned()))
        }
    }
}

fn lot_date(obj: &Map<String, Value>, key: &str) -> Result<String, BusinessError> {
    match obj.get(key) {
        None => Ok(String::new()),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| expected_string(value))?;
            if text.is_empty() || valid_date(text) {
                Ok(text.to_owned())
            } else {
                Err(invalid("Invalid input: must be a valid ISO date"))
            }
        }
    }
}

fn parse_allocation(value: &Value) -> Result<AllocationInput, BusinessError> {
    let obj = as_object(value)?;
    strict(
        obj,
        &[
            "lotId",
            "lotCode",
            "serialNumber",
            "manufacturedDate",
            "expiryDate",
            "countedQuantity",
            "unitCost",
        ],
    )?;
    let counted_raw = field(obj, "countedQuantity")?;
    let counted = counted_raw
        .as_str()
        .ok_or_else(|| expected_string(counted_raw))?;
    if !valid_decimal(counted, 3) {
        return Err(invalid(
            "Invalid input: must match the count decimal pattern",
        ));
    }
    Ok(AllocationInput {
        lot_id: optional_raw(
            obj,
            "lotId",
            1,
            usize::MAX,
            "Invalid input: string must contain at least 1 character(s)",
        )?,
        lot_code: optional_trimmed(
            obj,
            "lotCode",
            1,
            100,
            "Invalid input: string must contain at least 1 character(s)",
        )?,
        serial_number: optional_trimmed(
            obj,
            "serialNumber",
            1,
            160,
            "Invalid input: string must contain at least 1 character(s)",
        )?,
        manufactured_date: lot_date(obj, "manufacturedDate")?,
        expiry_date: lot_date(obj, "expiryDate")?,
        counted_quantity: counted.to_owned(),
        unit_cost: optional_decimal(obj, "unitCost", 2)?,
    })
}

fn parse_line(value: &Value) -> Result<LineInput, BusinessError> {
    let obj = as_object(value)?;
    strict(
        obj,
        &["productId", "countedQuantity", "unitCost", "allocations"],
    )?;
    let counted_raw = field(obj, "countedQuantity")?;
    let counted = counted_raw
        .as_str()
        .ok_or_else(|| expected_string(counted_raw))?;
    if !valid_decimal(counted, 3) {
        return Err(invalid(
            "Invalid input: must match the count decimal pattern",
        ));
    }
    let allocations = match obj.get("allocations") {
        None => Vec::new(),
        Some(raw) => {
            let items = raw
                .as_array()
                .ok_or_else(|| invalid("Invalid input: expected array"))?;
            if items.len() > MAX_ALLOCATIONS {
                return Err(invalid(
                    "Invalid input: array must contain at most 500 element(s)",
                ));
            }
            items
                .iter()
                .map(parse_allocation)
                .collect::<Result<_, _>>()?
        }
    };
    Ok(LineInput {
        product_id: raw_string(obj, "productId", 1, usize::MAX)?,
        counted_quantity: counted.to_owned(),
        unit_cost: optional_decimal(obj, "unitCost", 2)?,
        allocations,
    })
}

impl CreateInput {
    /// Strict-schema parse mirroring the retained route create dispatch.
    /// Every Zod failure surfaces as the route `VALIDATION_FAILED` (422).
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let obj = as_object(value)?;
        strict(obj, &["expectedVersion", "contextKey", "input"])?;
        if obj.get("expectedVersion").and_then(Value::as_i64) != Some(0) {
            return Err(invalid("Invalid input: expected literal 0"));
        }
        let context_raw = obj
            .get("contextKey")
            .ok_or_else(|| invalid("Invalid input: expected string, received undefined"))?;
        let context_key = context_raw
            .as_str()
            .ok_or_else(|| expected_string(context_raw))?;
        if !valid_context_key(context_key) {
            return Err(invalid(
                "Invalid input: must match pattern /^[a-f0-9]{64}$/",
            ));
        }
        let input = obj
            .get("input")
            .ok_or_else(|| invalid("Invalid input: expected object, received undefined"))?;
        let body = as_object(input)?;
        strict(body, &["warehouseId", "countDate", "reason", "lines"])?;
        let count_date = {
            let raw = field(body, "countDate")?;
            let text = raw.as_str().ok_or_else(|| expected_string(raw))?;
            if !valid_date(text) {
                return Err(invalid("Invalid input: must be a valid ISO date"));
            }
            text.to_owned()
        };
        let lines_raw = field(body, "lines")?;
        let items = lines_raw
            .as_array()
            .ok_or_else(|| invalid("Invalid input: expected array"))?;
        if items.len() != 1 {
            return Err(invalid(
                "Invalid input: array must contain exactly 1 element(s)",
            ));
        }
        Ok(Self {
            context_key: context_key.to_owned(),
            warehouse_id: raw_string(body, "warehouseId", 1, usize::MAX)?,
            count_date,
            reason: trimmed_string(
                body,
                "reason",
                5,
                2000,
                "Invalid input: string must contain at least 5 character(s)",
            )?,
            lines: items.iter().map(parse_line).collect::<Result<_, _>>()?,
        })
    }

    /// The single counted product (the retained seed reads `lines[0]`).
    pub fn product_id(&self) -> &str {
        &self.lines[0].product_id
    }
}

/// `posInitialPhysicalStockCountActionSchema` (`countActionSchema.strict()`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: Option<String>,
}

impl ActionInput {
    /// Strict-schema parse mirroring the retained transition dispatch.
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let obj = as_object(value)?;
        strict(obj, &["expectedVersion", "attachmentSetIds", "reason"])?;
        let expected_raw = field(obj, "expectedVersion")?;
        let expected_version =
            positive_int(expected_raw, "Invalid input: expected positive integer")?;
        let attachment_set_ids = match obj.get("attachmentSetIds") {
            None => Vec::new(),
            Some(raw) => {
                let items = raw
                    .as_array()
                    .ok_or_else(|| invalid("Invalid input: expected array"))?;
                if items.len() > 10 {
                    return Err(invalid(
                        "Invalid input: array must contain at most 10 element(s)",
                    ));
                }
                let mut ids = Vec::with_capacity(items.len());
                for item in items {
                    let text = item.as_str().ok_or_else(|| expected_string(item))?;
                    if text.is_empty() {
                        return Err(invalid(
                            "Invalid input: string must contain at least 1 character(s)",
                        ));
                    }
                    ids.push(text.to_owned());
                }
                ids
            }
        };
        Ok(Self {
            expected_version,
            attachment_set_ids,
            reason: optional_trimmed(
                obj,
                "reason",
                3,
                2000,
                "Invalid input: string must contain at least 3 character(s)",
            )?,
        })
    }
}

/// `posInitialPhysicalStockCountFlowSchema` after defaults (`saveDefault`
/// absent parses to the retained `false`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowInput {
    pub step_key: String,
    pub user_id: String,
    pub expected_version: i64,
    pub record_version: i64,
    pub reason: String,
    pub save_default: bool,
}

impl FlowInput {
    /// Strict-schema parse mirroring the retained Flow assignment dispatch.
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let obj = as_object(value)?;
        strict(
            obj,
            &[
                "stepKey",
                "userId",
                "expectedVersion",
                "recordVersion",
                "reason",
                "saveDefault",
            ],
        )?;
        let expected_raw = field(obj, "expectedVersion")?;
        let expected_version = expected_raw
            .as_i64()
            .filter(|number| *number >= 0)
            .ok_or_else(|| invalid("Invalid input: expected integer >= 0"))?;
        let record_raw = field(obj, "recordVersion")?;
        let record_version = positive_int(record_raw, "Invalid input: expected positive integer")?;
        let save_default = match obj.get("saveDefault") {
            None => false,
            Some(Value::Bool(false)) => false,
            Some(_) => return Err(invalid("Invalid input: expected literal false")),
        };
        Ok(Self {
            step_key: raw_string(obj, "stepKey", 1, 100)?,
            user_id: raw_string(obj, "userId", 1, 180)?,
            expected_version,
            record_version,
            reason: trimmed_string(
                obj,
                "reason",
                3,
                2000,
                "Invalid input: string must contain at least 3 character(s)",
            )?,
            save_default,
        })
    }
}

/// `PosInitialPhysicalStockCountView.unavailableReason`: the generic union
/// without `goods-posting-required`, plus the three POS-specific reasons.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unavailable {
    PurchaseRequired,
    StockAuthorityRequired,
    SelectionRequired,
    SelectionUnavailable,
    VarianceAccountRequired,
    PeriodRequired,
    PriorStockHistory,
    PosPostingRequired,
    PosAccountingRequired,
    SchemaRequired,
}

impl Unavailable {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PurchaseRequired => "purchase-required",
            Self::StockAuthorityRequired => "stock-authority-required",
            Self::SelectionRequired => "selection-required",
            Self::SelectionUnavailable => "selection-unavailable",
            Self::VarianceAccountRequired => "variance-account-required",
            Self::PeriodRequired => "period-required",
            Self::PriorStockHistory => "prior-stock-history",
            Self::PosPostingRequired => "pos-posting-required",
            Self::PosAccountingRequired => "pos-accounting-required",
            Self::SchemaRequired => "schema-required",
        }
    }
}

/// `PosInitialPhysicalStockCountView.readiness` (all five flags retained).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Readiness {
    pub schema_available: bool,
    pub posting_configured: bool,
    pub accounting_approved: bool,
    pub variance_account_available: bool,
    pub posting_period_available: bool,
}

impl Readiness {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "schemaAvailable": self.schema_available,
            "postingConfigured": self.posting_configured,
            "accountingApproved": self.accounting_approved,
            "varianceAccountAvailable": self.variance_account_available,
            "postingPeriodAvailable": self.posting_period_available,
        })
    }
}

/// The selection echoed in the workspace view.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SelectionView {
    pub warehouse_id: Option<String>,
    pub product_id: Option<String>,
    pub count_date: Option<String>,
}

/// One warehouse choice offered by the workspace read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WarehouseChoice {
    pub id: String,
    pub name: String,
    pub branch_id: String,
}

/// One branch choice offered by the workspace read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BranchChoice {
    pub id: String,
    pub name: String,
}

/// One product choice offered by the workspace read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProductChoice {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub tracking_mode: String,
}

/// One counted lot/serial line of the retained record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LotLine {
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub manufactured_date: Option<String>,
    pub expiry_date: Option<String>,
    pub counted_quantity: String,
    pub unit_cost: Option<String>,
}

/// One recorded Count decision of the retained record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionLine {
    pub action: String,
    pub reason: Option<String>,
    pub actor_name: String,
    pub created_at: i64,
}

/// `PosInitialPhysicalStockCountRecord` (the `sourceKind` is the retained
/// POS literal and is emitted by `value()`, not stored).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub id: String,
    pub number: String,
    pub status: String,
    pub version: i64,
    pub count_date: String,
    pub reason: String,
    pub warehouse_id: String,
    pub warehouse_name: String,
    pub product_id: String,
    pub sku: String,
    pub product_name: String,
    pub unit: String,
    pub tracking_mode: String,
    pub counted_quantity: String,
    pub counted_value: String,
    pub unit_cost: Option<String>,
    pub lots: Vec<LotLine>,
    pub journal_id: Option<String>,
    pub can_submit: bool,
    pub can_approve: bool,
    pub can_post: bool,
    pub can_reject: bool,
    pub can_cancel: bool,
    pub decisions: Vec<DecisionLine>,
}

impl Record {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "sourceKind": SOURCE_KIND,
            "id": self.id,
            "number": self.number,
            "status": self.status,
            "version": self.version,
            "countDate": self.count_date,
            "reason": self.reason,
            "warehouseId": self.warehouse_id,
            "warehouseName": self.warehouse_name,
            "productId": self.product_id,
            "sku": self.sku,
            "productName": self.product_name,
            "unit": self.unit,
            "trackingMode": self.tracking_mode,
            "countedQuantity": self.counted_quantity,
            "countedValue": self.counted_value,
            "unitCost": self.unit_cost,
            "lots": self.lots.iter().map(|lot| serde_json::json!({
                "lotCode": lot.lot_code,
                "serialNumber": lot.serial_number,
                "manufacturedDate": lot.manufactured_date,
                "expiryDate": lot.expiry_date,
                "countedQuantity": lot.counted_quantity,
                "unitCost": lot.unit_cost,
            })).collect::<Vec<_>>(),
            "journalId": self.journal_id,
            "canSubmit": self.can_submit,
            "canApprove": self.can_approve,
            "canPost": self.can_post,
            "canReject": self.can_reject,
            "canCancel": self.can_cancel,
            "decisions": self.decisions.iter().map(|decision| serde_json::json!({
                "action": decision.action,
                "reason": decision.reason,
                "actorName": decision.actor_name,
                "createdAt": decision.created_at,
            })).collect::<Vec<_>>(),
        })
    }
}

/// `PosInitialPhysicalStockCountView` (exact retained wire shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub company_id: String,
    pub available: bool,
    pub currency: Option<String>,
    pub document_currency: Option<String>,
    pub context_key: Option<String>,
    pub unavailable_reason: Option<Unavailable>,
    pub can_prepare: bool,
    pub can_create_warehouse: bool,
    pub can_create_product: bool,
    pub selection: SelectionView,
    pub readiness: Readiness,
    pub warehouses: Vec<WarehouseChoice>,
    pub branches: Vec<BranchChoice>,
    pub products: Vec<ProductChoice>,
    pub record: Option<Record>,
}

impl View {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "companyId": self.company_id,
            "available": self.available,
            "currency": self.currency,
            "documentCurrency": self.document_currency,
            "contextKey": self.context_key,
            "unavailableReason": self.unavailable_reason.map(|reason| reason.as_str()),
            "canPrepare": self.can_prepare,
            "canCreateWarehouse": self.can_create_warehouse,
            "canCreateProduct": self.can_create_product,
            "selection": {
                "warehouseId": self.selection.warehouse_id,
                "productId": self.selection.product_id,
                "countDate": self.selection.count_date,
            },
            "readiness": self.readiness.value(),
            "warehouses": self.warehouses.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name, "branchId": row.branch_id,
            })).collect::<Vec<_>>(),
            "branches": self.branches.iter().map(|row| serde_json::json!({
                "id": row.id, "name": row.name,
            })).collect::<Vec<_>>(),
            "products": self.products.iter().map(|row| serde_json::json!({
                "id": row.id, "sku": row.sku, "name": row.name,
                "unit": row.unit, "trackingMode": row.tracking_mode,
            })).collect::<Vec<_>>(),
            "record": self.record.as_ref().map(Record::value),
        })
    }

    /// The retained `empty(companyId, unavailableReason)` shape.
    pub fn unavailable(company_id: String, reason: Unavailable) -> Self {
        Self {
            company_id,
            available: false,
            currency: None,
            document_currency: None,
            context_key: None,
            unavailable_reason: Some(reason),
            can_prepare: false,
            can_create_warehouse: false,
            can_create_product: false,
            selection: SelectionView::default(),
            readiness: Readiness::default(),
            warehouses: Vec::new(),
            branches: Vec::new(),
            products: Vec::new(),
            record: None,
        }
    }
}

/// Retained-shape guard for one backend workspace view: the view belongs to
/// the dispatched Company, keeps the retained context-key shape, and keeps
/// the available/unavailable invariants the TypeScript read guarantees.
pub(crate) fn valid_view(view: &View, company: &str) -> bool {
    if view.company_id != company {
        return false;
    }
    if view
        .context_key
        .as_deref()
        .is_some_and(|key| !valid_context_key(key))
    {
        return false;
    }
    if view.warehouses.iter().any(|row| row.id.is_empty())
        || view.branches.iter().any(|row| row.id.is_empty())
        || view
            .products
            .iter()
            .any(|row| row.id.is_empty() || row.sku.is_empty())
    {
        return false;
    }
    if let Some(record) = &view.record
        && (record.id.is_empty() || record.version < 1 || record.status.is_empty())
    {
        return false;
    }
    if view.available {
        true
    } else {
        view.context_key.is_none() && !view.can_prepare && view.record.is_none()
    }
}

/// Structural guard for the workflow-owned Flow view, which the retained
/// route returns opaquely: it must be the `stock_count` Flow of this Count.
pub(crate) fn valid_flow_value(value: &Value, count_id: &str) -> bool {
    value.as_object().is_some_and(|object| {
        object.get("kind").and_then(Value::as_str) == Some("stock_count")
            && object.get("recordId").and_then(Value::as_str) == Some(count_id)
    })
}

/// Retained Count receipt (`{id, status, version}`) for create/transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

impl CountReceipt {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "status": self.status,
            "version": self.version,
        })
    }

    /// Native save guard: create derives `count-{key}` and stays `draft`.
    pub fn valid_create(&self, key: &str) -> bool {
        self.id == format!("count-{key}") && self.status == "draft" && self.version >= 1
    }

    /// Native transition guard: the receipt names the dispatched Count.
    pub fn valid_transition(&self, count_id: &str) -> bool {
        self.id == count_id && !self.status.is_empty() && self.version >= 1
    }
}

/// Retained Flow assignment receipt (`{id, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowAssignReceipt {
    pub id: String,
    pub version: i64,
}

impl FlowAssignReceipt {
    pub fn value(&self) -> Value {
        serde_json::json!({"id": self.id, "version": self.version})
    }

    pub fn valid_for(&self, count_id: &str) -> bool {
        self.id == count_id && self.version >= 1
    }
}

/// `PosInitialPhysicalStockProof`: the immutable first-count provenance the
/// composition seed captures under [`MARKER`]. Field order matches the
/// retained proof literal exactly.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proof {
    pub count_id: String,
    pub company_id: String,
    pub warehouse_id: String,
    pub branch_id: String,
    pub product_id: String,
    pub count_command_id: String,
    pub pos_setup_command_id: String,
    pub pos_setup_request_hash: String,
    pub pos_bootstrap_receipt_id: String,
    pub pos_bootstrap_request_hash: String,
    pub pos_bootstrap_audit_id: String,
    pub pos_approval_receipt_id: String,
    pub pos_approval_request_hash: String,
    pub pos_approval_audit_id: String,
    pub pos_accounting_image_hash: String,
    pub chart_id: String,
    pub inventory_account_id: String,
    pub variance_account_id: String,
    pub currency: String,
}

impl Proof {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "kind": PROOF_KIND,
            "countId": self.count_id,
            "companyId": self.company_id,
            "warehouseId": self.warehouse_id,
            "branchId": self.branch_id,
            "productId": self.product_id,
            "countCommandId": self.count_command_id,
            "posSetupCommandId": self.pos_setup_command_id,
            "posSetupRequestHash": self.pos_setup_request_hash,
            "posBootstrapReceiptId": self.pos_bootstrap_receipt_id,
            "posBootstrapRequestHash": self.pos_bootstrap_request_hash,
            "posBootstrapAuditId": self.pos_bootstrap_audit_id,
            "posApprovalReceiptId": self.pos_approval_receipt_id,
            "posApprovalRequestHash": self.pos_approval_request_hash,
            "posApprovalAuditId": self.pos_approval_audit_id,
            "posAccountingImageHash": self.pos_accounting_image_hash,
            "chartId": self.chart_id,
            "inventoryAccountId": self.inventory_account_id,
            "varianceAccountId": self.variance_account_id,
            "currency": self.currency,
        })
    }
}
