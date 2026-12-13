import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {accountQuickAccessItems, type AccountQuickAccessArea} from "@erpx/identity-access-server/public/account-quick-access";
import {currentSession} from "@erpx/identity-access-server/public/authorization";
import {callNativeSessionPreference, type QuickAccessChange} from "@erpx/identity-access-server/adapters/native-quick-access";
import {ssoAudienceForHost} from "@erpx/platform-runtime-ui/lib/product-hosts";
import {workspaceChoices} from "@erpx/organization-server/public/workspace-choices";
import {workRoleOptions} from "@erpx/work-projection-server/public/work-role-options";
import {parseHoldingWorkspace,workspaceBase} from "@erpx/work-projection-ui/lib/workspace";
import {safeReturnPath} from "@erpx/platform-shared-ui/lib/access-problem";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { quickAccessPreferenceSchema } from "@erpx/work-projection-server/public/quick-access-preferences";
import { serviceCommandBody } from "@erpx/support-server/public/service-http";

export const dynamic = "force-dynamic";
type Context = { params: Promise<{ area: string }> };
const headers = { "Cache-Control": "private, no-store" };

function areaFrom(value: string): AccountQuickAccessArea {
  if (value === "my-access" || value === "security" || value === "work-role") return value;
  throw new ApiError(404, "NOT_FOUND", "Unknown account area.");
}

/**
 * Scope the picker preference exactly as the rendered pages do, then run the
 * whole read/write on the mounted native session-preferences owner
 * (`callNativeSessionPreference`). There is no TypeScript preference reader
 * or writer: missing native transport configuration fails closed there.
 * Work-role scope is authorized against the workspace named by the safe
 * `from` return path; a non-Holding return path is invalid (422).
 */
async function preference(request: Request, area: AccountQuickAccessArea, change?: QuickAccessChange) {
  const { session, requestHeaders } = await currentSession();
  const host = requestHeaders.get("host") ?? request.headers.get("host");
  if (!host) throw new ApiError(503, "SESSION_PREFERENCE_UNAVAILABLE", "Personal preferences require their native session transaction.");
  let scope: { surface: string; contextKey: string; availableIds: string[] };
  if (area === "work-role") {
    const from = safeReturnPath(new URL(request.url).searchParams.get("from"));
    const parts = from?.split("/").filter(Boolean) ?? [];
    const parsed = parts[0] === "holdings" && parts[1] ? parseHoldingWorkspace(parts[1], parts.slice(2)) : null;
    if (!from || !parsed) throw new ApiError(422, "VALIDATION_FAILED", "Select a current workspace to save your shortcuts.");
    const [{ options }, choices] = await Promise.all([workRoleOptions(parsed.scope), workspaceChoices()]);
    scope = {
      surface: "account-work-role",
      contextKey: workspaceBase(parsed.scope),
      availableIds: accountQuickAccessItems(area, { hasWorkspace: choices.length > 0, hasRoles: options.length > 0 }).map(item => item.id),
    };
  } else {
    const choices = await workspaceChoices();
    scope = {
      surface: area === "my-access" ? "account-my-access" : "account-security",
      contextKey: "account",
      availableIds: accountQuickAccessItems(area, { hasWorkspace: choices.length > 0 }).map(item => item.id),
    };
  }
  const origin = requestHeaders.get("origin") ?? request.headers.get("origin") ?? `https://${host}`;
  return callNativeSessionPreference(host, origin, ssoAudienceForHost(host),
    { userId: session.user.id, sessionId: session.session.id }, scope, change);
}

export async function GET(request: Request, context: Context) {
  try {
    const area = areaFrom((await context.params).area);
    return Response.json(canonicalDestinationLinks({ data: await preference(request,area) }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}

export async function POST(request: Request, context: Context) {
  try {
    const area = areaFrom((await context.params).area);
    const { input, key } = await serviceCommandBody(request);
    const parsed = quickAccessPreferenceSchema.parse(input);
    const saved = await preference(request,area,{...parsed,requestKey:key});
    return Response.json(canonicalDestinationLinks({ data: saved }), { headers });
  } catch (error) {
    return errorResponse(error);
  }
}
