//! Files-owned employee-request attachment policy and composition ports.
//!
//! Pure decisions live in `domain::employee_request_policy`; the
//! owner detail reads are the application ports below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementations must execute the
//! retained Records detail visibility and upload-policy reads on
//! the caller's unit (the landed Records facade:
//! `read_employee_request_attachment_facts` plus
//! `require_upload_purpose` on the proven facts), retain the
//! evidence-guard revalidation, and the caller must still validate
//! the registered Files policy entry.
//! `authorize_employee_request_attachment_target` returns `Ok(None)`
//! outside `employee_request` so composition can fall through to
//! the next branch, exactly as in TypeScript.
pub use crate::application::employee_request_policy::{
    EmployeeRequestFactsPort, EmployeeRequestQuery, authorize_employee_request_attachment_target,
    employee_request_query,
};
pub use crate::domain::employee_request_policy::Operation as EmployeeRequestOperation;
pub use crate::domain::employee_request_policy::{
    EmployeeRequestActor, EmployeeRequestFacts, EmployeeRequestScope, EmployeeRequestTargetKind,
    employee_request_scope, target_kind,
};
