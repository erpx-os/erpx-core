import "server-only";
import {assignmentsProjectionSql} from './read-tail-family-r48';
import {iamMembersProjectionSql} from './read-tail-family-r49';
import {organizationGpoRulesProjectionSql} from './read-tail-family-r50';
import {identitySourceSql} from './native-control-read-plan';
/** Closed owner projections for Platform, Organization and Procurement joins. Original filters, bindings and supplied transactions remain with the caller. Each fragment is planned by its native zero-bind kind. */
export async function platformOwnerProjectionSources() {
  const [assignments, iam_members, organization_gpo_rules, organization_gpo_membership_claims, people_directory_membership_sources, position_gpo_policies] = await Promise.all([
    assignmentsProjectionSql(), iamMembersProjectionSql(), organizationGpoRulesProjectionSql(),
    identitySourceSql('pc_src_gpo_claims'), identitySourceSql('pc_src_pd_memberships'), identitySourceSql('pc_src_position_policies')]);
  return Object.freeze({assignments, iam_members, organization_gpo_membership_claims, organization_gpo_rules, people_directory_membership_sources, position_gpo_policies} as const);
}
