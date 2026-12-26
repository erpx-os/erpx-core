//! Organization structural facts are not authorization evidence.
pub use crate::adapters::business_acceptance::{
    CompanyBusinessAcceptance, PgCompanyBusinessAcceptanceReader, lock_business_acceptance_sources,
};
pub use crate::adapters::postgres_authority_seats::{
    CurrentOrganizationSalesAuthorityBoundary, PgOrganizationAuthorityReader,
    inspect_organization_sales_authority_boundary, lock_organization_authority_sources,
    require_organization_authority_sources_held,
};
pub use crate::adapters::postgres_hierarchy::PgOrganizationReader;
pub use crate::adapters::postgres_hierarchy::lock_hierarchy_sources;
pub use crate::application::hierarchy::{
    OrganizationReadFuture, OrganizationReadPort, read_company_context, resolve_holding_address,
    resolve_workspace,
};
pub use crate::domain::authority_seats::HrAuthoritySeat;
pub use crate::domain::hierarchy::{
    CompanyContext, HierarchyLineage, HoldingAddressQuery, NodeKind, NodeStatus, OrganizationNode,
    WorkspaceRouteQuery, company_context,
};

pub mod journal_flow_department;
pub mod native_r3_business_readiness;

pub mod field_service_agreement;

pub mod commercial_companies;
pub mod company_business_acceptance_work;
pub mod department_override_work;
pub mod department_step_eligible;
pub mod field_service_workspace;

pub mod pms_source_branch;

pub mod organization_nodes;
pub mod organization_work;

pub mod organization_setup;
pub mod organization_setup_http;

pub mod member_profile;
pub mod member_profile_view;
pub mod organization_owner_write;
pub mod organization_plan_execute;
/// Legacy lease composition planners: the org lock/read kinds the legacy
/// lease freezes and reads, with their internal plan accessors.
pub use crate::adapters::organization_owner_write::{
    ORG_LOCK_LEGACY_AUTHORITY, ORG_READ_HR_TRANSITION_DEADLINE,
    ORG_READ_SYSTEM_COMMERCIAL_COMPANIES, sql_for, unbound_read_supported,
    unbound_statement_supported,
};
pub mod organization_access;
pub mod pos_issuer;
pub mod position;
pub mod position_moves;
pub mod records_request_department_head;
pub mod rfq_request_scope;
pub mod roster;
pub mod staff_department_route;
pub mod staff_settings_org;

/// Minimal Organization picker facts for the native routine editor.
pub mod routine_editor_staff {
    pub use crate::adapters::routine_editor_staff::{
        RoutineEditorDepartmentFact, RoutineEditorLevelFact, routine_editor_departments,
        routine_editor_levels,
    };
}

/// Organization Pg facts mirrored for the People Core composition ports.
pub mod people_core_facts {
    pub use crate::adapters::people_core_facts::{
        leave_defaults, organization_overview, organization_overview_windowed,
    };
}

/// Organization Pg ports for people-payroll HR settings
/// (`leave_defaults`, `organization`, `directory_options`).
pub mod hr_settings_ports {
    pub use crate::adapters::hr_settings_ports::{
        PgHrSettingsDirectoryOptions, PgHrSettingsLeaveDefaults, PgHrSettingsOrganization,
        SQL_PEOPLE_DIRECTORY_NODES_PG,
    };
}

/// Organization-owned placement port composed into native People commands.
pub mod people_staff_placement {
    pub use crate::adapters::people_staff_placement::{
        StaffPlacementRequest, apply_staff_placement, into_business,
    };
}
/// Front company facts (`frontCompanyFacts` brand/slug legs).
pub mod front_company_facts;
/// Workspace choices (`workspaceChoices` / `workspaceChoicesForAssignment`).
pub mod workspace_choices {
    pub use crate::adapters::workspace_choices::{
        FrontActiveCompanyRow, FrontCompanyBrandRow, PgWorkspaceChoices,
    };
    pub use crate::domain::workspace_choices::{
        AssignmentRow, BrandFact, ChoiceAssignment, HoldingIdentity, NodeRow, filter_assignments,
        workspace_choice,
    };
}
pub mod native_acceptance_read;
pub mod native_default_pay;
pub mod native_draft_read;
pub mod native_lane_23;
pub mod native_lane_24;
pub mod native_spending_template;

pub use crate::adapters::native_holding_address_http::{
    HoldingAddressTarget, holding_address_router,
};
pub mod authority_flow_preview;
pub mod authority_overview;
pub mod authority_writes;
pub mod native_r3_authority;
