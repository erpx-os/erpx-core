import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import { randomUUID } from "node:crypto";
import { NextResponse } from "next/server";
import { z } from "zod";
import { requireManageErpxContext, requirePlatformContext } from "@erpx/identity-access-server/public/authorization";
import { sessionFromRequest } from "@erpx/identity-access-server/public/account-session";
import { nativeProviderContextRead, nativeProviderContextSelect } from "@erpx/identity-access-server/public/provider-context-native";
import { requestProductOrigin, ssoAudienceForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";

const schema = z.object({ assignmentId: z.string().min(1).max(128) });

async function providerActor(request: Request) {
  const host = request.headers.get("host");
  const audience = ssoAudienceForHost(host);
  const session = await sessionFromRequest(request);
  if (!session) throw new ApiError(401, "SIGN_IN_REQUIRED", "Sign in again to continue.");
  return {
    userId: session.user.id,
    sessionId: session.session.id,
    audience: audience ?? undefined,
    publicHost: host ?? undefined,
    origin: (audience ? requestProductOrigin(audience, request.headers) : null) ?? (host ? `https://${host}` : undefined),
  };
}

export async function GET() {
  try {
    const actor = await requirePlatformContext();
    return NextResponse.json(canonicalDestinationLinks({ data: { userId: actor.userId, assignmentId: actor.assignmentId } }), { headers: { "Cache-Control": "private, no-store" } });
  } catch (error) { return errorResponse(error); }
}

export async function POST(request: Request) {
  try {
    const { platform: actor } = await requireManageErpxContext();
    const parsed = schema.safeParse(await request.json());
    if (!parsed.success)
      throw new ApiError(422, "VALIDATION_FAILED", "Choose a valid Platform role.");
    if (!actor.assignments.some((assignment) => assignment.id === parsed.data.assignmentId))
      throw new ApiError(403, "ASSIGNMENT_UNAVAILABLE", "That Platform assignment is unavailable.");
    const origin = request.headers.get("origin");
    if (origin && origin !== new URL(request.url).origin)
      throw new ApiError(403, "ORIGIN_FORBIDDEN", "Choose a Platform role from the current Administration application.");
    const actor = await providerActor(request);
    const seed = await nativeProviderContextRead(actor);
    const choice = seed.choices.find((item) => item.id === parsed.data.assignmentId);
    if (!choice) throw new ApiError(403, "ASSIGNMENT_UNAVAILABLE", "That Platform assignment is unavailable.");
    const selected = await nativeProviderContextSelect(actor, {
      accountKey: seed.accountKey,
      expectedContext: seed.contextKey,
      expectedRevision: seed.revision,
      assignmentId: choice.id,
      choiceVersion: choice.version,
    }, randomUUID(), true);
    const response = NextResponse.json(canonicalDestinationLinks({ data: { id: choice.id, role: choice.label } }));
    response.cookies.set("erpx_assignment_platform", selected.selectedId, {
      httpOnly: true,
      sameSite: "lax",
      secure: new URL(request.url).protocol === "https:",
      path: "/",
      maxAge: 60 * 60 * 12,
      priority: "high",
    });
    return response;
  } catch (error) {
    return errorResponse(error);
  }
}
