//! Directory operation dispatch inputs for the Technology catch-all.
//!
//! Mirrors the zod parses in the retained `directoryOperationsApi`
//! dispatcher: refresh/configure object schemas, the shared
//! retry/cancel version schema, and `directoryChangeInput` (plus the
//! reviewed `previewToken` on submit/apply) via the owner
//! `DirectoryChangeInput` validation. Unknown keys are stripped.
//! Authority, scope and the owner units stay with the caller.
use crate::domain::directory_operation::{ConnectorMapping, DirectoryChangeInput, request_invalid};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

fn invalid<T>() -> Result<T, BusinessError> {
    Err(request_invalid())
}

fn string(raw: &Value, key: &str) -> Result<String, BusinessError> {
    raw.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(request_invalid)
}

fn positive_int(raw: &Value, key: &str) -> Result<i64, BusinessError> {
    let value = raw.get(key).ok_or_else(request_invalid)?;
    let number = value.as_i64().ok_or_else(request_invalid)?;
    if number <= 0 || value.as_f64().is_none_or(|f| f != number as f64) {
        return invalid();
    }
    Ok(number)
}

fn object(raw: &Value) -> Result<(), BusinessError> {
    raw.as_object().ok_or_else(request_invalid).map(|_| ())
}

/// TS `refresh` dispatch: `{connectionId, expectedVersion}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshInput {
    pub connection_id: String,
    pub expected_version: i64,
}

impl RefreshInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        object(raw)?;
        Ok(Self {
            connection_id: string(raw, "connectionId")?,
            expected_version: positive_int(raw, "expectedVersion")?,
        })
    }
}

/// TS `configure` dispatch: `{connectionId, expectedVersion, writeEnabled,
/// mappings?}` with `connectorMappingInput` per mapping (≤50 total).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigureInput {
    pub connection_id: String,
    pub expected_version: i64,
    pub write_enabled: bool,
    pub mappings: Option<Vec<ConnectorMapping>>,
}

const MAX_MAPPINGS: usize = 50;

fn mapping(raw: &Value) -> Result<ConnectorMapping, BusinessError> {
    object(raw)?;
    let attribute_id = string(raw, "attributeId")?;
    let field = string(raw, "field")?;
    let direction = string(raw, "direction")?;
    if attribute_id.is_empty()
        || field.is_empty()
        || !matches!(direction.as_str(), "read" | "write")
    {
        return invalid();
    }
    Ok(ConnectorMapping {
        attribute_id,
        field,
        direction,
    })
}

impl ConfigureInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        object(raw)?;
        let mappings = match raw.get("mappings") {
            None => None,
            Some(Value::Array(items)) => {
                if items.len() > MAX_MAPPINGS {
                    return invalid();
                }
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(mapping(item)?);
                }
                Some(out)
            }
            Some(_) => return invalid(),
        };
        Ok(Self {
            connection_id: string(raw, "connectionId")?,
            expected_version: positive_int(raw, "expectedVersion")?,
            write_enabled: raw
                .get("writeEnabled")
                .and_then(Value::as_bool)
                .ok_or_else(request_invalid)?,
            mappings,
        })
    }
}

/// TS `cancel`/`retry` dispatch: `{id, expectedVersion}` (positive int,
/// unlike the provisioning retry route parse).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperationInput {
    pub id: String,
    pub expected_version: i64,
}

impl OperationInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        object(raw)?;
        Ok(Self {
            id: string(raw, "id")?,
            expected_version: positive_int(raw, "expectedVersion")?,
        })
    }
}

/// TS `preview` dispatch: `directoryChangeInput.parse`.
pub fn parse_change(raw: &Value) -> Result<DirectoryChangeInput, BusinessError> {
    let change: DirectoryChangeInput =
        serde_json::from_value(raw.clone()).map_err(|_| request_invalid())?;
    change.validate()
}

/// TS `submit`/`apply` dispatch: the change parse, then
/// `z.string().parse(input.previewToken)`.
pub fn parse_submit(raw: &Value) -> Result<(DirectoryChangeInput, String), BusinessError> {
    let change = parse_change(raw)?;
    let token = string(raw, "previewToken")?;
    Ok((change, token))
}
