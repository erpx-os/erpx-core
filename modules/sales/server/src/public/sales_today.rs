pub use crate::application::sales_today::{
    SalesTodaySources, SalesTodaySourcesFuture, sales_today,
};
pub use crate::domain::sales_today::{
    CRM_LABEL, DOCUMENT_LABEL, FOLLOWUP_LABEL, KINDS, SalesTodayAccess, SalesTodayQuery,
    SalesTodaySource, SalesTodayView, SalesTodayWorkItem, aggregate_today, validate_kind_access,
};
