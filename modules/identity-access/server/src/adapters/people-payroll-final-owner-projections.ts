import 'server-only';
import {assignmentsProjectionSourceSql} from './read-tail-family-r48';
import {iamMembersProjectionSourceSql} from './read-tail-family-r49';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. */
export function peoplePayrollFinalOwnerProjections(){return {
  "calendar_lifecycle_facts_people_directory_operations_o_from": "FROM (SELECT \"id\",\"company_id\",\"connection_id\",\"connection_version\",\"state_version\",\"version\",\"status\",\"definition\",\"evidence\",\"review_id\",\"created_by\",\"assignment_id\",\"created_at\",\"updated_at\",\"attempts\",\"next_attempt_at\",\"last_error\",\"result\",\"approval_mode\",\"mfa_session_id\",\"steps\",\"provision_id\" FROM people_directory_operations) o",
  "directory_operation_facts_iam_members_m_join": iamMembersProjectionSourceSql('JOIN', 'm'),
  "directory_operation_facts_iam_identities_i_from": "FROM (SELECT \"id\",\"company_id\",\"connection_id\",\"external_id\",\"username\",\"name\",\"email\",\"enabled\",\"groups_json\",\"observed_at\",\"user_id\",\"person_id\" FROM iam_identities) i",
  "executive_report_sources_assignments_a_from": assignmentsProjectionSourceSql('FROM', 'a'),
  "executive_report_sources_assignments_r_from": assignmentsProjectionSourceSql('FROM', 'r'),
  "executive_report_sources_assignments_from": assignmentsProjectionSourceSql('FROM', 'assignments'),
  "executive_report_sources_assignments_a_join": assignmentsProjectionSourceSql('JOIN', 'a'),
  "executive_report_sources_iam_roles_r_from": "FROM (SELECT \"company_id\",\"id\",\"name\",\"built_in\",\"published_revision\",\"status\" FROM iam_roles) r",
  "executive_report_sources_iam_role_revisions_rv_join": "JOIN (SELECT \"company_id\",\"role_id\",\"revision\",\"permissions_json\",\"grantable_json\",\"scopes_json\",\"created_by\",\"created_at\" FROM iam_role_revisions) rv",
  "gpo_sources_iam_members_m_from": iamMembersProjectionSourceSql('FROM', 'm'),
  "gpo_sources_iam_identities_i_join": "JOIN (SELECT \"id\",\"company_id\",\"connection_id\",\"external_id\",\"username\",\"name\",\"email\",\"enabled\",\"groups_json\",\"observed_at\",\"user_id\",\"person_id\" FROM iam_identities) i",
  "organization_person_links_iam_members_m_from": iamMembersProjectionSourceSql('FROM', 'm'),
  "people_lifecycle_position_gpo_jobs_j_from": "FROM (SELECT \"id\",\"company_id\",\"position_id\",\"person_id\",\"revision\",\"engagement_version\",\"connection_id\",\"gpo_id\",\"filter_group_id\",\"computer_target_ou_id\",\"desired_action\",\"status\",\"version\",\"attempts\",\"last_error\",\"directory_observed_at\",\"endpoint_observed_at\",\"created_at\",\"updated_at\",\"engagement_id\",\"account_id\",\"rule_id\",\"source_id\" FROM position_gpo_jobs) j",
  "people_lifecycle_organization_gpo_rules_r_join": "JOIN (SELECT \"id\",\"company_id\",\"target_kind\",\"target_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"active\",\"directory_config_status\",\"directory_config_error\",\"legacy_position_id\",\"last_actor_id\",\"last_reason\",\"updated_at\" FROM organization_gpo_rules) r",
  "people_lifecycle_people_directory_operations_from": "FROM (SELECT \"id\",\"company_id\",\"connection_id\",\"connection_version\",\"state_version\",\"version\",\"status\",\"definition\",\"evidence\",\"review_id\",\"created_by\",\"assignment_id\",\"created_at\",\"updated_at\",\"attempts\",\"next_attempt_at\",\"last_error\",\"result\",\"approval_mode\",\"mfa_session_id\",\"steps\",\"provision_id\" FROM people_directory_operations) people_directory_operations",
  "profile_work_iam_members_m_from": iamMembersProjectionSourceSql('FROM', 'm'),
  "people_directory_repository_iam_members_m_from": iamMembersProjectionSourceSql('FROM', 'm')
} as const;}
