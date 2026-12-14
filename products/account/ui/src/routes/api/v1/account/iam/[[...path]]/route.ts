import {nativeAccountIamMfa,nativeAccountIamPost,nativeAccountIamRead} from "@erpx/identity-access-server/public/native-account-entry";
import {boundedBody} from "@erpx/legal-server/public/legal/body";
import {canonicalDestinationLinks} from "@erpx/work-projection-ui/lib/destination-links";
import {ApiError,errorResponse} from "@erpx/platform-runtime-server/public/http";
import {requestPublicOrigin} from "@erpx/manage-erpx-server/public/public-origin";
import {z} from "zod";

export const dynamic = "force-dynamic";

const AUTH_BODY_LIMIT = 256 * 1024;

function sameOrigin(request: Request) {
  const origin = request.headers.get("origin");
  if (origin && origin !== requestPublicOrigin(request))
    throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use the ERPX application to submit this request.");
}

/** Bounded raw body at the native AUTH_BODY_LIMIT. An oversized body
 * maps to the native router's own error for the branch: the generic 500
 * for dispatched IAM writes (the retained parse-before-dispatch mapping),
 * REQUEST_BODY_TOO_LARGE for the MFA passthrough. */
async function authBody(request: Request, oversized: "internal" | "mfa") {
  try {
    return await boundedBody(request, AUTH_BODY_LIMIT);
  } catch (error) {
    if (error instanceof ApiError && error.code === "BODY_TOO_LARGE") {
      if (oversized === "mfa") throw new ApiError(413, "REQUEST_BODY_TOO_LARGE", "The Account security request is too large.");
      throw new ApiError(500, "INTERNAL_ERROR", "The request could not be completed.");
    }
    throw error;
  }
}

/**
 * Thin native forward for the Account IAM catch-all. The MFA enroll/verify
 * branch stays guard-free here (the native MFA owner authenticates) and
 * its reply passes through verbatim. Every other branch keeps the
 * supplied-origin guard and the bounded parse-before-dispatch order; the
 * native IAM router owns the session, the Account-audience refusal, the
 * security seed, the emergency units and the family revoke. Missing
 * native transport configuration fails closed in the bridge.
 */
async function handle(request: Request, { params }: { params: Promise<{ path?: string[] }> }) {
  const path = ((await params).path ?? []).join("/");
  try {
    if (path === "mfa/enroll" || path === "mfa/verify") {
      const isPost = request.method === "POST";
      const body = isPost ? await authBody(request, "mfa") : undefined;
      return await nativeAccountIamMfa(request, path, isPost ? "POST" : "GET", body);
    }
    sameOrigin(request);
    if (request.method === "GET") {
      return Response.json(
        canonicalDestinationLinks({ data: await nativeAccountIamRead(request, path) }),
        { headers: { "Cache-Control": "no-store" } },
      );
    }
    let input: unknown;
    try {
      input = JSON.parse(new TextDecoder().decode(await authBody(request, "internal")));
    } catch (error) {
      if (error instanceof ApiError) throw error;
      throw new ApiError(500, "INTERNAL_ERROR", "The request could not be completed.");
    }
    if (path === "sessions/revoke") z.object({ id: z.string().min(1) }).parse(input);
    const data = await nativeAccountIamPost(request, path, input, request.headers.get("Idempotency-Key"));
    return Response.json(canonicalDestinationLinks({ data }));
  } catch (error) {
    return errorResponse(error);
  }
}

export { handle as GET, handle as POST };
