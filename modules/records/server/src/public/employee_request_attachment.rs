//! Records-owned native employee-request attachment contract.
//!
//! Write-side binding (`prepare_employee_request_attachment`) and the
//! attachment-read authorization facts facade
//! (`read_employee_request_attachment_facts` +
//! `require_employee_request_attachment_current`, pure upload-purpose
//! decision on the returned facts). The read facade proves only the
//! retained row and selected-work scope; request visibility and approver
//! eligibility remain the composition authority's duty on the same
//! connection (see `EmployeeRequestAttachmentFacts`).
pub use crate::adapters::employee_request_source::{
    read_employee_request_attachment_facts, require_employee_request_attachment_current,
};
pub use crate::application::employee_request_attachment::{
    EmployeeRequestAttachmentRequest, PreparedEmployeeRequestAttachmentFacts,
    attachment_evidence, prepare_employee_request_attachment,
    prepare_employee_request_attachment_read,
};
pub use crate::domain::employee_request_attachment::{
    ATTACHMENT_READ_CONTRACT_VERSION, AttachmentAction, AttachmentUploadPolicy, COMPONENT_KIND,
    EmployeeRequestAttachmentFacts, EVIDENCE_FIELD, MAX_ATTACHMENT_SETS, REGISTERED_PURPOSES,
    TARGET_TYPE, binding_id, is_registered_attachment_purpose,
    require_registered_attachment_purpose,
};
