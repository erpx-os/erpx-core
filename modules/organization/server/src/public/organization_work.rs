//! Native Organization-change work contract.
//!
//! Composition projects its authorized context onto
//! [`OrganizationWorkActor`] (plus the current assignment id and role
//! for the fresh-assignment revalidation), then calls
//! [`can_read_organization_changes`],
//! [`organization_change_notification_target`], or
//! [`organization_change_work`] on a [`PgOrganizationWork`] bound to
//! the caller's Holding transaction.
pub use crate::adapters::postgres_organization_work::PgOrganizationWork;
pub use crate::application::organization_work::{
    OrganizationWorkActor, OrganizationWorkRepository, can_read_organization_changes,
    organization_change_notification_target, organization_change_work,
};
pub use crate::domain::organization_work::{
    OrganizationChangeWorkItem, OrganizationChangeWorkQueue, OrganizationChangeWorkRow,
    can_read_organization_change_scope, organization_change_href, organization_change_work_items,
};
