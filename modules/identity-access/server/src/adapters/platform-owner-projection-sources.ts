import "server-only";
import {assignmentsProjectionSql} from './read-tail-family-r48';
import {iamMembersProjectionSql} from './read-tail-family-r49';
import {organizationGpoRulesProjectionSql} from './read-tail-family-r50';
/** Closed owner projections for Platform, Organization and Procurement joins. Original filters, bindings and supplied transactions remain with the caller. */
export const platformOwnerProjectionSources = Object.freeze({
  assignments: assignmentsProjectionSql,
  iam_members: iamMembersProjectionSql,
  organization_gpo_membership_claims: "SELECT \"connection_id\",\"group_id\",\"member_id\",\"source_id\",\"rule_id\",\"company_id\",\"position_id\",\"engagement_id\",\"person_id\",\"revision\",\"engagement_version\",\"gpo_id\",\"computer_target_ou_id\" FROM organization_gpo_membership_claims",
  organization_gpo_rules: organizationGpoRulesProjectionSql,
  people_directory_membership_sources: "SELECT \"connection_id\",\"group_id\",\"member_id\",\"source_id\",\"application_id\",\"created_at\" FROM people_directory_membership_sources",
  position_gpo_policies: "SELECT \"company_id\",\"position_id\",\"version\",\"revision\",\"connection_id\",\"gpo_id\",\"user_filter_group_id\",\"computer_target_ou_id\",\"directory_config_status\",\"directory_config_error\",\"updated_at\" FROM position_gpo_policies",
} as const);
