import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import { randomUUID } from "node:crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { iamMutationGuards } from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import { nativePmsLockFirst } from "./native-pms-read";

export async function assertPmsProviderAuthority(db: SqlDatabase,actor: WorkContext,permission: string) {
  requirePermission(actor,permission);
  const grant=await nativePmsLockFirst('pms_lock_provider_assignment', [actor.assignmentId,actor.userId,actor.role,actor.companyId,Date.now(),Date.now(),actor.branchId,actor.branchId], db);
  if(!grant)throw new ApiError(403,"PMS_ACCESS_CHANGED","Select a current assignment before reviewing.");
  const key=`pms-provider-authority-${randomUUID()}`;
  await executeWithNativeEffects(db, [...workContextGuards(db,actor,key),...iamMutationGuards(db,actor,key),clearWorkflowCommandAssertions(db, key)], {db,companyId:actor.companyId,key,now:Date.now()});
}
