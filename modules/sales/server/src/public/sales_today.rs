pub use crate::application::sales_today::{
    SalesTodaySources, SalesTodaySourcesFuture, can_create_followup, sales_today,
};
pub use crate::domain::sales_today::{
    CRM_LABEL, DOCUMENT_LABEL, FOLLOWUP_LABEL, KINDS, CrmItem, OrderFlow, OrderRow,
    SalesTodayAccess, SalesTodayQuery, SalesTodaySource, SalesTodayView, SalesTodayWorkItem,
    aggregate_today, crm_item, order_item, validate_kind_access,
};
