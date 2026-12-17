//! Native Files wave-1b full-command use case.
//!
//! A typed kind is validated against the owner allow-list, then executed by the
//! owner Postgres adapter inside the caller-owned serializable unit. The
//! adapter also writes command receipt, audit and outbox rows in that same unit.
use crate::domain::files_wave1b::{invalid, sql, supported};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type FilesCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FilesCommandInput {
    pub kind: String,
    pub values: Vec<Value>,
    pub now: i64,
    pub company_id: String,
    /// Optional workflow-compatible receipt envelope. The kind still selects
    /// the owner statement; these fields carry the caller replay identity so
    /// the ledger is written under the caller Idempotency-Key.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
}

impl FilesCommandInput {
    /// Whether this command carries any receipt fact.
    pub fn has_envelope(&self) -> bool {
        self.operation.is_some()
            || self.record_id.is_some()
            || self.request_hash.is_some()
            || self.result.is_some()
            || self.authority.is_some()
    }
}

/// Validated caller envelope carried by one native command.
#[derive(Clone, Debug)]
pub struct CommandEnvelope {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
}

/// Validate the bounded receipt envelope before any I/O touches the unit.
pub fn envelope(input: &FilesCommandInput) -> Result<CommandEnvelope, BusinessError> {
    let operation = input
        .operation
        .as_deref()
        .filter(|value| !value.is_empty() && value.chars().count() <= 180)
        .filter(|value| {
            value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    let record_id = input
        .record_id
        .as_deref()
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .filter(|value| !value.bytes().any(|byte| byte.is_ascii_control()))
        .ok_or_else(invalid)?
        .to_owned();
    let request_hash = input
        .request_hash
        .as_deref()
        .filter(|value| {
            value.chars().count() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
        .ok_or_else(invalid)?
        .to_owned();
    let result = input.result.clone().ok_or_else(invalid)?;
    if serde_json::to_string(&result)
        .map(|text| text.chars().count() > 64 * 1024)
        .unwrap_or(true)
    {
        return Err(invalid());
    }
    let authority = input.authority.clone().ok_or_else(invalid)?;
    if !authority.is_object()
        || serde_json::to_string(&authority)
            .map(|text| text.chars().count() > 16 * 1024)
            .unwrap_or(true)
    {
        return Err(invalid());
    }
    Ok(CommandEnvelope {
        operation,
        record_id,
        request_hash,
        result,
        authority,
    })
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub rows: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows_affected: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<Value>,
}

pub struct ExecuteCall<'a> {
    pub key: &'a str,
    pub operation: &'a str,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub now: i64,
}

/// Owner adapter port. Composition supplies the caller-owned serializable unit.
pub trait FilesCommandPort: Send {
    fn execute<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company: &'a CompanyId,
        call: ExecuteCall<'a>,
    ) -> FilesCommandFuture<'a, CommandResult>;
}

pub struct NoFilesCommandPort;

impl FilesCommandPort for NoFilesCommandPort {
    fn execute<'a>(
        &'a mut self,
        _unit: Option<&'a mut PgConnection>,
        _company: &'a CompanyId,
        _call: ExecuteCall<'a>,
    ) -> FilesCommandFuture<'a, CommandResult> {
        Box::pin(async {
            Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "FILES_COMMAND_UNAVAILABLE",
                "The native Files command port is unavailable.",
            ))
        })
    }
}

/// Validate the typed kind and bind shape before any SQL touches the unit.
pub fn validate(input: &FilesCommandInput) -> Result<&'static str, BusinessError> {
    if input.has_envelope() {
        envelope(input)?;
    }
    if input.now <= 0 || input.values.len() > 64 || !supported(&input.kind) {
        return Err(invalid());
    }
    let statement = sql(&input.kind).ok_or_else(invalid)?;
    // Count distinct placeholders: owner statements may repeat a parameter
    // (for example one `now` reused in the expiry CTE and its event insert).
    let mut seen = [false; 65];
    for fragment in statement.split('$').skip(1) {
        let digits: String = fragment.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(index) = digits.parse::<usize>()
            && (1..seen.len()).contains(&index) {
                seen[index] = true;
            }
    }
    let placeholders = seen.iter().filter(|used| **used).count();
    if placeholders != input.values.len() {
        return Err(invalid());
    }
    Ok(statement)
}

/// Execute one validated owner command on the supplied unit.
pub async fn execute<P: FilesCommandPort>(
    unit: Option<&mut PgConnection>,
    company: &CompanyId,
    key: &str,
    input: &FilesCommandInput,
    port: &mut P,
) -> Result<CommandResult, BusinessError> {
    validate(input)?;
    port.execute(
        unit,
        company,
        ExecuteCall {
            key,
            operation: &format!("files.command.{}", input.kind),
            kind: &input.kind,
            values: &input.values,
            now: input.now,
        },
    )
    .await
}

/// Map a Postgres unit error to a BusinessError at the composition boundary.
pub fn unit_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => {
            // Surface the sanitized code/SQLSTATE so operators can identify the
            // failing owner statement without leaking SQL or parameters.
            eprintln!("FILES_COMMAND_UNIT_ERROR {error:?}");
            BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Unavailable,
                "FILES_COMMAND_PERSISTENCE",
                "The native Files command unit is unavailable.",
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope_input() -> FilesCommandInput {
        FilesCommandInput {
            kind: crate::domain::files_wave1b::COMMAND_RECEIPT_KIND.to_owned(),
            values: vec![serde_json::json!("v")],
            now: 1,
            company_id: "company".to_owned(),
            operation: Some("expense.document.render".to_owned()),
            record_id: Some("expense-1".to_owned()),
            request_hash: Some("a".repeat(64)),
            result: Some(serde_json::json!({"id":"d","page":1})),
            authority: Some(serde_json::json!({"companyId":"company"})),
        }
    }

    #[test]
    fn envelope_is_validated_when_present() {
        let input = envelope_input();
        assert!(input.has_envelope());
        let checked = envelope(&input).expect("valid envelope");
        assert_eq!(checked.operation, "expense.document.render");
        assert_eq!(checked.request_hash, "a".repeat(64));
    }

    #[test]
    fn invalid_envelope_fails_before_io() {
        let mut input = envelope_input();
        input.request_hash = Some("not-hex".to_owned());
        assert!(envelope(&input).is_err());
        assert!(validate(&input).is_err());

        let mut input = envelope_input();
        input.operation = Some("bad operation!".to_owned());
        assert!(envelope(&input).is_err());

        let mut input = envelope_input();
        input.record_id = Some("bad\nid".to_owned());
        assert!(envelope(&input).is_err());

        let mut input = envelope_input();
        input.authority = Some(serde_json::json!(["array"]));
        assert!(envelope(&input).is_err());
    }

    #[test]
    fn envelope_bounds_count_unicode_scalars() {
        let mut input = envelope_input();
        input.record_id = Some("😀".repeat(200));
        assert!(envelope(&input).is_ok());
        input.record_id = Some("😀".repeat(201));
        assert!(envelope(&input).is_err());

        let mut input = envelope_input();
        input.result = Some(serde_json::json!("é".repeat(64 * 1024 - 2)));
        assert!(envelope(&input).is_ok());
        input.result = Some(serde_json::json!("é".repeat(64 * 1024 - 1)));
        assert!(envelope(&input).is_err());

        let mut input = envelope_input();
        input.authority = Some(serde_json::json!({"k": "é".repeat(16 * 1024 - 8)}));
        assert!(envelope(&input).is_ok());
        input.authority = Some(serde_json::json!({"k": "é".repeat(16 * 1024 - 7)}));
        assert!(envelope(&input).is_err());
    }

    #[test]
    fn legacy_input_has_no_envelope() {
        let mut input = envelope_input();
        input.operation = None;
        input.record_id = None;
        input.request_hash = None;
        input.result = None;
        input.authority = None;
        assert!(!input.has_envelope());
        assert!(validate(&input).is_err()); // values shape is intentionally wrong here
    }
}
