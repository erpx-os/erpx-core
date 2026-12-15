//! Ports for the native R3 overtime commands. No SQL and no HTTP here:
//! preview computation (timezone conversion, overlap/blocker rules),
//! approval open/prepare/close planning, attachment binding, notification
//! and purchase-cast replay/commit are the retained cross-owner engine,
//! supplied by composition; the eight People-owned write statements are
//! executed by `postgres` (`PgOvertimeWriteStore`).

use super::domain::{OvertimeActor, invalid, valid_command};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type OvertimeFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained `previewOvertime` (no idempotency key; `actual` and the
/// excluded request id follow the retired route's body flags). A
/// string body `id` arrives as `exclude_id` unchanged: the port
/// resolves it through the retained visible `getOvertime` read first
/// and fails `404 NOT_FOUND` ("Overtime request not found.") when it
/// does not resolve, exactly as the retired route's argument did.
pub trait OvertimePreviewPort: Send + Sync {
    fn preview<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        details: &'a Value,
        actual: bool,
        exclude_id: Option<&'a str>,
    ) -> OvertimeFuture<'a, Value>;
}

/// Retained `createOvertime` / `commandOvertime` / `setOvertimeEligibility`
/// orchestration behind the mounted writes.
pub trait OvertimeCommandPort: Send + Sync {
    fn create<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        details: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value>;

    fn command<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value>;

    fn eligibility<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        body: &'a Value,
        key: &'a str,
    ) -> OvertimeFuture<'a, Value>;
}

/// Department-override overtime command over any mounted command
/// port (retained `commandOvertime` shape: resolved action,
/// `note` = reason, `override: true`, empty attachment sets). The
/// port owns preview, approval, replay and receipt ordering; this
/// only binds the body the authority catch-all executor supplies.
pub async fn command_overtime_override(
    port: &dyn OvertimeCommandPort,
    actor: &OvertimeActor,
    id: &str,
    action: &str,
    expected_version: i64,
    note: &str,
    key: &str,
) -> Result<Value, BusinessError> {
    let body = json!({
        "action": action,
        "expectedVersion": expected_version,
        "note": note,
        "override": true,
        "attachmentSetIds": [],
    });
    if !valid_command(&body) {
        return Err(invalid("VALIDATION_FAILED", "Invalid overtime command."));
    }
    port.command(actor, id, &body, key).await
}

/// One People-owned write statement execution (`pp_overtime_stmt_1..8`).
/// Composition's command port stages these inside its owner transaction;
/// the Pg store executes each statement verbatim on its own unit of work
/// for owner-local composition paths.
pub trait OvertimeWritePort: Send + Sync {
    fn execute<'a>(&'a self, statement: &'a str, binds: &'a [Value]) -> OvertimeFuture<'a, u64>;
}
