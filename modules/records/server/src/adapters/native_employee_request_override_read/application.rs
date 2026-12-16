//! Application ports for the native employee-request override read.
//!
//! The owner reader executes the statement and computes `canOverride`. With
//! no actor the boolean states only that the row waits at an overridable
//! department step; with an actor the staff/authority decision is delegated
//! to the bound `StaffOverrideCheck` port (composition binds the real People
//! Payroll facts, as it does for the retained act path). No TypeScript caller
//! receives SQL text, and no caller-side fallback exists.

use super::domain::{OverrideActorFacts, OverrideRequestFacts};
use crate::adapters::native_department_override_read::PendingRequest;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// One typed override read: the owner row plus its department-step verdict.
#[derive(Clone, Debug)]
pub struct OverrideReadResult {
    pub request: PendingRequest,
    pub can_override: bool,
}

/// The owner read future for one `(id, company_id)` override row.
pub type OverrideReadFuture<'a> =
    Pin<Box<dyn Future<Output = Result<OverrideReadResult, BusinessError>> + Send + 'a>>;

/// The staff/authority check future for one supplied actor.
pub type StaffOverrideFuture<'a> =
    Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>>;

/// Owner reader port. Implementations execute the owner statement.
pub trait EmployeeRequestOverrideRead: Send + Sync {
    fn read<'a>(
        &'a self,
        request_id: &'a str,
        company_id: &'a str,
        actor: Option<&'a OverrideActorFacts>,
    ) -> OverrideReadFuture<'a>;
}

/// Staff/authority port for the actor-supplied verdict. Composition binds the
/// shared department-override staff check; this crate owns only its facts.
pub trait StaffOverrideCheck: Send + Sync {
    fn can_override<'a>(
        &'a self,
        company_id: &'a str,
        actor: &'a OverrideActorFacts,
        request: &'a OverrideRequestFacts,
        step: &'a Value,
    ) -> StaffOverrideFuture<'a>;
}

/// Fail-loud default: an actor-supplied verdict without a bound staff check
/// is unavailable, never guessed.
pub struct NoStaffOverrideCheck;

impl StaffOverrideCheck for NoStaffOverrideCheck {
    fn can_override<'a>(
        &'a self,
        _company_id: &'a str,
        _actor: &'a OverrideActorFacts,
        _request: &'a OverrideRequestFacts,
        _step: &'a Value,
    ) -> StaffOverrideFuture<'a> {
        Box::pin(async { Err(super::domain::unavailable()) })
    }
}

/// Validation and response assembly stay in the HTTP layer; the handler only
/// transports the reader verdict.
#[derive(Clone)]
pub struct EmployeeRequestOverrideHandler {
    reader: Arc<dyn EmployeeRequestOverrideRead>,
}

impl EmployeeRequestOverrideHandler {
    pub fn new(reader: Arc<dyn EmployeeRequestOverrideRead>) -> Self {
        Self { reader }
    }

    pub fn read<'a>(
        &'a self,
        request_id: &'a str,
        company_id: &'a str,
        actor: Option<&'a OverrideActorFacts>,
    ) -> OverrideReadFuture<'a> {
        self.reader.read(request_id, company_id, actor)
    }
}
