//! Parts request/policy/preparation boundary. No current actor/source factory.
pub use crate::parts::adapters::parts_wire::{
    FieldServiceIssuePath, FieldServiceWireFailure, FieldServiceWireIssue,
    field_service_parts_details_json, field_service_parts_receipt_json,
    normalize_field_service_parts,
};
pub use crate::parts::application::parts::{
    EncodedFieldServiceInput, FieldServiceLotSelection, FieldServicePartsCommand,
    FieldServicePartsDetails, FieldServicePartsInput, FieldServicePartsPreparationPorts,
    FieldServicePreparedConsumptionFacts, NormalizedFieldServiceParts, PreparedFieldServiceParts,
    prepare_new_field_service_parts,
};
pub use crate::parts::domain::parts::{
    FieldServicePartsActionKind, FieldServicePartsAuthorityDecision,
    FieldServicePartsAuthorityFacts, parts_capabilities, require_future_reservation,
    require_parts_authority,
};

pub use crate::parts::adapters::http_parts::field_service_first_wire_message;
pub use crate::parts::application::http_parts::{
    FieldServicePhysicalOrderId, FieldServiceRawOrderTarget, PendingFieldServiceParts,
};

pub use crate::parts::adapters::parts_wire::{
    NormalizedServiceOrderCreate, normalize_service_order_create,
};
pub use crate::parts::adapters::parts_wire::{NormalizedServiceRequest, normalize_service_request};
