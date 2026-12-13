//! Ports for the native R3 overtime-request reads. No SQL and no HTTP here.
//! The list, row and handoff facts are People-owned and executed in
//! `postgres`; the approval view belongs to Workflow and stays behind a
//! composition port (the narrow owner-local PG fallback lives in `postgres`).

use super::domain::{OvertimeActor, OvertimeRow};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type OwnerFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People-owned overtime reads: visible-id list (`rd_overtime_list`), the
/// single visible row (`rd_overtime_row`) and its payroll handoff.
pub trait OvertimeRead: Send + Sync {
    fn list_ids<'a>(&'a self, actor: &'a OvertimeActor) -> OwnerFuture<'a, Vec<String>>;

    fn row<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        id: &'a str,
    ) -> OwnerFuture<'a, Option<OvertimeRow>>;

    fn handoff<'a>(&'a self, company_id: &'a str, id: &'a str) -> OwnerFuture<'a, Option<Value>>;
}

/// The approval facts the retained detail needs: whether the actor may
/// decide (feeds `permittedActions`) and the `approval` view object the
/// handler spread into the response.
#[derive(Clone, Debug)]
pub struct ApprovalFact {
    pub can_decide: bool,
    pub view: Value,
}

pub trait OvertimeApprovalPort: Send + Sync {
    fn view<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        record_id: &'a str,
    ) -> OwnerFuture<'a, ApprovalFact>;
}
