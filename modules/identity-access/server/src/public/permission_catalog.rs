//! Canonical permission metadata. Frontend projections never authorize backend work.
pub use crate::adapters::permission_catalog::{permission_catalog, permission_for_roles};
pub use crate::domain::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
