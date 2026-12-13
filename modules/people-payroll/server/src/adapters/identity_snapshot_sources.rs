//! Native-owned identity snapshot sources (identity-snapshot-sources).
//! Exact bytes live in `identity-snapshot-sources.json`, bound with `include_str!`;
//! the TypeScript snapshot adapter carries no statement token for these five
//! inline JOIN literals and keeps its export shape and key order.
pub const IDENTITY_SNAPSHOT_SOURCES_JSON: &str = include_str!("identity-snapshot-sources.json");

#[derive(serde::Deserialize)]
struct IdentitySnapshotSources {
    #[serde(rename = "directoryOperationsPeopleAppliedPackagesApJoin")]
    directory_operations_people_applied_packages_ap_join: String,
    #[serde(rename = "operationsOperationsExceptionsFactsHrEngagementsHJoin")]
    operations_operations_exceptions_facts_hr_engagements_h_join: String,
    #[serde(rename = "peopleLifecycleFactsPeopleProvisionOperationsOpJoin")]
    people_lifecycle_facts_people_provision_operations_op_join: String,
    #[serde(rename = "positionGpoHrPeoplePersonJoin")]
    position_gpo_hr_people_person_join: String,
    #[serde(rename = "userManagementPeoplePackageRevisionsPrJoin")]
    user_management_people_package_revisions_pr_join: String,
}

static SOURCES: std::sync::OnceLock<IdentitySnapshotSources> = std::sync::OnceLock::new();
fn sources() -> &'static IdentitySnapshotSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(IDENTITY_SNAPSHOT_SOURCES_JSON)
            .expect("identity snapshot sources SQL contract must be valid JSON")
    })
}
pub fn directory_operations_people_applied_packages_ap_join() -> &'static str {
    &sources().directory_operations_people_applied_packages_ap_join
}
pub fn operations_operations_exceptions_facts_hr_engagements_h_join() -> &'static str {
    &sources().operations_operations_exceptions_facts_hr_engagements_h_join
}
pub fn people_lifecycle_facts_people_provision_operations_op_join() -> &'static str {
    &sources().people_lifecycle_facts_people_provision_operations_op_join
}
pub fn position_gpo_hr_people_person_join() -> &'static str {
    &sources().position_gpo_hr_people_person_join
}
pub fn user_management_people_package_revisions_pr_join() -> &'static str {
    &sources().user_management_people_package_revisions_pr_join
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_the_contract_values() {
        let parsed: serde_json::Value =
            serde_json::from_str(IDENTITY_SNAPSHOT_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            directory_operations_people_applied_packages_ap_join(),
            parsed["directoryOperationsPeopleAppliedPackagesApJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(
            directory_operations_people_applied_packages_ap_join().len(),
            292
        );
        assert_eq!(
            operations_operations_exceptions_facts_hr_engagements_h_join(),
            parsed["operationsOperationsExceptionsFactsHrEngagementsHJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(
            operations_operations_exceptions_facts_hr_engagements_h_join().len(),
            335
        );
        assert_eq!(
            people_lifecycle_facts_people_provision_operations_op_join(),
            parsed["peopleLifecycleFactsPeopleProvisionOperationsOpJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(
            people_lifecycle_facts_people_provision_operations_op_join().len(),
            230
        );
        assert_eq!(
            position_gpo_hr_people_person_join(),
            parsed["positionGpoHrPeoplePersonJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(position_gpo_hr_people_person_join().len(), 240);
        assert_eq!(
            user_management_people_package_revisions_pr_join(),
            parsed["userManagementPeoplePackageRevisionsPrJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(
            user_management_people_package_revisions_pr_join().len(),
            127
        );
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("identity-snapshot-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
    }
}
