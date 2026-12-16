import {hasPermission} from "@erpx/platform-contracts/permissions";import type {WorkContext} from '@erpx/identity-access-server/public/authorization';import type {HoldingPeopleDirectory,archivedPeopleDirectory} from '@erpx/organization-server/public/holding-people-directory';import type {organizationAccessData} from '@erpx/organization-server/public/organization-access';
export interface PeopleWorkspacePorts{directory(actor:WorkContext):Promise<HoldingPeopleDirectory>;archived(actor:WorkContext):ReturnType<typeof archivedPeopleDirectory>;prepare(actor:WorkContext):Promise<void>;arrangement(actor:WorkContext):ReturnType<typeof organizationAccessData>;}
export function createPeopleWorkspaceApplication(ports:PeopleWorkspacePorts){/** Public graph stays complete for search/counts; HR sections follow the opened view. */
async function peopleWorkspaceData(actor: WorkContext, query: { status?: string } = {}) {
  const canManage = hasPermission(actor, "people.manage");
  const canManageStructure = canManage && hasPermission(actor, "organization.manage")
    && actor.assignmentScope === "holding" && actor.scope.kind === "holding"
    && !actor.branchId && !actor.departmentId;
  const [directory, archivedPeople] = await Promise.all([
    ports.directory(actor),
    canManage && query.status === "archived"
      ? ports.archived(actor) : Promise.resolve([]),
  ]);
  await ports.prepare(actor);
  const accessOrganization = canManageStructure
    ? await ports.arrangement(actor) : null;
  return { directory, archivedPeople, accessOrganization, canManage, canManageStructure };
}
return {peopleWorkspaceData};}
