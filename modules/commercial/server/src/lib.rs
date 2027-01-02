// Tier1 t1-commercial staged lib.rs (join file; see manifest.json join_points).
// Layer shims below are temporary compatibility for the move-only staging:
// they preserve crate::domain/application/adapters and public facades byte-for-byte.
// A later lane may rewrite internal crate:: refs to feature paths and retire shims.
mod capability;
mod native_lane_37;
mod native_read;
mod owner_read;
mod owner_write;
mod packages;
mod platform_overview;
mod plugins;
mod purchases;
mod subscriptions;
mod usage;
mod wave2;

pub(crate) mod domain {
    pub use crate::capability::domain_capability_decision as capability_decision;
    pub use crate::packages::domain_collation as collation;
    pub use crate::packages::domain_company_access as company_access;
    pub use crate::plugins::domain_company_plugins as company_plugins;
    pub use crate::packages::domain_legacy_lease as legacy_lease;
    pub use crate::packages::domain_legacy_packages as legacy_packages;
    pub use crate::owner_read::domain_owner_read as owner_read;
    pub use crate::owner_write::domain_owner_write as owner_write;
    pub use crate::packages::domain_package_obligations as package_obligations;
    pub use crate::packages::domain_packages as packages;
    pub use crate::purchases::domain_purchase_wire_revision as purchase_wire_revision;
    pub use crate::subscriptions::domain_subscriptions as subscriptions;
    pub use crate::usage::domain_usage_projection as usage_projection;
    pub use crate::usage::domain_usage_scope as usage_scope;
    pub use crate::wave2::domain_wave2 as wave2;
}

pub(crate) mod application {
    pub use crate::capability::application_capability_decision as capability_decision;
    pub use crate::packages::application_grant_batches as grant_batches;
    pub use crate::packages::application_grant_commands as grant_commands;
    pub use crate::owner_write::application_owner_write as owner_write;
    pub use crate::purchases::application_purchases as purchases;
    pub use crate::subscriptions::application_subscriptions as subscriptions;
    pub use crate::wave2::application_wave2 as wave2;
    pub use crate::packages::application_asset_package_mode as asset_package_mode;
    pub use crate::usage::application_usage_projection as usage_projection;
}

pub(crate) mod adapters {
    pub use crate::capability::adapters_capability_decision_postgres as capability_decision_postgres;
    pub use crate::capability::adapters_people_purchase_controls as people_purchase_controls;
    pub use crate::packages::adapters_company_packages_http as company_packages_http;
    pub use crate::plugins::adapters_company_plugins as company_plugins;
    pub use crate::plugins::adapters_github_plugin_catalogue as github_plugin_catalogue;
    pub use crate::packages::adapters_package_catalogue as package_catalogue;
    pub use crate::packages::adapters_package_grants_http as package_grants_http;
    pub use crate::packages::adapters_package_obligations as package_obligations;
    pub use crate::packages::adapters_package_review as package_review;
    pub use crate::packages::adapters_postgres_grant_commands as postgres_grant_commands;
    pub use crate::purchases::adapters_postgres_purchases as postgres_purchases;
    pub use crate::subscriptions::adapters_subscription_sources as subscription_sources;
    pub use crate::purchases::adapters_canonical_purchase_write as canonical_purchase_write;
    pub use crate::purchases::adapters_purchased_capability_sql as purchased_capability_sql;
    pub use crate::purchases::adapters_purchase_command_boundary as purchase_command_boundary;
    pub use crate::purchases::adapters_postgres_purchase_after as postgres_purchase_after;
    pub use crate::purchases::adapters_purchase_shadow_read as purchase_shadow_read;
    pub use crate::purchases::adapters_purchase_pre_command as purchase_pre_command;
    pub use crate::purchases::adapters_portal_purchase as portal_purchase;
    pub use crate::owner_write::adapters_owner_write_http as owner_write_http;
    pub use crate::owner_write::adapters_owner_write_postgres as owner_write_postgres;
    pub use crate::owner_write::adapters_owner_write_execute as owner_write_execute;
    pub use crate::wave2::adapters_wave2_http as wave2_http;
    pub use crate::wave2::adapters_wave2_postgres as wave2_postgres;
    pub(crate) use crate::native_lane_37 as native_lane_37;
    pub use crate::native_read::adapters_native_read as native_read;
    pub use crate::owner_read::adapters_owner_read_execute as owner_read_execute;
    pub use crate::platform_overview::adapters_platform_overview as platform_overview;
    pub use crate::usage::adapters_usage_projection as usage_projection;
    pub use crate::usage::adapters_usage_report as usage_report;
}

pub mod public {
    pub use crate::capability::public_capability_decision as capability_decision;
    pub use crate::capability::public_people_purchase_controls as people_purchase_controls;
    pub use crate::plugins::public_company_plugins as company_plugins;
    pub use crate::packages::public_package_obligations as package_obligations;
    pub use crate::packages::public_package_review as package_review;
    pub use crate::purchases::public_purchases as purchases;
    pub use crate::subscriptions::public_subscriptions as subscriptions;
    pub use crate::purchases::public_canonical_purchase_write as canonical_purchase_write;
    pub use crate::purchases::public_purchase_after as purchase_after;
    pub use crate::purchases::public_purchase_command_boundary as purchase_command_boundary;
    pub use crate::purchases::public_purchase_shadow_read as purchase_shadow_read;
    pub use crate::purchases::public_purchase_pre_command as purchase_pre_command;
    pub use crate::packages::public_asset_package_mode as asset_package_mode;
    pub use crate::purchases::public_portal_purchase as portal_purchase;
    pub use crate::owner_read::public_owner_read as owner_read;
    pub use crate::owner_read::public_owner_read_http as owner_read_http;
    pub use crate::owner_write::public_owner_write as owner_write;
    pub use crate::owner_write::public_owner_write_execute as owner_write_execute;
    pub use crate::owner_write::public_owner_write_http as owner_write_http;
    pub use crate::wave2::public_wave2 as wave2;
    pub use crate::wave2::public_wave2_http as wave2_http;
    pub use crate::native_read::public_native_read as native_read;
    pub use crate::native_read::adapters_native_read::{BoundPlan, ReadScope, bind};
    pub use crate::owner_read::public_owner_read_execute as owner_read_execute;
    pub use crate::native_lane_37::public_native_lane_37 as native_lane_37;
    pub use crate::platform_overview::public_platform_overview as platform_overview;
    pub use crate::usage::public_usage_projection as usage_projection;
    pub use crate::usage::public_usage_report as usage_report;
}
