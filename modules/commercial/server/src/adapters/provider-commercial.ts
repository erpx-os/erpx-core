import {directHttp,NativeCompanyPackagesError,nativeCompanyPackagesFailure} from './native-company-packages';
import {nativeHoldingConfiguration} from '@erpx/platform-native-sdk/holding-target';
import type {NativeServiceCompanies,NativeServicePackageOverview} from '@erpx/platform-contracts/commercial-service';
import {requestProductOrigin} from '@erpx/platform-runtime-ui/lib/product-hosts';
import "server-only";
import { z } from "zod";
import { currentSession, requirePlatformContext } from "@erpx/identity-access-server/public/authorization";
import { ApiError, errorResponse } from "@erpx/platform-runtime-server/public/http";
import { productHostForHost } from "@erpx/platform-runtime-ui/lib/product-hosts";

const text = z.string().trim().min(3).max(1000);
const previewSchema = z.object({ holdingId: z.string().min(1).max(100), companyId: z.string().min(1).max(100), reason: text, evidence: text }).strict();
const applySchema = z.object({ holdingId: z.string().min(1).max(100), token: z.string().min(1).max(8192), request: z.object({
  companyId: z.string().min(1).max(100), expectedRevision: z.string().regex(/^[a-f0-9]{64}$/),
  idempotencyKey: z.string().regex(/^[A-Za-z0-9_-]{16,128}$/), changes: z.array(z.object({ expectedVersion: z.number().int().nonnegative(), grant: z.object({
    companyId: z.string().min(1).max(100), packageId: z.string().min(1).max(100), packageVersion: z.number().int().positive(), state: z.enum(["active", "draining", "inactive"]),
    startsAt: z.number().int().nonnegative(), endsAt: z.number().int().nonnegative().nullable(), version: z.number().int().positive(), reason: text, evidence: text,
  }).strict() }).strict()).min(1).max(100),
}).strict() }).strict();
const lifecyclePreviewSchema = applySchema.omit({ token: true });

type NativePlatformActor = Readonly<{ assignmentId: string; role: string }>;

function nativePlatformConfiguration() {
  const raw = process.env.ERPX_NATIVE_FIELD_SERVICE_WORKSPACE_CONFIG;
  if (!raw) throw new ApiError(503, "NATIVE_COMMERCIAL_UNAVAILABLE", "The native Commercial package service is unavailable.");
  try {
    return nativeHoldingConfiguration(raw, process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost" ? "contributor" : "public");
  } catch {
    throw new ApiError(503, "NATIVE_COMMERCIAL_CONFIGURATION_INVALID", "The native Commercial package service is unavailable.");
  }
}

/** Exact Platform ingress. Rust verifies the forwarded Account cookie,
 * Platform Commercial authority and Holding/Company scope on every request. */
async function nativePlatformCommercial(
  incoming: Pick<Headers, "get">,
  method: "GET" | "POST",
  path: string,
  body?: string,
  actor?: NativePlatformActor,
): Promise<unknown> {
  const config = nativePlatformConfiguration();
  const host = incoming.get("host");
  if (!host || productHostForHost(host) !== "admin") throw new ApiError(404, "NOT_FOUND", "Not found.");
  const headers = new Headers({ host, accept: "application/json", "cache-control": "no-cache" });
  for (const name of ["cookie", "origin", "content-type", "idempotency-key"]) {
    const value = incoming.get(name);
    if (value === null) continue;
    if (new TextEncoder().encode(value).length > 8192) throw new ApiError(431, "REQUEST_HEADER_TOO_LARGE", "This request header is too large.");
    headers.set(name, value);
  }
  if (actor) {
    headers.set("x-erpx-platform-assignment", actor.assignmentId);
    headers.set("x-erpx-platform-role", actor.role);
  }
  let response: Response;
  try {
    response = await directHttp(method, new URL(path, config.privateBaseUrl), headers, body, AbortSignal.timeout(config.timeoutMs));
  } catch {
    throw new ApiError(503, "NATIVE_COMMERCIAL_UNAVAILABLE", "The native Commercial package service is unavailable.");
  }
  const parsed = await response.json().catch(() => null) as { data?: unknown; error?: { code?: unknown; message?: unknown } } | null;
  if (response.status === 200 && parsed && Object.hasOwn(parsed, "data")) return parsed.data;
  const status = [401, 403, 404, 409, 413, 415, 422, 503].includes(response.status) ? response.status : 502;
  const code = typeof parsed?.error?.code === "string" && /^[A-Z0-9_]{1,100}$/.test(parsed.error.code)
    ? parsed.error.code
    : status === 401 ? "UNAUTHENTICATED" : status === 403 ? "FORBIDDEN" : status === 404 ? "NOT_FOUND" : "NATIVE_COMMERCIAL_UNAVAILABLE";
  const message = typeof parsed?.error?.message === "string" && parsed.error.message.length <= 500
    ? parsed.error.message
    : "The native Commercial package service could not complete this request.";
  throw new ApiError(status, code, message);
}

async function nativePlatformActor(): Promise<NativePlatformActor> {
  const platform = await requirePlatformContext();
  if (!platform.iam?.roleRevision) throw new ApiError(403, "PLATFORM_COMMERCIAL_REQUIRED", "Current Platform Commercial authority is required.");
  return { assignmentId: platform.assignmentId, role: platform.role };
}

export async function providerCommercialOverview() {
  nativePlatformConfiguration();
  const [{ requestHeaders }, actor] = await Promise.all([currentSession(), nativePlatformActor()]);
  return await nativePlatformCommercial(requestHeaders, "GET", "/api/v1/platform/commercial", undefined, actor) as NativeServiceCompanies;
}

export async function providerCompanyPackageOverview(holdingId: string, companyId: string, incoming?: Pick<Headers, "get">): Promise<NativeServicePackageOverview> {
  nativePlatformConfiguration();
  const [{ requestHeaders }, actor] = await Promise.all([currentSession(), nativePlatformActor()]);
  const query = new URLSearchParams({ holdingId, companyId });
  return await nativePlatformCommercial(incoming ?? requestHeaders, "GET", `/api/v1/platform/commercial/packages?${query}`, undefined, actor) as NativeServicePackageOverview;
}

export async function providerCommercialApi(request: Request, path: string[]) {
  const headers = { "Cache-Control": "private, no-store", "Referrer-Policy": "no-referrer", "X-Content-Type-Options": "nosniff" };
  try {
    if(request.method==='GET'&&path.join('/')==='packages'){
      if(productHostForHost(request.headers.get('host'))!=='admin')throw new ApiError(404,'NOT_FOUND','Not found.');
      const query=new URL(request.url).searchParams;
      if(query.getAll('holdingId').length!==1||query.getAll('companyId').length!==1||[...query.keys()].some(k=>!['holdingId','companyId'].includes(k)))throw new ApiError(422,'COMPANY_REQUIRED','Select one Company and Holding.');
      const holdingId=query.get('holdingId')!,companyId=query.get('companyId')!;
      const data=await providerCompanyPackageOverview(holdingId,companyId,request.headers);
      return Response.json({data},{headers});
    }
    const origin = requestProductOrigin("admin",request.headers);
    if (!origin || productHostForHost(request.headers.get("host")) !== "admin") throw new ApiError(404, "NOT_FOUND", "Not found.");
    if (request.method === "GET" && path.length === 0) return Response.json({ data: await nativePlatformCommercial(request.headers,"GET","/api/v1/platform/commercial") }, { headers });
    if (request.method !== "POST") return new Response("Method not allowed", { status: 405, headers: { ...headers, Allow: "GET, POST" } });
    if (request.headers.get("origin") !== origin) throw new ApiError(403, "ORIGIN_FORBIDDEN", "Use ERPX Administration to submit this request.");
    if (request.headers.get("content-type")?.split(";", 1)[0].trim().toLowerCase() !== "application/json") throw new ApiError(415, "JSON_REQUIRED", "Submit a JSON request.");
    const body = await request.text();
    if (body.length > 200_000) throw new ApiError(413, "REQUEST_TOO_LARGE", "This request is too large.");
    let input: unknown;
    try { input = JSON.parse(body); } catch { throw new ApiError(422, "INVALID_JSON", "Submit a valid JSON request."); }
    if (!["legacy-grants/preview", "legacy-grants/apply", "packages/preview", "packages/apply"].includes(path.join("/"))) throw new ApiError(404, "NOT_FOUND", "Not found.");
    await currentSession();
    const apply = path.at(-1) === "apply";
    if (path[0] === "packages") {
      if (apply) {
        const value = applySchema.parse(input);
        if (request.headers.get("Idempotency-Key") !== value.request.idempotencyKey) throw new ApiError(422, "IDEMPOTENCY_KEY_REQUIRED", "Use the reviewed Idempotency-Key.");
        const data = await nativePlatformCommercial(request.headers, "POST", "/api/v1/platform/commercial/package-grants/batches/apply", body);
        return Response.json({ data }, { headers });
      }
      lifecyclePreviewSchema.parse(input);
      const data = await nativePlatformCommercial(request.headers, "POST", "/api/v1/platform/commercial/package-grants/batches/preview", body);
      return Response.json({ data }, { headers });
    }
    if (apply) {
      const value = applySchema.parse(input);
      if (request.headers.get("Idempotency-Key") !== value.request.idempotencyKey) throw new ApiError(422, "IDEMPOTENCY_KEY_REQUIRED", "Use the reviewed Idempotency-Key.");
      const data = await nativePlatformCommercial(request.headers, "POST", "/api/v1/platform/commercial/package-grants/legacy/apply", body);
      return Response.json({ data }, { headers });
    }
    previewSchema.parse(input);
    const data = await nativePlatformCommercial(request.headers, "POST", "/api/v1/platform/commercial/package-grants/legacy/preview", body);
    return Response.json({ data }, { headers });
  } catch (error) {
    if(error instanceof NativeCompanyPackagesError){const failure=nativeCompanyPackagesFailure(error);if(failure)error=new ApiError(failure.status,failure.code,failure.message);}
    if(error instanceof Error&&error.message==="NATIVE_SERVICE_PACKAGE_REQUIRED")error=new ApiError(503,"NATIVE_SERVICE_PACKAGE_REQUIRED","Use the native Service package lifecycle.");
    if (error instanceof Error && error.message.startsWith("UNMAPPED_LEGACY_MODULE:"))
      error = new ApiError(409, "LEGACY_MODULE_REVIEW_REQUIRED", "Legacy module labels do not match the registry. Review the Company baseline before migration.");
    if (error instanceof Error && ["STALE_PACKAGE_BATCH", "STALE_PACKAGE_GRANT", "IDEMPOTENCY_CONFLICT", "PACKAGE_DEPENDENCY_REQUIRED", "PACKAGE_DEPENDENCY_PERIOD_REQUIRED", "PACKAGE_DEPENDENCY_IN_USE", "PACKAGE_DEPENDENCY_PERIOD_CONFLICT", "DRAIN_PACKAGE_FIRST", "PACKAGE_OBLIGATIONS_REMAIN", "PACKAGE_OBLIGATION_SOURCES_REQUIRED"].includes(error.message))
      error = new ApiError(409, error.message, "Company packages changed or dependencies require review. Preview again.");
    if (error instanceof Error && ["UNKNOWN_PACKAGE_VERSION", "INVALID_PACKAGE_STATE", "GRANT_EVIDENCE_REQUIRED", "INVALID_GRANT_PERIOD", "PACKAGE_GRANT_IDENTITY_MISMATCH"].includes(error.message))
      error = new ApiError(422, error.message, "Review the package version, state, period and evidence.");
    const response = errorResponse(error);
    if (response.status >= 500) {
      const code = (error as { code?: unknown })?.code;
      const message = error instanceof Error ? error.message : "";
      // Diagnostics identify a server/SQL failure without logging request
      // bodies, review tokens, database URLs or authentication material.
      console.error(JSON.stringify({ event: "provider_commercial_failed", code:
        typeof code === "string" && /^[A-Z0-9_]{2,80}$/.test(code) ? code : /^[A-Z][A-Z0-9_]{2,100}$/.test(message) ? message : "UNCLASSIFIED" }));
    }
    for (const [key, value] of Object.entries(headers)) response.headers.set(key, value);
    return response;
  }
}
