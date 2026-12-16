//! Public surface for the Account quick-access save inputs: exact area/items,
//! workspace scope/base, return-path validation, and the pure work-role
//! option mapping/selection rules composition needs to mount the save.
pub use crate::adapters::native_r3_quick_access_ports::{
    AccountQuickAccessArea, ParsedHoldingWorkspace, QuickAccessItem, WorkRoleOptionCandidate,
    WorkRoleSelection, WorkspaceScope, account_quick_access_available_ids,
    account_quick_access_available_ids_str, account_quick_access_items,
    account_quick_access_items_str, find_selected_work_role_option,
    parse_account_quick_access_area, parse_holding_workspace, requested_holding_scope,
    safe_return_path, work_role_context_key, work_role_option_href,
    work_role_scope_from_return_path, workspace_base, workspace_href,
};
