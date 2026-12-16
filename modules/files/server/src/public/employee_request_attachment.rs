//! Files-owned native employee-request evidence port facade.
pub use crate::adapters::business_evidence::PreparedBusinessEvidence as PreparedEmployeeRequestAttachment;
pub use crate::adapters::employee_request_attachment::{
    EMPLOYEE_REQUEST_EVIDENCE_POLICY_VERSION, PgEmployeeRequestAttachment,
};
