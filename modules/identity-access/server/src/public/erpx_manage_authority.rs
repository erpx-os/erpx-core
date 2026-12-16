//! Native Erpx manage-authority port (`erpx-manage-authority`).
//!
//! Composition verifies the session, resolves the `erpx` company hint and
//! extracts header/cookie facts, then calls [`require_manage_erpx_context`]
//! inside its Holding + Control transaction boundaries. The owner proves
//! the exact TS gates — mutation headers, `h003` holding scope with
//! `manage_erpx.access`, the account-access fallback, platform agreement
//! and the stale platform header — with the TS failure codes, messages and
//! ordering (see the crate domain module).

pub use crate::adapters::erpx_manage_authority::{
    ManageErpxContext, ManageErpxRequest, require_manage_erpx_context,
};
pub use crate::domain::erpx_manage_authority::{
    ERPX_HOLDING_ID, MANAGE_ERPX_PERMISSION, ManageHeaders,
};
pub use crate::domain::erpx_manage_authority::{
    has_manage_erpx_access, is_role_valid_at_platform_scope, select_platform_assignment,
};
