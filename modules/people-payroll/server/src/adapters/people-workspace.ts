import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { archivedPeopleDirectory } from "@erpx/organization-server/public/holding-people-directory";
import { organizationAccessData } from "@erpx/organization-server/public/organization-access";
import { measureReadPhase } from "@erpx/platform-runtime-server/public/runtime/read-metrics";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { createPeopleWorkspaceApplication } from "@erpx/people-payroll-server/application/people-workspace";
import { peoplePurchaseControls } from "@erpx/people-payroll-server/adapters/people-purchases";
import { nativeHoldingDirectory } from "./native-holding-directory-read";
import { organizationAccessNativeFirst } from "./native-organization-access";

export async function peopleWorkspaceData(
  actor: WorkContext, query: { status?: string }, incoming: Pick<Headers, "get">,
  readDirectory = nativeHoldingDirectory,
) {
  let resources: Awaited<ReturnType<typeof holdingResources>>;
  const application = createPeopleWorkspaceApplication({
    directory: actor => measureReadPhase("people.directory", () => readDirectory(actor, incoming)),
    archived: actor => measureReadPhase("people.archived", () => archivedPeopleDirectory(actor)),
    prepare: async actor => { resources = await holdingResources(actor.holdingId); },
    arrangement: actor => measureReadPhase("people.arrangement", () =>
      organizationAccessNativeFirst(actor, async () => organizationAccessData(resources.write, actor), { request: async () => incoming })),
  });
  const data = await application.peopleWorkspaceData(actor, query);
  return { ...data, purchases: await peoplePurchaseControls(actor, resources!.write) };
}
