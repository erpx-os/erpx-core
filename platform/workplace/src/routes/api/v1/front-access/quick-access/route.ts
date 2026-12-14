import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { z } from "zod";
import { boundedBody } from "@erpx/legal-server/public/legal/body";
import { nativeFrontQuickAccess } from "@erpx/identity-access-server/public/native-account-entry";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";

export const dynamic = "force-dynamic";

const headers = { "Cache-Control": "private, no-store" };
const inputSchema = z.object({
  pinnedIds: z.array(z.string().min(1).max(200)).max(6).nullable(),
  expectedVersion: z.number().int().nonnegative(),
});

/**
 * Thin native forward. The route keeps the exact-origin guard (a missing
 * Origin fails), the non-empty key guard, the 256 KB body bound and the
 * preference schema (duplicate pins allowed, unlike account
 * quick-access); the native Front owner resolves the app from the
 * registered Host and runs the session, company scope and preference
 * transaction. An unregistered Host keeps the exact picker-unavailable
 * 404; missing transport configuration fails closed in the bridge.
 */
export async function GET(request: Request) {
  try {
    return Response.json(canonicalDestinationLinks({ data: await nativeFrontQuickAccess(request) }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}

export async function POST(request: Request) {
  try {
    if (request.headers.get("origin") !== requestPublicOrigin(request))
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const requestKey = request.headers.get("Idempotency-Key");
    if (!requestKey) throw new ApiError(422, "IDEMPOTENCY_KEY_REQUIRED", "An Idempotency-Key is required.");
    let raw: unknown;
    try {
      raw = JSON.parse(new TextDecoder().decode(await boundedBody(request, 256 * 1024)));
    } catch (error) {
      if (error instanceof SyntaxError) throw new ApiError(422, "INVALID_JSON", "Invalid JSON.");
      throw error;
    }
    const input = inputSchema.parse(raw);
    const preference = await nativeFrontQuickAccess(request, {...input, requestKey});
    return Response.json(canonicalDestinationLinks({ data: preference }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}
