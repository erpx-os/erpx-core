import { nativeEmergencyAccess } from "@erpx/identity-access-server/public/native-recovery";
import { nativeAccountSecurityRead } from "@erpx/identity-access-server/public/native-account-security";
import { currentSession } from "@erpx/identity-access-server/public/authorization";
import { nativeAccountHttp } from "@erpx/identity-access-server/public/native-account-http";
import { nativeSessionList } from "@erpx/identity-access-server/public/native-session-list";
import { requestPublicOrigin } from "@erpx/manage-erpx-server/public/public-origin";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";
import { canonicalDestinationLinks } from "@erpx/work-projection-ui/lib/destination-links";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { z } from "zod";

export const dynamic = "force-dynamic";

function sameOrigin(request: Request) {
  const origin = request.headers.get("origin");
  if (origin && origin !== requestPublicOrigin(request))
    throw new ApiError(
      403,
      "ORIGIN_FORBIDDEN",
      "Use the ERPX application to submit this request.",
    );
}

/**
 * Single-sign-in revoke on the Account audience via the native
 * account_security HTTP owner (`POST /api/v1/account/security`). The fresh
 * seed read supplies the CAS accountKey/revision; the native transaction
 * re-checks fresh MFA, deletes the whole sign-in family, and writes the
 * receipt and audit. A raw session id is not a family handle and cannot be
 * mapped from the seed, so it fails closed instead of falling back to
 * TypeScript writes. Holding-host callers have no Rust client and fail
 * closed with 404 in the handler below.
 */
async function nativeAccountSecurityRevoke(request: Request, id: string) {
  const seed = await nativeAccountSecurityRead(request.headers);
  if (!seed.families.some((family) => family.handle === id))
    throw new ApiError(
      503,
      "ACCOUNT_SESSION_FAMILY_REQUIRED",
      "Reload Account security and revoke this sign-in there.",
    );
  const host = request.headers.get("host")!;
  const headers = new Headers({
    host,
    accept: "application/json",
    "content-type": "application/json",
    "cache-control": "no-cache",
  });
  const cookie = request.headers.get("cookie");
  if (cookie) headers.set("cookie", cookie);
  const origin = request.headers.get("origin");
  if (origin) headers.set("origin", origin);
  const key = request.headers.get("idempotency-key");
  if (key) headers.set("idempotency-key", key);
  const body = JSON.stringify({
    accountKey: seed.accountKey,
    expectedRevision: seed.revision,
    scope: "family",
    family: id,
    reason: "Revoke session from account IAM",
  });
  const response = await nativeAccountHttp(
    new Request(`https://${host}/api/v1/account/security`, {
      method: "POST",
      headers,
      body,
      cache: "no-store",
      redirect: "error",
    }),
  );
  let value: unknown;
  try {
    value = JSON.parse(await response.text());
  } catch {
    value = null;
  }
  if (!response.ok) {
    const record =
      value && typeof value === "object" && !Array.isArray(value)
        ? (value as Record<string, unknown>)
        : undefined;
    const error =
      record?.error && typeof record.error === "object" && !Array.isArray(record.error)
        ? (record.error as Record<string, unknown>)
        : undefined;
    const code =
      typeof error?.code === "string" && /^[A-Z0-9_]{3,80}$/.test(error.code)
        ? error.code
        : "NATIVE_ACCOUNT_SECURITY_UNAVAILABLE";
    const message =
      typeof error?.message === "string" && error.message.length <= 1000
        ? error.message
        : "The Account security request could not be completed.";
    throw new ApiError(response.status, code, message);
  }
  const data =
    value && typeof value === "object" && !Array.isArray(value)
      ? (value as Record<string, unknown>).data
      : undefined;
  const row =
    data && typeof data === "object" && !Array.isArray(data)
      ? (data as Record<string, unknown>)
      : undefined;
  if (
    !row ||
    row.revoked !== true ||
    !Number.isSafeInteger(row.count) ||
    typeof row.reauthenticate !== "boolean"
  )
    throw new ApiError(
      503,
      "NATIVE_ACCOUNT_SECURITY_RESPONSE_INVALID",
      "The Account security response did not match its contract.",
    );
  return { revoked: true };
}

/** Native branches only. The Holding-audience GET MFA probe
 * (`pc_mfa_enabled_probe`) and the Holding-audience sessions/revoke
 * TypeScript writes have no Rust HTTP client, so they fail closed with
 * 404; every other unknown path is also 404. */
async function handle(
  request: Request,
  { params }: { params: Promise<{ path?: string[] }> },
) {
  const path = (await params).path ?? [];
  if (path.join("/") === "mfa/enroll" || path.join("/") === "mfa/verify") {
    // Static logical path from this owned entry, independent of the external
    // Holding namespace. Rust owns authentication, rate/counter and writes.
    const url = new URL(request.url);
    url.pathname = "/api/v1/account/iam/" + path.join("/");
    return nativeAccountHttp(new Request(url, request));
  }
  try {
    sameOrigin(request);
    const { session } = await currentSession();
    const actor = { userId: session.user.id, sessionId: session.session.id };
    const accountAudience =
      productHostForHost(request.headers.get("host")) === "account";
    if (request.method === "GET") {
      if (path.join("/") === "emergency/active")
        return Response.json(
          canonicalDestinationLinks({
            data: await nativeEmergencyAccess.active(request),
          }),
          { headers: { "Cache-Control": "no-store" } },
        );
      if (!accountAudience)
        throw new ApiError(404, "NOT_FOUND", "Not found.");
      return Response.json(
        canonicalDestinationLinks({
          data: {
            mfaEnabled: (await nativeAccountSecurityRead(request.headers))
              .mfaEnabled,
            sessions: await nativeSessionList(
              { userId: actor.userId, holdingId: null },
              request.headers,
            ),
            currentSessionId: actor.sessionId,
          },
        }),
        { headers: { "Cache-Control": "no-store" } },
      );
    }
    const input = await request.json();
    if (path.join("/") === "emergency/activate")
      return Response.json(
        canonicalDestinationLinks({
          data: await nativeEmergencyAccess.activate(
            request,
            request.headers.get("Idempotency-Key") ?? "",
            input,
          ),
        }),
      );
    if (path.join("/") === "emergency/revoke")
      return Response.json(
        canonicalDestinationLinks({
          data: await nativeEmergencyAccess.revoke(
            request,
            request.headers.get("Idempotency-Key") ?? "",
            input,
          ),
        }),
      );
    if (path.join("/") === "sessions/revoke") {
      const id = z.object({ id: z.string().min(1) }).parse(input).id;
      if (!accountAudience)
        throw new ApiError(404, "NOT_FOUND", "Not found.");
      return Response.json(
        canonicalDestinationLinks({
          data: await nativeAccountSecurityRevoke(request, id),
        }),
      );
    }
    throw new ApiError(404, "NOT_FOUND", "Account action not found.");
  } catch (error) {
    return errorResponse(error);
  }
}

export { handle as GET, handle as POST };
