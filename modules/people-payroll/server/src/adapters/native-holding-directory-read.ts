import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { HoldingPeopleDirectory } from "@erpx/organization-server/public/holding-people-directory";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { readNativeHoldingJson } from "./native-holding-read";

const directory = z.strictObject({
  companies: z.array(z.strictObject({ id: z.string(), slug: z.string(), name: z.string() })),
  nodes: z.array(z.strictObject({
    id: z.string(), companyId: z.string(), kind: z.enum(["company", "headquarters", "branch", "department", "team"]),
    slug: z.string(), name: z.string(), parentId: z.string().nullable(), branchId: z.string().nullable(),
  })),
  levels: z.array(z.strictObject({
    id: z.string(), companyId: z.string(), code: z.string(), name: z.string(), number: z.int().nullable(),
  })),
  positions: z.array(z.strictObject({
    id: z.string(), companyId: z.string(), branchId: z.string().nullable(), departmentId: z.string().nullable(),
    title: z.string(), levelId: z.string(), reportsToPositionId: z.string().nullable(), isCeo: z.boolean(),
  })),
  people: z.array(z.strictObject({
    id: z.string(), personId: z.string(), userId: z.string().nullable(), engagementId: z.string(), companyId: z.string(),
    branchId: z.string().nullable(), departmentId: z.string().nullable(), positionId: z.string().nullable(),
    legalName: z.string(), jobTitle: z.string(), workEmail: z.string().nullable(), workPhone: z.string().nullable(),
  })),
});
const envelope = z.strictObject({ data: directory });

function unavailable() {
  return new ApiError(503, "PEOPLE_PAYROLL_HOLDING_DIRECTORY_UNAVAILABLE", "The native People Payroll directory is unavailable.");
}

/** The unpaged directory contract returns the complete Holding graph. */
export async function nativeHoldingDirectory(
  actor: WorkContext, incoming: Pick<Headers, "get">,
): Promise<HoldingPeopleDirectory> {
  const response = await readNativeHoldingJson(actor, incoming, {
    resource: "people-public-directory",
    endpoint: process.env.ERPX_NATIVE_PEOPLE_DIRECTORY_API,
    unavailable,
  });
  const parsed = envelope.safeParse(response);
  if (!parsed.success) throw unavailable();
  return parsed.data.data;
}
