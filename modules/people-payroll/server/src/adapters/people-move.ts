import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { organizationAccessData } from "@erpx/organization-server/public/organization-access";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { BusinessRuleError } from "@erpx/platform-shared-server/index";
import { createPeopleMoveApplication } from "@erpx/people-payroll-server/application/people-move";
import { nativeHoldingDirectory } from "./native-holding-directory-read";
import { organizationAccessNativeFirst } from "./native-organization-access";

export { validatePeopleMoveTarget } from "@erpx/people-payroll-server/domain/people-move";
export type {PeopleMoveKind} from "@erpx/people-payroll-server/domain/people-move";

export async function loadPeopleMove(
  actor: WorkContext, kind: unknown, id: unknown, incoming: Pick<Headers, "get">,
  readDirectory = nativeHoldingDirectory,
) {
  try {
    const application = createPeopleMoveApplication({
      authorize: requirePermission,
      directory: actor => readDirectory(actor, incoming),
      arrangement: actor => organizationAccessNativeFirst(actor, async () =>
        organizationAccessData((await holdingResources(actor.holdingId)).write, actor), { request: async () => incoming }),
    });
    return await application.loadPeopleMove(actor, kind, id);
  } catch (error) {
    if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message);
    throw error;
  }
}
