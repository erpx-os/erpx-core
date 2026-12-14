import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {nativeAccountQuickAccess} from "@erpx/identity-access-server/public/native-account-entry";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { quickAccessPreferenceSchema } from "@erpx/work-projection-server/public/quick-access-preferences";
import { serviceCommandBody } from "@erpx/support-server/public/service-http";

export const dynamic = "force-dynamic";
type Context = { params: Promise<{ area: string }> };
const headers = { "Cache-Control": "private, no-store" };

function areaFrom(value: string) {
  if (value === "my-access" || value === "security" || value === "work-role") return value;
  throw new ApiError(404, "NOT_FOUND", "Unknown account area.");
}

/**
 * Thin native forward. The route keeps the area check, the
 * `serviceCommandBody` origin/key/body guards and the strict preference
 * schema; the native quick-access owner resolves the session and the
 * workspace/work-role scope for `from` and runs the preference
 * read/transaction. There is no TypeScript scope computation or fallback:
 * missing native transport configuration fails closed in the bridge.
 */
export async function GET(request: Request, context: Context) {
  try {
    const area = areaFrom((await context.params).area);
    const from = new URL(request.url).searchParams.get("from");
    return Response.json(canonicalDestinationLinks({ data: await nativeAccountQuickAccess(request,area,{from}) }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}

export async function POST(request: Request, context: Context) {
  try {
    const area = areaFrom((await context.params).area);
    const { input, key } = await serviceCommandBody(request);
    const parsed = quickAccessPreferenceSchema.parse(input);
    const from = new URL(request.url).searchParams.get("from");
    const saved = await nativeAccountQuickAccess(request,area,{from,change:{...parsed,requestKey:key}});
    return Response.json(canonicalDestinationLinks({ data: saved }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}
