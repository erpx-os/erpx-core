//! Public surface for the native CRM calendar lead-facts read.
//!
//! Composition assembles the actor, scope, purchase-enforcement facts
//! and the serializable unit behind `CalendarLeadFactsHttpBackend`; the
//! router and PostgreSQL adapter remain owner-owned and have no
//! TypeScript fallback.
pub use crate::adapters::calendar_lead_facts_http::{
    CalendarLeadFactsHttpBackend, CalendarLeadFactsHttpFuture, CalendarLeadFactsHttpResponse,
    CalendarLeadFactsHttpTarget, CalendarLeadFactsQuery, CalendarLeadFactsReadRequest,
    calendar_lead_facts_http_router,
};
pub use crate::adapters::calendar_lead_facts_postgres::{
    LEAD_FACTS_DENIED_SQL, LEAD_FACTS_SCOPED_SQL, LEAD_FACTS_SQL, PgCalendarLeadFacts,
};
pub use crate::application::calendar_lead_facts::{
    CalendarLeadFactsFuture, CalendarLeadFactsRepository, crm_calendar_lead_facts,
};
pub use crate::domain::calendar_lead_facts::{
    CalendarLeadFacts, CalendarLeadFactsActor, CalendarLeadFactsMode, CalendarLeadFactsRow,
    CalendarLeadFactsTier, validate_calendar_lead_facts, validate_calendar_lead_facts_rows,
};
