import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { requireWorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../../../../runtime/server/src/public/runtime";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import { calendarCommand } from "@erpx/work-projection-server/public/calendar/index";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { calendarProductActionAllowed } from "@erpx/platform-runtime-ui/lib/product-api-policy";
export const dynamic = "force-dynamic";
type Context = { params: Promise<{ holdingSlug: string; path?: string[] }> };
export async function GET(_request: Request, _context: Context) {
  return errorResponse(new ApiError(404, "NOT_FOUND", "Calendar resource not found."));
}
export async function POST(request: Request, context: Context) {
  try {
    const origin = request.headers.get("origin");
    if (origin && origin !== requestPublicOrigin(request))
      throw new ApiError(
        403,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
      );
    const key = request.headers.get("Idempotency-Key");
    if (!key)
      throw new ApiError(
        422,
        "IDEMPOTENCY_KEY_REQUIRED",
        "Idempotency-Key is required.",
      );
    const actor = await requireWorkContext((await context.params).holdingSlug);
    let input: unknown;
    try {
      input = await request.json();
    } catch {
      throw new ApiError(
        422,
        "INVALID_JSON",
        "Request body must be valid JSON.",
      );
    }
    if (!calendarProductActionAllowed(productHostForHost(request.headers.get("host")), input && typeof input === "object" && "action" in input ? input.action : undefined))
      throw new ApiError(404, "NOT_FOUND", "This Calendar action is unavailable on this product.");
    const resource = (await context.params).path?.[0];
    const prefix =
      resource === "appointments"
        ? "appointment."
        : resource === "announcements"
          ? "announcement."
          : resource === "tasks"
            ? "task."
            : resource === "shifts"
              ? "shift."
            : null;
    if (
      prefix &&
      (!input ||
        typeof input !== "object" ||
        !("action" in input) ||
        typeof input.action !== "string" ||
        !input.action.startsWith(prefix))
    )
      throw new ApiError(
        422,
        "INVALID_CALENDAR_ACTION",
        "Use an action for this calendar resource.",
      );
    // Native-served via the gateway (OC754): the announcement,
    // appointment, task and shift TS branches are deleted
    // fail-closed here.
    const action =
      input && typeof input === "object" && "action" in input && typeof input.action === "string"
        ? input.action
        : undefined;
    if (
      action &&
      (action.startsWith("appointment.") ||
        action.startsWith("announcement.") ||
        action.startsWith("task.") ||
        action === "shift.reschedule")
    )
      throw new ApiError(404, "NOT_FOUND", "Calendar resource not found.");
    const { write } = await holdingResources(actor.holdingId);
    return Response.json(canonicalDestinationLinks({
      data: await calendarCommand(write as PostgresDatabase, actor, input, key),
    }));
  } catch (e) {
    return errorResponse(e);
  }
}
