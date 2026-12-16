import "server-only";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { canManagePeople, directoryOptions, personAccess } from "@erpx/people-payroll-server/public/people-directory";
import { staffSettings } from "@erpx/operations-server/public/staff-settings";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {organizationOverview} from '@erpx/organization-server/public/organization';
import { memberProfile } from "@erpx/organization-server/public/member-directory";
import { createMemberProfileViewApplication } from "@erpx/organization-server/application/member-profile-view";
import { nativeOrgAll } from "./native-organization-owner-write";
import type { MemberLevelHistory, MemberProfileReference } from "@erpx/organization-server/domain/member-profile-view";

async function memberProfileLevelHistory(write: SqlDatabase, companyId: string, engagementId: string | number): Promise<MemberLevelHistory[]> {
  return nativeOrgAll<MemberLevelHistory>(write, companyId, 'member_profile_level_history', [engagementId]);
}

export async function memberProfileDetails(actor: WorkContext, member: MemberProfileReference) {
  let write: SqlDatabase;
  return createMemberProfileViewApplication({
    profile: memberProfile,
    settings: async scope => {
      write = (await holdingResources(scope.holdingId)).write;
      return staffSettings(write, scope);
    },
    canManagePeople,
    access: personAccess,
    levelHistory: engagementId => memberProfileLevelHistory(write, actor.companyId, engagementId),
    nodes: directoryOptions,
    organization: scope => organizationOverview(write, scope),
    hasPermission,
  }).read(actor, member);
}
