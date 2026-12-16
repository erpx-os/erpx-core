import "server-only";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { internalAccessPeople } from "@erpx/people-payroll-server/public/iam-subject-facts";
import { runtimeEnv, holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { companyDirectoryMemberIds, directoryAccounts } from "@erpx/identity-access-server/public/member-directory";
import { canManagePeople, directoryPerson } from "@erpx/people-payroll-server/public/people-directory";
import { organizationPersonLinks } from "@erpx/people-payroll-server/public/organization-person-links";
import { createMemberDirectoryApplication } from "@erpx/organization-server/application/member-directory";

export async function companyMembers(actor: WorkContext) {
  const { write } = await holdingResources(actor.holdingId), env = await runtimeEnv();
  const members = await createMemberDirectoryApplication({ userId: actor.userId, companyId: actor.companyId, branchId: actor.branchId, manager: canManagePeople(actor), beta: Boolean(actor.beta) }, {
    memberIds: (scope, now) => companyDirectoryMemberIds(write, { companyId: scope.companyId, branchId: scope.branchId, includeInactive: scope.manager }, now),
    accounts: ids => directoryAccounts(env.CONTROL_DB, ids),
    personLinks: (companyId, accounts, allowBetaEmailFallback) => organizationPersonLinks(write, companyId, accounts, allowBetaEmailFallback),
  }, { now: () => Date.now() }).read();
  if (!actor.beta && (hasPermission(actor,"people.read") || hasPermission(actor,"people.manage")) && !hasPermission(actor,"iam.read")) {
    const employees = new Set((await internalAccessPeople(write,actor.companyId)).map(p=>p.personId));
    return members.filter(m=>m.personId && employees.has(m.personId));
  }
  return members;
}

export async function memberProfile(actor: WorkContext, personId: string | null) { return personId ? directoryPerson(actor, personId) : null; }
