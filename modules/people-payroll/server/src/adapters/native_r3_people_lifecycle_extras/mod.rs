//! Native R3 owner slice for the remaining people template and
//! lifecycle write family: holding templates
//! (`POST .../people/templates/{publish,preview,adopt}`), access
//! packages (`POST .../people/lifecycle/packages/{preview,draft,publish}`),
//! position package bind (`POST .../people/lifecycle/position/{preview,bind}`),
//! lifecycle access request (`POST .../people/lifecycle/cases/{id}/request-access`)
//! and final-pay preparation (`POST .../people/lifecycle/tasks/{id}/final-pay`).
//! Owner reads, one-transaction staged commits and the workflow
//! ledger live here; the Identity-Access template attributes,
//! IAM grant/review envelope, fresh-MFA gate, lifecycle readiness
//! preview and Thai statutory pack selection stay composition
//! ports. No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    BindOutcome, ExtrasFuture, ExtrasPorts, ExtrasReads, ExtrasUnit, FreshMfaPort, GrantPlan,
    IamReviewPort, LifecycleReadinessPort, Readiness, RequestAccessPlan, TemplateAttributesPort,
    ThaiPackPort, adopt_template, bind_position_package, prepare_final_pay, preview_package,
    preview_template, publish_template, request_access, save_package,
};
pub use domain::{
    AdoptInput, AdoptResult, AttrRow, BindInput, BindPerson, BindPreviewResult, BindResult,
    CaseRow, EngagementRow, ExtrasActor, FinalPayInput, FinalPayResult, FinalPayTaskRow,
    ImpactPerson, ImpactPosition, PackageCurrent, PackageDefinition, PackageInput,
    PackagePreviewResult, PolicyGrant, PublishInput, PublishResult, PublishedPackageRow,
    RequestAccessResult, SavePackageResult, SettingsRow, TemplateDefinition, TemplateField,
    TemplateRow, ThaiPackRow, WindowsPolicy, adopt_input_json, bind_input_json, bind_token,
    configuration_invalid, dyn_message, err, field_config_json, final_pay_input_json, invalid,
    package_command_input_json, package_computers, package_definition_json, package_input_json,
    package_preview_token, parse_adopt, parse_bind, parse_expected_version, parse_final_pay,
    parse_package_definition, parse_package_input, parse_publish, parse_template_definition,
    people_changed, permission_required, publish_input_json, quoted, request_hash, require_holding,
    require_package_gate, require_permission, sha256_hex, template_definition_json, template_stamp,
    unavailable, valid_slug, visible,
};
pub use http::{ExtrasTarget, router_with_extras_ports, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_COUNTRY_PACK, GUARD_ENGAGEMENT_PAY_GROUP, GUARD_ONE_FINAL_PAY,
    GUARD_TASK_VERSION, PgLifecycleExtras, SQL_ADOPTION_RECORD, SQL_BIND_PACKAGE, SQL_BIND_PEOPLE,
    SQL_BIND_TASKS, SQL_CASE, SQL_CASE_LOCK, SQL_CASE_VERSION, SQL_CONNECTION_PROBE,
    SQL_ENGAGEMENT, SQL_FINAL_EVENT, SQL_FINAL_PREP, SQL_FINAL_RUN, SQL_FINAL_TASK,
    SQL_GRANT_INSERT, SQL_GROUP_LIFECYCLE, SQL_GROUP_PROBE, SQL_IMPACT_PEOPLE,
    SQL_IMPACT_POSITIONS, SQL_IMPACT_SNAPSHOTS, SQL_LIFECYCLE_OUTBOX, SQL_LINKED_ACCOUNTS,
    SQL_NODE_ACTIVE, SQL_PACKAGE_CURRENT, SQL_PACKAGE_LOCK, SQL_PACKAGE_POSITION_REVISION,
    SQL_PACKAGE_REVISION, SQL_PACKAGE_UPSERT, SQL_POSITION_LOCK, SQL_POSITION_VERSION_STEP,
    SQL_PUBLISHED_PACKAGE, SQL_REPLAY, SQL_REVIEWS_PROBE, SQL_REVISION_DEF, SQL_ROLE_REVISION,
    SQL_SETTINGS, SQL_SETTINGS_LOCK, SQL_SETTINGS_UPSERT, SQL_TEMPLATE, SQL_TEMPLATE_INSERT,
    SQL_TEMPLATE_LOCK, SQL_TEMPLATE_UPDATE,
};

#[cfg(test)]
mod tests {
    use super::domain::parse_package_input;
    use serde_json::json;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(
            parse_package_input(&json!({
                "expectedVersion": 0, "reason": "Access recipe",
                "definition": {
                    "name": "Engineer", "account": "local",
                    "grants": [], "groupIds": [], "tasks": []
                }
            }))
            .is_ok()
        );
    }
}
