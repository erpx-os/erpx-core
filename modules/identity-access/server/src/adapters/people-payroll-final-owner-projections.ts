import 'server-only';
import {assignmentsProjectionSourceSql} from './read-tail-family-r48';
import {iamMembersProjectionSourceSql} from './read-tail-family-r49';
import {organizationGpoRulesProjectionSourceSql} from './read-tail-family-r50';
import {iamIdentitiesProjectionSourceSql,peopleDirectoryOperationsProjectionSourceSql} from './read-tail-family-r37';
import {identitySourceSql} from './native-control-read-plan';
/** Fixed explicit-column owning projections; retains the consumer's supplied statement snapshot. Each fragment is planned by its native zero-bind kind. */
export async function peoplePayrollFinalOwnerProjections(){
  const [iamRoles,iamRoleRevisions,positionJobs] = await Promise.all([
    identitySourceSql('pc_src_iam_roles'), identitySourceSql('pc_src_iam_role_revisions'), identitySourceSql('pc_src_position_jobs')]);
  const [calendarLifecycle, directoryFactsMembers, directoryFactsIdentities, execAssignmentsA, execAssignmentsR, execAssignments, execAssignmentsJoin, gpoMembers, gpoIdentities, orgPersonLinks, gpoRulesJoin, pdOperations, profileWork, pdRepository] = await Promise.all([
    peopleDirectoryOperationsProjectionSourceSql('FROM', 'o'),
    iamMembersProjectionSourceSql('JOIN', 'm'),
    iamIdentitiesProjectionSourceSql('FROM', 'i'),
    assignmentsProjectionSourceSql('FROM', 'a'),
    assignmentsProjectionSourceSql('FROM', 'r'),
    assignmentsProjectionSourceSql('FROM', 'assignments'),
    assignmentsProjectionSourceSql('JOIN', 'a'),
    iamMembersProjectionSourceSql('FROM', 'm'),
    iamIdentitiesProjectionSourceSql('JOIN', 'i'),
    iamMembersProjectionSourceSql('FROM', 'm'),
    organizationGpoRulesProjectionSourceSql('JOIN', 'r'),
    peopleDirectoryOperationsProjectionSourceSql('FROM', 'people_directory_operations'),
    iamMembersProjectionSourceSql('FROM', 'm'),
    iamMembersProjectionSourceSql('FROM', 'm')]);
  return {
  "calendar_lifecycle_facts_people_directory_operations_o_from": calendarLifecycle,
  "directory_operation_facts_iam_members_m_join": directoryFactsMembers,
  "directory_operation_facts_iam_identities_i_from": directoryFactsIdentities,
  "executive_report_sources_assignments_a_from": execAssignmentsA,
  "executive_report_sources_assignments_r_from": execAssignmentsR,
  "executive_report_sources_assignments_from": execAssignments,
  "executive_report_sources_assignments_a_join": execAssignmentsJoin,
  "executive_report_sources_iam_roles_r_from": `FROM (${iamRoles}) r`,
  "executive_report_sources_iam_role_revisions_rv_join": `JOIN (${iamRoleRevisions}) rv`,
  "gpo_sources_iam_members_m_from": gpoMembers,
  "gpo_sources_iam_identities_i_join": gpoIdentities,
  "organization_person_links_iam_members_m_from": orgPersonLinks,
  "people_lifecycle_position_gpo_jobs_j_from": `FROM (${positionJobs}) j`,
  "people_lifecycle_organization_gpo_rules_r_join": gpoRulesJoin,
  "people_lifecycle_people_directory_operations_from": pdOperations,
  "profile_work_iam_members_m_from": profileWork,
  "people_directory_repository_iam_members_m_from": pdRepository
} as const;}
