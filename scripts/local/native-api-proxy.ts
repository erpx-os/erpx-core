import { request as httpRequest, type IncomingHttpHeaders, type IncomingMessage, type ServerResponse } from "node:http";
import type { DirectHoldingResource, HoldingNativeWorkspace, ShellPreference } from "./native-cutover-routes";

/** Development-only direct transport to the native owner service. No business
 * logic: the gateway preserves Host/cookies and streams the request. */
export function nativeApiBase(environment: NodeJS.ProcessEnv): URL | undefined {
  const raw = environment.ERPX_DEV_NATIVE_API;
  if (raw === undefined || raw === "") return undefined;
  let base: URL;
  try { base = new URL(raw); } catch { throw new Error("INVALID_DEV_NATIVE_API"); }
  if (base.protocol !== "http:" || !["127.0.0.1", "localhost"].includes(base.hostname) || base.pathname !== "/" || base.search !== "") throw new Error("INVALID_DEV_NATIVE_API");
  return base;
}

export function readinessPath(url: string): boolean {
  return url.split("?", 1)[0] === "/api/ready";
}

/** Stripe deliveries carry no ERPX cookie; the beta webhook is verified by
 * HMAC in the owner, never by session context. */
export function isBetaStripeWebhookPath(url: string, method?: string, host?: string): boolean {
  return method === "POST" && host === "admin.jesadakorn.com" && url.split("?", 1)[0] === "/api/v1/stripe/webhook";
}

export function isShellBundlePath(url: string): boolean {
  const path = url.split("?", 1)[0];
  return path === "/dom" || path === "/blitz" || path.startsWith("/dom/") || path.startsWith("/blitz/");
}

const PMS_RECORD_KINDS = new Set(["pms_record", "pms_entry", "pms_hotel_sources", "pms_hotel_record"]);
const PMS_SEGMENT_FORBIDDEN = /[\p{Cc}\p{White_Space}]/u;
const PMS_SEGMENT_EDGE = /[\p{White_Space}\u200e\u200f]/u;
function pmsRecordSegment(segment: string | undefined): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  const chars = [...segment];
  return chars.length <= 100
    && !PMS_SEGMENT_FORBIDDEN.test(segment)
    && !PMS_SEGMENT_EDGE.test(chars[0]!)
    && !PMS_SEGMENT_EDGE.test(chars[chars.length - 1]!)
    && !segment.includes("/")
    && !segment.includes("\\")
    && !segment.includes("%");
}
export function pmsRecordPathSlug(url: string): string | null {
  const parts = url.split("?", 1)[0]!.split("/").slice(1);
  if (parts[0] !== "front" || !pmsRecordSegment(parts[1]) || !pmsRecordSegment(parts[2]) || parts[3] !== "pms") return null;
  const rest = parts.slice(4);
  let tail: string[];
  if (rest[0] === "housekeeping") tail = rest;
  else if (rest[0] === "holding" && rest[1] === "housekeeping") tail = rest.slice(1);
  else if (rest[0] === "departments" && rest[2] === "housekeeping" && pmsRecordSegment(rest[1])) tail = rest.slice(2);
  else return null;
  return tail.length === 5 && tail[1] === "records" && PMS_RECORD_KINDS.has(tail[2]!)
    && pmsRecordSegment(tail[3]) && tail[4] === "overview" ? parts[1]! : null;
}
export function isPmsRecordShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && pmsRecordPathSlug(url) === holdingSlug;
}

const SUPPORT_KINDS = new Set(["ticket", "desk", "case", "incident", "session", "portal"]);
const SUPPORT_SEGMENT_FORBIDDEN = /[\p{Cc}\p{White_Space}]/u;
const SUPPORT_SEGMENT_EDGE = /[\p{White_Space}\u200e\u200f]/u;
function supportSegment(segment: string | undefined, max: number): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  const chars = [...segment];
  return chars.length <= max
    && !SUPPORT_SEGMENT_FORBIDDEN.test(segment)
    && !SUPPORT_SEGMENT_EDGE.test(chars[0]!)
    && !SUPPORT_SEGMENT_EDGE.test(chars[chars.length - 1]!)
    && !segment.includes("/")
    && !segment.includes("\\")
    && !segment.includes("%");
}
export function supportPathSlug(url: string): string | null {
  const parts = url.split("?", 1)[0]!.split("/").slice(1);
  if (parts[0] !== "support" || !supportSegment(parts[1], 100)) return null;
  if (parts.length === 2 || (parts.length === 3 && parts[2] === "")) return parts[1]!;
  if (parts.length === 3 && parts[2] === "desk-new") return parts[1]!;
  return parts.length === 4 && SUPPORT_KINDS.has(parts[2]!)
    && supportSegment(parts[3], 200) ? parts[1]! : null;
}
export function isSupportShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && supportPathSlug(url) === holdingSlug;
}

const ASSETS_REGISTER_ID = /^[A-Za-z0-9\-_.:]+$/;
function assetsRegisterSlug(segment: string | undefined): boolean {
  return !!segment && segment.length <= 128 && /^[a-z0-9_-]+$/.test(segment);
}
function assetsRegisterId(segment: string | undefined): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  return [...segment].length <= 180 && ASSETS_REGISTER_ID.test(segment);
}
export function assetsRegisterPathSlug(url: string): string | null {
  const parts = url.split("?", 1)[0]!.split("/").slice(1);
  if (parts[0] !== "holdings" || !assetsRegisterSlug(parts[1])) return null;
  let index = 2;
  if (parts[index] === "@record") index += 1;
  const tail = parts.slice(index);
  const register = tail[0] === "services" && tail[1] === "assets" && tail[2] === "register";
  if (!register) return null;
  if (tail.length === 3 && index === 2) return parts[1]!;
  if (tail.length === 4 && assetsRegisterId(tail[3])) return parts[1]!;
  return tail.length === 5 && tail[4] === "overview" && assetsRegisterId(tail[3]) ? parts[1]! : null;
}
export function isAssetsRegisterShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && assetsRegisterPathSlug(url) === holdingSlug;
}

const LEGAL_RECORD_KINDS = new Set(["request", "matter", "contract", "obligation", "compliance", "license", "corporate", "ip", "privacy", "counsel", "template", "rule"]);
const LEGAL_RECORD_SECTIONS = new Set(["documents", "activity"]);
const LEGAL_RECORD_SEGMENT_FORBIDDEN = /[\p{Cc}\p{White_Space}]/u;
const LEGAL_RECORD_SEGMENT_EDGE = /[\p{White_Space}\u200e\u200f]/u;
function legalHoldingSlug(segment: string | undefined): boolean {
  return !!segment && segment.length <= 128 && /^[a-z0-9_-]+$/.test(segment);
}
function legalRecordSegment(segment: string | undefined, max: number): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  const chars = [...segment];
  return chars.length <= max
    && !LEGAL_RECORD_SEGMENT_FORBIDDEN.test(segment)
    && !LEGAL_RECORD_SEGMENT_EDGE.test(chars[0]!)
    && !LEGAL_RECORD_SEGMENT_EDGE.test(chars[chars.length - 1]!)
    && !segment.includes("/")
    && !segment.includes("\\")
    && !segment.includes("%");
}
function legalRecordQueryOk(query: string, section: string): boolean {
  let found: string | null = null;
  for (const pair of query.split("&")) {
    if (pair === "") continue;
    const separator = pair.indexOf("=");
    const rawName = separator === -1 ? pair : pair.slice(0, separator);
    let name: string;
    try { name = decodeURIComponent(rawName); } catch { return false; }
    if (name !== "section" && name !== "recordSection") continue;
    if (found !== null) return false;
    let value: string;
    try { value = decodeURIComponent(separator === -1 ? "" : pair.slice(separator + 1)); } catch { return false; }
    if (value === "") return false;
    found = value;
  }
  return found === null || found === section;
}
export function legalRecordPathSlug(url: string): string | null {
  const queryStart = url.indexOf("?");
  const parts = (queryStart === -1 ? url : url.slice(0, queryStart)).split("/").slice(1);
  let slug: string | undefined;
  let kind: string | undefined;
  let recordId: string | undefined;
  let section: string | undefined;
  if (parts[0] === "legal") {
    if (parts.length !== 5) return null;
    slug = parts[1];
    kind = parts[2];
    recordId = parts[3];
    section = parts[4];
  } else if (parts[0] === "holdings") {
    slug = parts[1];
    const rest = parts.slice(2);
    const servicesAt = rest.findIndex((segment, index) => segment === "services" && rest[index + 1] === "legal");
    if (servicesAt < 0) return null;
    const scope = rest.slice(0, servicesAt);
    const scopeCore = scope[scope.length - 1] === "@record" ? scope.slice(0, -1) : scope;
    const scopeValid = scopeCore.length === 0
      || (scopeCore.length === 2 && scopeCore[0] === "branches" && legalRecordSegment(scopeCore[1], 200))
      || (scopeCore.length === 2 && scopeCore[0] === "departments" && legalRecordSegment(scopeCore[1], 200))
      || (scopeCore.length === 4 && scopeCore[0] === "branches" && scopeCore[2] === "departments"
        && legalRecordSegment(scopeCore[1], 200) && legalRecordSegment(scopeCore[3], 200));
    if (!scopeValid) return null;
    const tail = rest.slice(servicesAt + 2);
    if (tail.length !== 3) return null;
    kind = tail[0];
    recordId = tail[1];
    section = tail[2];
  } else {
    return null;
  }
  if (!legalHoldingSlug(slug) || !LEGAL_RECORD_KINDS.has(kind!) || !legalRecordSegment(recordId, 200) || !LEGAL_RECORD_SECTIONS.has(section!)) return null;
  if (queryStart !== -1 && !legalRecordQueryOk(url.slice(queryStart + 1), section!)) return null;
  return slug!;
}
export function isLegalRecordShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && legalRecordPathSlug(url) === holdingSlug;
}

function customerPortalSlug(segment: string | undefined): boolean {
  return !!segment && segment !== "tickets" && segment !== "enroll" && segment.length <= 128 && /^[a-z0-9_-]+$/.test(segment);
}
export function customerPortalPathSlug(url: string): string | null {
  const parts = url.split("?", 1)[0]!.split("/").slice(1);
  return parts.length === 2 && parts[0] === "customer-portal" && customerPortalSlug(parts[1]) ? parts[1]! : null;
}
export function isCustomerPortalShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && customerPortalPathSlug(url) === holdingSlug;
}

const PROJECTS_RECORD_SECTIONS = new Set(["overview", "tasks", "structure", "actuals", "handoff", "documents"]);
const PROJECTS_TYPED_SECTIONS = new Set(["wbs", "milestones", "members", "graph"]);
const PROJECTS_WORKER_ID = /^[A-Za-z0-9\-_.:]+$/;
function projectsPageSlug(segment: string | undefined): boolean {
  return !!segment && segment.length <= 128 && /^[a-z0-9_-]+$/.test(segment);
}
function projectsProjectId(segment: string | undefined): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  return segment.trim() === segment && [...segment].length <= 100 && !segment.includes("%") && !segment.includes("/") && !segment.includes("\\") && !/[\p{Cc}\p{White_Space}]/u.test(segment);
}
function projectsWorkerId(segment: string | undefined): boolean {
  if (!segment || segment === "." || segment === "..") return false;
  return segment.length <= 180 && PROJECTS_WORKER_ID.test(segment);
}
function projectsSectionQuery(query: string | null, pathSection: string | null, requireAbsent: boolean): boolean {
  if (query === null) return true;
  let found: string | null = null;
  for (const pair of query.split("&")) {
    if (pair === "") continue;
    const separator = pair.indexOf("=");
    const rawName = separator === -1 ? pair : pair.slice(0, separator);
    let name: string;
    try { name = decodeURIComponent(rawName); } catch { return false; }
    if (name !== "recordSection") continue;
    if (found !== null) return false;
    let value: string;
    try { value = decodeURIComponent(separator === -1 ? "" : pair.slice(separator + 1)); } catch { return false; }
    if (value === "" || !PROJECTS_RECORD_SECTIONS.has(value)) return false;
    found = value;
  }
  if (requireAbsent) return found === null;
  return found === null || pathSection === null || found === pathSection;
}
function projectsWorkerQuery(query: string | null, pathPerson: string | null): boolean {
  if (query === null) return true;
  let accountSeen = false;
  let personSeen = false;
  let queryPerson: string | null = null;
  for (const pair of query.split("&")) {
    if (pair === "") continue;
    const separator = pair.indexOf("=");
    const rawName = separator === -1 ? pair : pair.slice(0, separator);
    let name: string;
    try { name = decodeURIComponent(rawName); } catch { return false; }
    if (name !== "accountId" && name !== "personId") continue;
    if (name === "accountId" && accountSeen) return false;
    if (name === "personId" && personSeen) return false;
    let value: string;
    try { value = decodeURIComponent(separator === -1 ? "" : pair.slice(separator + 1)); } catch { return false; }
    if (!projectsWorkerId(value)) return false;
    if (name === "accountId") accountSeen = true; else { personSeen = true; queryPerson = value; }
  }
  return pathPerson === null || queryPerson === null || queryPerson === pathPerson;
}
export function projectsPagePathSlug(url: string): string | null {
  const queryStart = url.indexOf("?");
  const query = queryStart === -1 ? null : url.slice(queryStart + 1);
  const parts = (queryStart === -1 ? url : url.slice(0, queryStart)).split("/").slice(1);
  if (parts[0] !== "holdings" || !projectsPageSlug(parts[1])) return null;
  let index = 2;
  if (parts[index] === "branches") {
    if (!projectsPageSlug(parts[index + 1])) return null;
    index += 2;
    if (parts[index] === "departments") {
      if (!projectsPageSlug(parts[index + 1])) return null;
      index += 2;
    }
  } else if (parts[index] === "departments") {
    if (!projectsPageSlug(parts[index + 1])) return null;
    index += 2;
  }
  if (parts[index] === "@record") index += 1;
  if (parts[index] !== "projects-routines") return null;
  const tail = parts.slice(index + 1);
  const slug = parts[1]!;
  if (tail.length === 0 || (tail.length === 1 && tail[0] === "projects")) return slug;
  if (tail[0] !== "projects") return null;
  const rest = tail.slice(1);
  if (rest[0] === "settings" && rest.length === 1) return projectsWorkerQuery(query, null) ? slug : null;
  if (rest[0] === "settings" && rest.length === 2 && rest[1] === "workers") return projectsWorkerQuery(query, null) ? slug : null;
  if (rest[0] === "settings" && rest.length === 3 && rest[1] === "workers" && projectsWorkerId(rest[2])) return projectsWorkerQuery(query, rest[2]!) ? slug : null;
  if (rest[0] === "settings" || !projectsProjectId(rest[0])) return null;
  if (rest.length === 1) return projectsSectionQuery(query, null, false) ? slug : null;
  if (rest.length === 2 && PROJECTS_RECORD_SECTIONS.has(rest[1]!)) return projectsSectionQuery(query, rest[1]!, false) ? slug : null;
  if (rest.length === 2 && PROJECTS_TYPED_SECTIONS.has(rest[1]!)) return projectsSectionQuery(query, null, true) ? slug : null;
  if (rest.length === 3 && rest[1] === "tasks" && rest[2] === "new") return projectsSectionQuery(query, null, true) ? slug : null;
  return null;
}
export function isProjectsPageShellPath(url: string, holdingSlug: string | null | undefined): boolean {
  return !!holdingSlug && projectsPagePathSlug(url) === holdingSlug;
}

export function respondToShellBundleMethod(res: ServerResponse, method: string | undefined): boolean {
  if (method === "GET" || method === "HEAD") return false;
  res.writeHead(405, { Allow: "GET, HEAD", "Cache-Control": "private, no-store" });
  res.end();
  return true;
}

/** The Rust listener accepts readiness only on its loopback authority. */
export async function proxyOperatorReadiness(
  base: URL,
  method: string | undefined,
  response: ServerResponse,
) {
  const allow = "GET, HEAD, OPTIONS";
  if (method === "OPTIONS") {
    response.writeHead(204, { Allow: allow });
    response.end();
    return;
  }
  if (method !== "GET" && method !== "HEAD") {
    response.writeHead(405, { Allow: allow });
    response.end();
    return;
  }
  const target = new URL("/internal/operator-readiness", base);
  target.hostname = "127.0.0.1";
  let status = 503;
  try {
    const upstream = await fetch(target, {
      method,
      redirect: "error",
      signal: AbortSignal.timeout(5000),
    });
    await upstream.body?.cancel();
    if (upstream.status === 200) status = 200;
  } catch {
    status = 503;
  }
  response.writeHead(status, { "Cache-Control": "no-store", "Content-Type": "application/json" });
  response.end(method === "HEAD" ? undefined : JSON.stringify({ status: status === 200 ? "ready" : "unavailable" }));
}

export async function proxyShellBundle(options: { base: URL; req: IncomingMessage; res: ServerResponse; url?: string }): Promise<void> {
  const { base, req, res } = options;
  const url = options.url ?? req.url ?? "/";
  await new Promise<void>(done => {
    const upstream = httpRequest({
      host: base.hostname,
      port: Number(base.port || 80),
      method: req.method,
      path: url,
      headers: stripInternalHeaders(req.headers),
    }, response => {
      res.writeHead(response.statusCode ?? 502, response.headers);
      response.pipe(res);
      response.once("end", done);
      response.once("error", () => { res.destroy(); done(); });
    });
    upstream.once("error", () => {
      if (res.headersSent) res.destroy();
      else {
        res.writeHead(502, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "private, no-store" });
        res.end("Bad Gateway\n");
      }
      done();
    });
    req.once("aborted", () => upstream.destroy());
    res.once("close", () => { if (!res.writableFinished) upstream.destroy(); });
    upstream.end();
  });
}

function matchesNativeTemplate(template: string, path: string): boolean {
  if (!template.startsWith("/api/")) return false;
  const pattern = template.split("/");
  const segments = path.split("/");
  return pattern.length === segments.length && pattern.every((part, index) => {
    const segment = segments[index]!;
    if (!/^\{[A-Za-z_][A-Za-z0-9_]*\}$/.test(part)) return part === segment;
    try {
      const decoded = decodeURIComponent(segment);
      return !!decoded && decoded !== "." && decoded !== ".." && !/[/\\]/.test(decoded);
    } catch { return false; }
  });
}

export function nativeApiPath(environment: Readonly<Record<string, string | undefined>>, url: string, host?: string, method?: string): boolean {
  const path = url.split("?")[0];
  return (environment.ERPX_DEV_NATIVE_PATHS ?? "").split(",").filter(Boolean).some(entry => {
    const fields = entry.split("|");
    if (fields.length === 3) {
      const [entryHost, entryMethod, template] = fields;
      return !!entryHost && entryHost === host && !!entryMethod && entryMethod === method && matchesNativeTemplate(template!, path);
    }
    if (fields.length > 3) return false;
    const separator = entry.indexOf("|");
    const entryHost = separator < 0 ? undefined : entry.slice(0, separator);
    const prefix = separator < 0 ? entry : entry.slice(separator + 1);
    if (entryHost !== undefined && entryHost !== host) return false;
    return path === prefix || path.startsWith(prefix.endsWith("/") ? prefix : prefix + "/");
  });
}

export function isPlatformBillingForecastPath(url: string): boolean {
  return url.split("?", 1)[0] === "/api/v1/platform/billing/forecast";
}

export function nativeApiRewrite(environment: NodeJS.ProcessEnv, url: string, host?: string, method?: string): string {
  if (host !== undefined && method !== undefined) {
    const path = url.split("?")[0]!;
    const registered = (environment.ERPX_DEV_NATIVE_PATHS ?? "").split(",").filter(Boolean).some(entry => {
      const fields = entry.split("|");
      return fields.length === 3 && fields[0] === host && fields[1] === method && matchesNativeTemplate(fields[2]!, path);
    });
    if (registered) return url;
  }
  for (const entry of (environment.ERPX_DEV_NATIVE_REWRITES ?? "").split(",").filter(Boolean)) {
    const [from, to] = entry.split("=");
    if (from && to && url.includes(from)) return url.replace(from, to);
  }
  return url;
}

export type MarketingPublicRoute = { slug: string; formId: string; query: boolean };

const marketingSlugPattern = /^[a-z0-9_-]{1,128}$/;
const marketingFormPattern = /^[A-Za-z0-9_.:-]{1,200}$/;

/** Extract the anonymous public-form URL `/api/public/marketing/{slug}/{formId}`.
 * Segments are percent-decoded for validation; undecodable or dot segments
 * stay raw so the bounded-id checks below reject them with the owner codes. */
export function marketingPublicRoute(url: string): MarketingPublicRoute | undefined {
  const match = /^\/api\/public\/marketing\/([^/]+)\/([^/]+)$/.exec(url.split("?")[0]!);
  if (!match) return undefined;
  const decode = (value: string) => {
    try { return decodeURIComponent(value); } catch { return value; }
  };
  const slug = decode(match[1]!);
  const formId = decode(match[2]!);
  if (slug === "." || slug === ".." || formId === "." || formId === "..") return undefined;
  return { slug, formId, query: url.includes("?") };
}

/** Anonymous ingress parity with the retired Forms public route, then straight
 * to the native owner routes. The browser-facing checks keep the route's
 * order and codes (ids/query, origin, content type, key, edge IP, body cap);
 * host/origin are translated to the registered Holding target the native
 * routers key on, the edge IP becomes `x-erpx-public-ip`, and `versioned`
 * is injected because the native wire envelope requires it while anonymous
 * clients never send it. No session context is read or forwarded. */
export async function proxyNativeMarketingPublic(options: {
  base: URL | undefined;
  req: IncomingMessage;
  res: ServerResponse;
  route: MarketingPublicRoute;
  host: string | undefined;
  arrivingOrigin: string;
  versioned: boolean;
}): Promise<void> {
  const { base, req, res, route, host } = options;
  const invalidForm = () => nativeApiError(res, 422, "MARKETING_PUBLIC_FORM_INVALID", "Use a bounded public form id.");
  const invalidSubmission = () => nativeApiError(res, 422, "MARKETING_PUBLIC_SUBMISSION_INVALID", "Use one bounded public form submission.");
  if (!marketingSlugPattern.test(route.slug) || !marketingFormPattern.test(route.formId)) {
    if (req.method === "POST") return invalidSubmission();
    return invalidForm();
  }
  // Parity with route.ts POST: any query string fails closed before origin.
  // GET keeps the route's query-ignoring behaviour; the forward drops it.
  if (req.method === "POST" && route.query) return invalidSubmission();
  let ip = "local";
  if (req.method === "POST") {
    if (req.headers.origin !== options.arrivingOrigin)
      return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the form website.");
    if (req.headers["content-type"]?.split(";")[0]?.trim().toLowerCase() !== "application/json")
      return nativeApiError(res, 415, "CONTENT_TYPE_UNSUPPORTED", "Use form submission JSON.");
    const key = req.headers["idempotency-key"];
    if (typeof key !== "string" || !/^[A-Za-z0-9:_.-]{8,180}$/.test(key))
      return nativeApiError(res, 422, "COMMAND_KEY_REQUIRED", "Idempotency-Key is required.");
    const cfIp = req.headers["cf-connecting-ip"];
    ip = cfIp === undefined ? "local" : String(cfIp).trim();
    if (!ip || ip.length > 200 || /[\s,\u0000-\u001f\u007f-\u009f]/.test(ip))
      return invalidSubmission();
  }
  if (!host) return nativeApiError(res, 404, "NOT_FOUND", "Not found.");
  if (!base) {
    if (req.method === "POST")
      return nativeApiError(res, 503, "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE", "The native Marketing public submission service is unavailable.");
    return nativeApiError(res, 503, "MARKETING_PUBLIC_FORM_UNAVAILABLE", "The native Marketing form service is unavailable.");
  }
  let payload: Buffer | undefined;
  if (req.method === "POST") {
    const chunks: Buffer[] = [];
    let size = 0;
    let overflow = false;
    for await (const chunk of req) {
      const buffer = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk as string);
      size += buffer.length;
      if (size > 32768) overflow = true;
      else if (!overflow) chunks.push(buffer);
    }
    if (overflow) return nativeApiError(res, 413, "BODY_TOO_LARGE", "Form submission is too large.");
    payload = Buffer.concat(chunks);
    try {
      const parsed: unknown = JSON.parse(payload.toString("utf8"));
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed))
        payload = Buffer.from(JSON.stringify({ ...(parsed as Record<string, unknown>), versioned: options.versioned }));
    } catch { /* forward verbatim: the native owner owns INVALID_JSON */ }
  }
  const suffix = req.method === "POST" ? "submissions" : "presentation";
  const path = `/api/v1/holdings/${encodeURIComponent(route.slug)}/marketing/public-forms/${encodeURIComponent(route.formId)}/${suffix}`;
  const headers: IncomingHttpHeaders = {
    ...stripInternalHeaders(req.headers),
    host,
    "x-erpx-api-transport": "public",
    ...(req.method === "POST" ? { origin: `https://${host}`, "x-erpx-public-ip": ip, "content-length": String(payload!.length) } : {}),
  };
  delete headers.cookie;
  delete headers["transfer-encoding"];
  if (req.method !== "POST") delete headers.origin;
  const unavailable = () => {
    if (req.method === "POST") nativeApiError(res, 503, "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE", "The native Marketing public submission service is unavailable.");
    else nativeApiError(res, 503, "MARKETING_PUBLIC_FORM_UNAVAILABLE", "The native Marketing form service is unavailable.");
  };
  await new Promise<void>(done => {
    const upstream = httpRequest({
      host: base.hostname,
      port: Number(base.port || 80),
      method: req.method,
      path,
      headers,
    }, response => {
      res.writeHead(response.statusCode ?? 502, response.headers);
      response.pipe(res);
      response.once("end", done);
      response.once("error", () => { res.destroy(); done(); });
    });
    upstream.once("error", () => {
      if (res.headersSent) res.destroy();
      else unavailable();
      done();
    });
    upstream.end(payload);
  });
}

/** The native service trusts only loopback callers and private context headers.
 * Remove every browser-supplied internal header before adding resolved context. */
export function stripInternalHeaders(headers: IncomingHttpHeaders): IncomingHttpHeaders {
  return Object.fromEntries(Object.entries(headers).filter(([key]) =>
    !key.startsWith("x-erpx-") && !key.startsWith("x-forwarded-") && key !== "forwarded"));
}

class NativeSessionError extends Error {
  constructor(readonly status: number, readonly body: string) {
    super("NATIVE_CONTEXT_UNAVAILABLE");
  }
}

export function nativeHandoverAckUnavailable(res: ServerResponse) {
  nativeApiError(res, 503, "NATIVE_HANDOVER_ACK_UNAVAILABLE", "The native Handover acknowledgement service is unavailable.");
}

export function nativeApiError(res: ServerResponse, status: number, code: string, message: string): void {
  res.writeHead(status, { "Content-Type": "application/json", "Cache-Control": "private, no-store" });
  res.end(JSON.stringify({error: {code, message}}));
}

export function nativeQualityUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "NATIVE_QUALITY_UNAVAILABLE", "The native Quality service is unavailable.");
}

export function nativeMemberProfileUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "NATIVE_ORGANIZATION_UNAVAILABLE", "The native organization profile service is unavailable.");
}

export function nativeGuidedIntakeUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "NATIVE_GUIDED_INTAKE_UNAVAILABLE", "The native guided intake is unavailable.");
}

export function nativeSupplierBillPolicyUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "NATIVE_PROCUREMENT_UNAVAILABLE", "The native Procurement service is unavailable.");
}

export function nativeRequestPreviewUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "RECORDS_NATIVE_REQUEST_UNAVAILABLE", "The native employee-request service is unavailable.");
}

type LiveAssignmentFacts = { role?: string; scopeKind?: string; scopeNodeId?: string; branchId?: string };

function liveOptionFacts(option: Record<string, unknown> | undefined): LiveAssignmentFacts | undefined {
  if (option === undefined) return undefined;
  const text = (key: string) => typeof option[key] === "string" && option[key] !== "" ? String(option[key]) : undefined;
  return { role: text("role"), scopeKind: text("scopeKind"), scopeNodeId: text("scopeNodeId"), branchId: text("branchId") };
}

function liveMatchedOption(options: unknown, assignmentId: string, assignmentVersion: unknown): Record<string, unknown> | undefined {
  if (typeof assignmentVersion !== "number" || !Array.isArray(options)) return undefined;
  return options.find((item): item is Record<string, unknown> => typeof item === "object" && item !== null
    && (item as Record<string, unknown>).id === assignmentId
    && (item as Record<string, unknown>).version === assignmentVersion);
}

async function liveNativeJson(base: URL, req: IncomingMessage, path: string): Promise<unknown> {
  const body = await new Promise<string | undefined>((done) => {
    const call = httpRequest({
      host: base.hostname,
      port: Number(base.port || 80),
      method: "GET",
      path,
      headers: {
        host: req.headers.host ?? base.host,
        cookie: req.headers.cookie ?? "",
        origin: `https://${req.headers.host ?? base.host}`,
        accept: "application/json",
      },
    }, response => {
      let text = "";
      response.setEncoding("utf8"); response.on("data", chunk => { text += chunk; });
      response.once("end", () => done(response.statusCode === 200 ? text : undefined));
      response.once("error", () => done(undefined));
    });
    call.setTimeout(5_000, () => call.destroy(new Error("NATIVE_CONTEXT_UNAVAILABLE")));
    call.once("error", () => done(undefined)); call.end();
  });
  if (body === undefined) return undefined;
  try { return JSON.parse(body) as unknown; } catch { return undefined; }
}

async function liveAssignmentOption(base: URL, req: IncomingMessage, slug: string, assignmentId: string | undefined, assignmentVersion: unknown): Promise<LiveAssignmentFacts | undefined> {
  if (assignmentId === undefined || typeof assignmentVersion !== "number" || !req.headers.cookie) return undefined;
  const parsed = await liveNativeJson(base, req, `/api/v1/holdings/${encodeURIComponent(slug)}/assignments/active`);
  const options = (parsed as { data?: { options?: unknown } } | undefined)?.data?.options;
  return liveOptionFacts(liveMatchedOption(options, assignmentId, assignmentVersion));
}

async function liveBillingUsageRead(base: URL, req: IncomingMessage, slug: string, assignmentId: string | undefined, assignmentVersion: unknown, option: LiveAssignmentFacts): Promise<boolean> {
  if (assignmentId === undefined || typeof assignmentVersion !== "number" || !req.headers.cookie) return false;
  const parsed = await liveNativeJson(base, req, `/api/v1/holdings/${encodeURIComponent(slug)}/field-service/work-roles/context`);
  const data = (parsed as { data?: Record<string, unknown> } | undefined)?.data;
  if (!data || typeof data !== "object" || data.valid !== true) return false;
  const selection = data.selection as { assignmentId?: unknown; assignmentVersion?: unknown } | undefined;
  if (!selection || selection.assignmentId !== assignmentId || selection.assignmentVersion !== assignmentVersion) return false;
  const permissions = (data.context as { iam?: { permissions?: unknown } } | undefined)?.iam?.permissions;
  if (!Array.isArray(permissions) || !permissions.includes("billing.usage.read")) return false;
  const workctxFacts = liveOptionFacts(liveMatchedOption(data.options, assignmentId, assignmentVersion));
  return workctxFacts !== undefined && workctxFacts.role === option.role && workctxFacts.scopeKind === option.scopeKind
    && workctxFacts.scopeNodeId === option.scopeNodeId && workctxFacts.branchId === option.branchId;
}

async function rfqStampHeaders(base: URL, req: IncomingMessage, slug: string, bridge: Record<string, string>): Promise<Record<string, string> | undefined> {
  const user = bridge["x-erpx-context-user"];
  const company = bridge["x-erpx-context-company"];
  const assignment = bridge["x-erpx-context-assignment"];
  const revision = bridge["x-erpx-context-revision"];
  const assignmentVersion = bridge["x-erpx-context-assignment-version"];
  if (!user || !company || !assignment || !revision || !assignmentVersion || !req.headers.cookie) return undefined;
  const parsed = await liveNativeJson(base, req, `/api/v1/holdings/${encodeURIComponent(slug)}/field-service/work-roles/context`);
  const data = (parsed as { data?: Record<string, unknown> } | undefined)?.data;
  if (!data || typeof data !== "object" || data.valid !== true) return undefined;
  if (data.userId !== user || data.companyId !== company) return undefined;
  const selection = data.selection as { assignmentId?: unknown; assignmentVersion?: unknown; revision?: unknown } | undefined;
  if (!selection || selection.assignmentId !== assignment || selection.assignmentVersion !== Number(assignmentVersion) || selection.revision !== Number(revision)) return undefined;
  const permissions = (data.context as { iam?: { permissions?: unknown } } | undefined)?.iam?.permissions;
  if (!Array.isArray(permissions) || !permissions.length || permissions.some(item => typeof item !== "string" || !item || item.includes(","))) return undefined;
  const joined = permissions.join(",");
  if (!joined || joined.length > 8192) return undefined;
  const expires = (data.context as { expiresAt?: unknown } | undefined)?.expiresAt ?? data.expiresAt;
  if (typeof expires !== "number" || !Number.isInteger(expires)) return undefined;
  const scopeId = (value: unknown): string | undefined => value === null || value === undefined ? "-" : typeof value === "string" && value !== "" && value.length <= 200 ? value : undefined;
  const branchId = scopeId(data.branchId);
  const departmentId = scopeId(data.departmentId);
  if (branchId === undefined || departmentId === undefined) return undefined;
  return {
    "x-erpx-context-user": user,
    "x-erpx-context-company": company,
    "x-erpx-context-assignment": assignment,
    "x-erpx-context-revision": revision,
    "x-erpx-context-assignment-version": assignmentVersion,
    "x-erpx-context-permissions": joined,
    "x-erpx-context-expires-at": String(expires),
    "x-erpx-context-branch-id": branchId,
    "x-erpx-context-department-id": departmentId,
  };
}

export async function nativeSessionContext(base: URL, req: IncomingMessage, url = req.url ?? "", workspace?: HoldingNativeWorkspace): Promise<Record<string, string>> {
  const slug = /^\/api\/v1\/holdings\/([^/]+)\//.exec(url)?.[1];
  if (!slug || !req.headers.cookie) return {};
  const requested = req.headers["x-erpx-requested-company"] ?? req.headers["x-erpx-context-company"];
  const target = `/internal/session-context?holding=${encodeURIComponent(slug)}`;
  const body = await new Promise<string>((done, reject) => {
    const call = httpRequest({
      host: base.hostname,
      port: Number(base.port || 80),
      method: "GET",
      path: target,
      headers: {
        host: req.headers.host ?? base.host,
        cookie: req.headers.cookie ?? "",
        // The bridge is loopback-only and rejects browser origins. Host stays
        // the exact Holding host; loopback is the transport proof.
        origin: base.origin,
        accept: "application/json",
        ...(typeof requested === "string" ? { "x-erpx-requested-company": requested } : {}),
        ...(workspace?.branch ? { "x-erpx-workspace-branch": workspace.branch } : {}),
        ...(workspace?.department ? { "x-erpx-workspace-department": workspace.department } : {}),
      },
    }, response => {
      let text = "";
      response.setEncoding("utf8"); response.on("data", chunk => { text += chunk; });
      response.once("end", () => {
        const status = response.statusCode ?? 503;
        if (status === 200) done(text);
        else if ([401, 403, 404, 409, 422, 503].includes(status) && response.headers["content-type"]?.startsWith("application/json"))
          reject(new NativeSessionError(status, text));
        else reject(new Error("NATIVE_CONTEXT_UNAVAILABLE"));
      });
      response.once("error", reject);
    });
    call.setTimeout(5_000, () => call.destroy(new Error("NATIVE_CONTEXT_UNAVAILABLE")));
    call.once("error", reject); call.end();
  });
  let data: unknown;
  try { data = (JSON.parse(body) as { data?: unknown }).data; } catch { throw new Error("NATIVE_CONTEXT_UNAVAILABLE"); }
  if (!data || typeof data !== "object") throw new Error("NATIVE_CONTEXT_UNAVAILABLE");
  const value = data as Record<string, unknown>;
  const text = (key: string) => typeof value[key] === "string" && value[key] !== "" ? String(value[key]) : undefined;
  const usagePath = req.method === "GET"
    && /^\/api\/v1\/holdings\/[^/]+\/usage$/.test(url.split("?")[0] ?? "");
  let usageRead = usagePath && value.billingUsageRead === true;
  let usageRole = text("role");
  let usageScopeKind = text("assignmentScopeKind");
  let usageBranchId = text("branchId");
  let usageScopeNodeId = text("scopeNodeId");
  if (usagePath && value.billingUsageRead === undefined && usageRole === undefined && usageScopeKind === undefined) {
    const option = await liveAssignmentOption(base, req, slug, text("assignmentId"), value.assignmentVersion);
    if (option !== undefined && await liveBillingUsageRead(base, req, slug, text("assignmentId"), value.assignmentVersion, option)) {
      usageRead = true;
      usageRole = option.role;
      usageScopeKind = option.scopeKind;
      usageBranchId = option.branchId;
      usageScopeNodeId = option.scopeNodeId;
    }
  }
  const usageOwner = usageRead && usageRole === "holding_owner"
    && usageScopeKind === "holding";
  const usageBranch = usageRead && usageRole === "operations_manager"
    && usageScopeKind === "branch"
    && usageBranchId !== undefined && usageScopeNodeId === usageBranchId;
  const readinessPath = req.method === "GET"
    && /^\/api\/v1\/holdings\/[^/]+\/business-readiness$/.test(url.split("?")[0] ?? "");
  let readinessScopeKind = text("assignmentScopeKind");
  if (readinessPath && readinessScopeKind === undefined)
    readinessScopeKind = (await liveAssignmentOption(base, req, slug, text("assignmentId"), value.assignmentVersion))?.scopeKind;
  const readinessHolding = readinessPath && readinessScopeKind === "holding";
  const headers: Record<string, string | undefined> = {
    "x-erpx-context-company": text("companyId"),
    "x-erpx-context-holding": text("holdingId"),
    "x-erpx-context-user": text("userId"),
    "x-erpx-context-assignment": text("assignmentId"),
    "x-erpx-context-revision": typeof value.revision === "number" ? String(value.revision) : undefined,
    "x-erpx-context-assignment-version": typeof value.assignmentVersion === "number" ? String(value.assignmentVersion) : undefined,
    "x-erpx-context-role": text("role"),
    "x-erpx-context-assignment-scope": text("assignmentScopeKind"),
    "x-erpx-context-beta": text("beta"),
    "x-erpx-context-modules": Array.isArray(value.modules) ? value.modules.filter((item): item is string => typeof item === "string").join(",") : undefined,
    "x-erpx-workspace-branch": workspace ? workspace.branch : text("branchSlug"),
    "x-erpx-workspace-department": workspace ? workspace.department : text("departmentSlug"),
    ...(usageOwner ? { "x-erpx-context-scope": "holding" } : {}),
    ...(usageBranch ? {
      "x-erpx-context-scope": "branch",
      "x-erpx-context-branch": usageBranchId,
    } : {}),
    ...(readinessHolding ? { "x-erpx-context-scope": "holding" } : {}),
  };
  return Object.fromEntries(Object.entries(headers).filter(([, item]) => item !== undefined)) as Record<string, string>;
}

export const renderedSelectionHeaders = [
  "x-erpx-context-company",
  "x-erpx-context-assignment",
  "x-erpx-context-revision",
  "x-erpx-context-assignment-version",
] as const;
export function workspacePreferencePreconditions(headers: IncomingHttpHeaders): IncomingHttpHeaders {
  return Object.fromEntries(renderedSelectionHeaders.filter(name => headers[name] !== undefined)
    .map(name => [name, headers[name]]));
}
const commandContextAssertions = [
  ...renderedSelectionHeaders,
  "x-erpx-workspace-branch",
  "x-erpx-workspace-department",
] as const;
const recordRequestHeaders = ["origin", "content-type", "idempotency-key", ...commandContextAssertions];

export function nativeBrandingBrowserUnavailable(res: ServerResponse, method?: string): void {
  nativeApiError(res, 503, "NATIVE_BRANDING_UNAVAILABLE",
    method === "PATCH" ? "The native Branding writer is unavailable." : "The native Branding reader is unavailable.");
}

export function nativePortalTicketUnavailable(res: ServerResponse): void {
  nativeApiError(res, 503, "NATIVE_CUSTOMER_TICKET_PORTAL_UNAVAILABLE", "The native customer ticket-portal service is unavailable.");
}

export function nativeHoldingRouteUnavailable(res: ServerResponse, resource: DirectHoldingResource): void {
  if (resource === 'leave/calendar')
    return nativeApiError(res, 503, "NATIVE_LEAVE_CALENDAR_UNAVAILABLE", "The native People Payroll leave-calendar service is unavailable.");
  if (resource === 'customer-reviews/counts')
    return nativeApiError(res, 503, "CUSTOMER_SALES_REVIEW_COUNTS_UNAVAILABLE", "The native sales customer review counts read is unavailable.");
  if (resource === 'customer-access')
    return nativeApiError(res, 503, "NATIVE_CUSTOMER_ACCESS_UNAVAILABLE", "The native Customer Authority service is unavailable.");
  if (resource === 'finance-project-cost-sources')
    return nativeApiError(res, 503, "PROJECT_ACTUALS_LANE27_UNAVAILABLE", "The native Projects actuals service is unavailable.");
  if (resource === 'finance')
    return nativeApiError(res, 503, "NATIVE_FINANCE_UNAVAILABLE", "The native Finance workspace is unavailable.");
  if (resource === 'attachment-link-withdraw')
    return nativeApiError(res, 503, "NATIVE_ATTACHMENT_WRITER_UNAVAILABLE", "The native file writer is unavailable.");
  if (resource === 'agents')
    return nativeApiError(res, 503, "NATIVE_AGENT_UNAVAILABLE", "The native Agent service is unavailable.");
  if (resource === 'stock-transit')
    return nativeApiError(res, 503, "INVENTORY_TRANSIT_UNAVAILABLE", "The native Inventory transit service is unavailable.");
  if (resource === 'assets')
    return nativeApiError(res, 503, "NATIVE_ASSETS_UNAVAILABLE", "The native Assets service is unavailable.");
  if (resource === 'maintenance' || resource === 'maintenance/plans')
    return nativeApiError(res, 503, "NATIVE_MAINTENANCE_UNAVAILABLE", "The native Maintenance service is unavailable.");
  if (resource === 'staff-work')
    return nativeApiError(res, 503, "NATIVE_STAFF_WORK_UNAVAILABLE", "The native Task owner is unavailable.");
  nativeApiError(res, 503, "PEOPLE_PAYROLL_HOLDING_DIRECTORY_UNAVAILABLE", "The native People Payroll directory is unavailable.");
}

function directReadPreconditions(headers: IncomingHttpHeaders, workspace?: HoldingNativeWorkspace, omitContextUser = false): IncomingHttpHeaders {
  const preconditions = {
    ...workspacePreferencePreconditions(headers),
    "x-erpx-context-user": omitContextUser ? undefined : headers["x-erpx-context-user"],
    "x-erpx-requested-company": headers["x-erpx-requested-company"],
    "x-erpx-workspace-branch": workspace?.branch,
    "x-erpx-workspace-department": workspace?.department,
  };
  return Object.fromEntries(Object.entries(preconditions).filter(([, value]) => value !== undefined));
}

function provisionPreconditions(headers: IncomingHttpHeaders): IncomingHttpHeaders {
  const assignment = headers["x-erpx-platform-assignment"];
  return {
    ...workspacePreferencePreconditions(headers),
    ...(assignment === undefined ? {} : { "x-erpx-platform-assignment": assignment }),
  };
}

export async function proxyNativeApi(options: { base: URL; environment?: NodeJS.ProcessEnv; req: IncomingMessage; res: ServerResponse; url?: string; requiresSession?: boolean; recordAction?: boolean; routineCommand?: boolean; qualityRead?: boolean; qualityCommand?: boolean; qualityMissing?: boolean; workspace?: HoldingNativeWorkspace; brandingBrowser?: boolean; contextGuard?: "social" | "plugins" | "navigation-command" | "quotation-summary" | "commerce-order-transition" | "commerce-order-reservations" | "commerce-sales-service-products" | "commerce-posting-setup" | "manufacturing-posting-setup" | "request-preview" | "handover-ack" | "supplier-bill-policy" | "guided-intake" | "member-profile" | "member-profile-view" | "crm-command"; shellPreference?: ShellPreference; portalTicketAcknowledgement?: boolean; directHoldingResource?: DirectHoldingResource }): Promise<void> {
  const { base, environment, req, res, recordAction, routineCommand, qualityRead, qualityCommand, qualityMissing, contextGuard } = options;
  const requestPath = (options.url ?? req.url ?? "/").split("?")[0];
  const leaveSummaryBase = (environment ?? process.env).ERPX_DEV_LEAVE_SUMMARY_API;
  const upstreamBase = leaveSummaryBase && /^\/api\/v1\/holdings\/[^/]+\/leave\/summary$/.test(requestPath) ? new URL(leaveSummaryBase) : base;
  const quality = qualityRead || qualityCommand || qualityMissing;
  const requiresSession = options.requiresSession || quality || !!contextGuard;
  const workspace = req.method === "OPTIONS" ? undefined : options.workspace;
  const routineUnavailable = () => nativeApiError(res, 503, "NATIVE_ROUTINES_UNAVAILABLE", `The native Operations routine ${routineCommand ? "command" : "read"} is unavailable.`);
  const unavailableContext = () => {
    if (contextGuard === "social") return nativeApiError(res, 503, "NATIVE_SOCIAL_UNAVAILABLE", "The native Feed is unavailable.");
    if (contextGuard === "request-preview") return nativeRequestPreviewUnavailable(res);
    if (contextGuard === "handover-ack") return nativeHandoverAckUnavailable(res);
    if (contextGuard === "member-profile") return nativeMemberProfileUnavailable(res);
    if (contextGuard === "member-profile-view") return nativeMemberProfileUnavailable(res);
    if (contextGuard === "guided-intake") return nativeGuidedIntakeUnavailable(res);
    if (contextGuard === "supplier-bill-policy") return nativeSupplierBillPolicyUnavailable(res);
    if (contextGuard === "quotation-summary") return nativeApiError(res, 503, "SALES_UNAVAILABLE", "The quotation count is unavailable.");
    if (contextGuard === "commerce-order-transition") return nativeApiError(res, 503, "NATIVE_COMMERCE_ORDER_UNAVAILABLE", "The native Commerce order service is unavailable.");
    if (contextGuard === "commerce-order-reservations") return nativeApiError(res, 503, "NATIVE_COMMERCE_ORDER_UNAVAILABLE", "The native Commerce order service is unavailable.");
    if (contextGuard === "commerce-sales-service-products") return nativeApiError(res, 503, "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE", "The Sales service product catalogue is unavailable.");
    if (contextGuard === "commerce-posting-setup") return nativeApiError(res, 503, "COMMERCE_POSTING_SETUP_UNAVAILABLE", "The Commerce posting setup is unavailable.");
    if (contextGuard === "manufacturing-posting-setup") return nativeApiError(res, 503, "MANUFACTURING_POSTING_SETUP_UNAVAILABLE", "The Manufacturing posting setup is unavailable.");
    if (contextGuard === "navigation-command") return nativeApiError(res, 503, "NATIVE_WORK_NAVIGATION_UNAVAILABLE", "The native Work navigation is unavailable.");
    if (contextGuard === "crm-command") return nativeApiError(res, 503, "NATIVE_CRM_UNAVAILABLE", "The native CRM service is unavailable.");
    return nativeApiError(res, 503, "PLUGINS_UNAVAILABLE", "The native plugin catalogue is unavailable.");
  };
  const url = options.url ?? req.url ?? "/";
  const queryStart = url.indexOf("?");
  const apiPath = queryStart === -1 ? url : url.slice(0, queryStart);
  const platformProvision = apiPath === "/api/v1/platform/operations/provision";
  const platformForecast = isPlatformBillingForecastPath(url);
  const betaWebhook = isBetaStripeWebhookPath(url, req.method, req.headers.host);
  const brandingBrowser = options.brandingBrowser;
  const directHoldingResource = options.directHoldingResource;
  const withdrawal = directHoldingResource === "attachment-link-withdraw";
  const staffWork = directHoldingResource === "staff-work";
  const assetCommand = directHoldingResource === "assets";
  const maintenance = directHoldingResource === "maintenance" || directHoldingResource === "maintenance/plans";
  const maintenanceCommand = maintenance && req.method === "POST";
  const customerAccess = directHoldingResource === "customer-access";
  const customerAccessCommand = customerAccess && req.method === "POST";
  const signedDirectRoute = withdrawal || staffWork || assetCommand || maintenance || customerAccess ||
    directHoldingResource === "customer-reviews/counts" || directHoldingResource === "finance" ||
    directHoldingResource === "finance-project-cost-sources" || directHoldingResource === "agents" ||
    directHoldingResource === "stock-transit";
  const transferDetailDirect = !directHoldingResource && req.method === "POST"
    && /^\/api\/v1\/holdings\/[^/]+\/inventory\/native-transfer-detail\/read$/.test(apiPath);
  if (withdrawal) {
    if (req.headers.origin && req.headers.origin !== `https://${req.headers.host}`)
      return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const key = req.headers["idempotency-key"];
    if (typeof key !== "string" || !/^[a-zA-Z0-9:_.-]{8,180}$/.test(key))
      return nativeApiError(res, 422, "COMMAND_KEY_REQUIRED", "A valid Idempotency-Key is required.");
  }
  if (recordAction && (Buffer.byteLength(req.headers.cookie ?? "") > 8192 ||
      recordRequestHeaders.some(name => Buffer.byteLength(String(req.headers[name] ?? "")) > 1024))) {
    return nativeApiError(res, 503, "NATIVE_RECORD_REGISTRY_UNAVAILABLE", "The native Records registry service is unavailable.");
  }
  if (recordAction && queryStart !== -1 && url.length - queryStart > 4096)
    return nativeApiError(res, 422, "RECORDS_REGISTRY_REQUEST_INVALID", "Choose a bounded Records query.");
  const guidedIntake = contextGuard === "guided-intake";
  const memberProfile = contextGuard === "member-profile";
  const projectId = staffWork && queryStart !== -1 && (req.method === "GET" || req.method === "HEAD")
    ? new URLSearchParams(url.slice(queryStart + 1)).get("projectId") : null;
  const id = maintenance && queryStart !== -1 && (req.method === "GET" || req.method === "HEAD")
    ? new URLSearchParams(url.slice(queryStart + 1)).get("id") : null;
  let target = url;
  if (staffWork) target = apiPath + (projectId ? `?projectId=${encodeURIComponent(projectId)}` : "");
  else if (maintenance) target = apiPath + (id ? `?id=${encodeURIComponent(id)}` : "");
  else if (queryStart !== -1 && (withdrawal || assetCommand || guidedIntake || memberProfile || (recordAction && req.method !== "DELETE") || (req.method === "GET" && /^\/api\/v1\/holdings\/[^/]+\/business-readiness$/.test(apiPath))))
    target = apiPath;
  if (customerAccessCommand) {
    target = apiPath;
    if (req.headers.origin !== `https://${req.headers.host}`)
      return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    if (!req.headers["idempotency-key"])
      return nativeApiError(res, 422, "COMMAND_KEY_REQUIRED", "Idempotency-Key is required.");
  } else if (customerAccess && queryStart !== -1 && new URLSearchParams(url.slice(queryStart + 1)).size === 0) {
    target = apiPath;
  }
  if ((qualityCommand || memberProfile) && req.headers.origin !== undefined && req.headers.origin !== `https://${req.headers.host}`) {
    return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the application origin.");
  }
  if (contextGuard === "supplier-bill-policy" || assetCommand || maintenanceCommand || (directHoldingResource === "agents" && req.method === "POST")) {
    if (req.headers.origin && req.headers.origin !== `https://${req.headers.host}`)
      return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    if (!req.headers["idempotency-key"])
      return nativeApiError(res, 422, "COMMAND_KEY_REQUIRED", "Idempotency-Key is required.");
  }
  if (guidedIntake) {
    if (req.headers.origin !== `https://${req.headers.host}`)
      return nativeApiError(res, 403, "ORIGIN_FORBIDDEN", "Use the application origin.");
    const key = req.headers["idempotency-key"];
    if (req.method === "POST" && (typeof key !== "string" || !/^[A-Za-z0-9_-]{8,100}$/.test(key)))
      return nativeApiError(res, 422, "COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.");
    const invalidSelection = renderedSelectionHeaders.some(name => {
      const value = req.headers[name];
      return typeof value !== "string" || !value || Buffer.byteLength(value) > 200;
    });
    if (invalidSelection)
      return nativeApiError(res, 409, "WORK_CONTEXT_CHANGED", "Your work role changed. Reload before retrying.");
    if (Buffer.byteLength(req.headers.cookie ?? "") > 8192)
      return nativeApiError(res, 431, "NATIVE_GUIDED_INTAKE_COOKIE_LIMIT", "Use a smaller session cookie.");
  }
  if (!betaWebhook && (signedDirectRoute || (!brandingBrowser && !options.directHoldingResource && !transferDetailDirect && (requiresSession || routineCommand || workspace))) && !req.headers.cookie)
    return nativeApiError(res, 401, "UNAUTHENTICATED", "Sign in to continue.");
  let context: Record<string, string> = {};
  try {
    if (!betaWebhook && (signedDirectRoute || options.directHoldingResource === "procurement-rfqs" || (!brandingBrowser && !options.shellPreference && !options.portalTicketAcknowledgement && !options.directHoldingResource && !transferDetailDirect)))
      context = await nativeSessionContext(base, req, url, workspace);
  } catch (error) {
    if (options.directHoldingResource === "procurement-rfqs") {
      if (error instanceof NativeSessionError) {
        res.writeHead(error.status, { "Content-Type": "application/json", "Cache-Control": "private, no-store" });
        res.end(error.body);
        return;
      }
      return nativeApiError(res, 503, "PROCUREMENT_RFQ_UNAVAILABLE", "The Procurement quotation service is unavailable.");
    }
    if (signedDirectRoute || requiresSession || routineCommand || workspace) {
      if (error instanceof NativeSessionError) {
        res.writeHead(error.status, { "Content-Type": "application/json", "Cache-Control": "private, no-store" });
        res.end(error.body);
        return;
      }
      if (signedDirectRoute) return nativeHoldingRouteUnavailable(res, directHoldingResource);
      if (quality) return nativeQualityUnavailable(res);
      if (contextGuard) return unavailableContext();
      if (requiresSession || routineCommand) return routineUnavailable();
      return nativeApiError(res, 503, "NATIVE_RECORD_REGISTRY_UNAVAILABLE", "The native Records registry service is unavailable.");
    }
  }
  if (signedDirectRoute) {
    if (renderedSelectionHeaders.some(name => !context[name]))
      return nativeHoldingRouteUnavailable(res, directHoldingResource);
  }
  if (directHoldingResource === "customer-reviews/counts" && queryStart !== -1
      && new URLSearchParams(url.slice(queryStart + 1)).size !== 0)
    return nativeApiError(res, 422, "CUSTOMER_SALES_REVIEW_COUNTS_REQUEST_INVALID", "Use one bounded sales customer review count read.");
  if (contextGuard === "handover-ack" && (!context["x-erpx-context-company"] || !context["x-erpx-context-user"]))
    return nativeHandoverAckUnavailable(res);
  if (req.method === "GET"
      && /^\/api\/v1\/holdings\/[^/]+\/usage$/.test(apiPath)
      && context["x-erpx-context-scope"] === undefined)
    return nativeApiError(res, 403, "FORBIDDEN", "Usage is unavailable in your current work role.");
  if (qualityMissing) return nativeApiError(res, 404, "NOT_FOUND", "Quality route not found.");
  const requiresRenderedSelection = guidedIntake || qualityCommand || contextGuard === "navigation-command" || contextGuard === "quotation-summary";
  const missingSelection = requiresRenderedSelection && renderedSelectionHeaders.some(name => !req.headers[name]);
  const guardedCommandMethod = ["POST", "PATCH", "DELETE"].includes(req.method ?? "")
    || (!!contextGuard && req.method === "PUT");
  const checkContext = signedDirectRoute || requiresRenderedSelection || routineCommand || ((recordAction || contextGuard) && guardedCommandMethod);
  const staleContext = checkContext && commandContextAssertions.some(name =>
    req.headers[name] !== undefined && req.headers[name] !== context[name]);
  if (missingSelection || staleContext) {
    return nativeApiError(res, 409, "WORK_CONTEXT_CHANGED", guidedIntake
      ? "Your work role changed. Reload before retrying." : "The work context changed.");
  }
  // The handover version is a command precondition, never actor authority.
  const handoverVersion = contextGuard === "handover-ack" && req.method === "POST"
    ? req.headers["x-erpx-handover-version"]
    : undefined;
  const crmCommand = contextGuard === "crm-command";
  const upstreamContext = crmCommand
    ? Object.fromEntries(Object.entries(context).filter(([name]) => !(commandContextAssertions as readonly string[]).includes(name)))
    : context;
  const clientContextAssertions = crmCommand
    ? Object.fromEntries(commandContextAssertions.filter(name => typeof req.headers[name] === "string").map(name => [name, req.headers[name] as string]))
    : {};
  let rfqStamps: Record<string, string> | undefined;
  if (options.directHoldingResource === "procurement-rfqs") {
    const slug = /^\/api\/v1\/holdings\/([^/]+)\//.exec(apiPath)?.[1];
    rfqStamps = slug ? await rfqStampHeaders(base, req, slug, context) : undefined;
    if (!rfqStamps)
      return nativeApiError(res, 401, "PROCUREMENT_RFQ_UNAUTHENTICATED", "Sign in with a current work context.");
  }
  await new Promise<void>(done => {
    const upstream = httpRequest({
      host: upstreamBase.hostname,
      port: Number(upstreamBase.port || 80),
      method: req.method,
      path: brandingBrowser || betaWebhook || platformForecast || options.shellPreference || options.portalTicketAcknowledgement || options.directHoldingResource || transferDetailDirect || guidedIntake || memberProfile || contextGuard === "supplier-bill-policy" ? target : nativeApiRewrite(environment ?? process.env, target, req.headers.host, req.method),
      headers: { ...stripInternalHeaders(req.headers), ...upstreamContext, ...clientContextAssertions,
        ...(platformProvision ? provisionPreconditions(req.headers) : {}),
        ...(brandingBrowser ? {
          ...workspacePreferencePreconditions(req.headers),
          ...(workspace?.branch ? {"x-erpx-workspace-branch": workspace.branch} : {}),
          ...(workspace?.department ? {"x-erpx-workspace-department": workspace.department} : {}),
        } : {}),
        ...(platformForecast && req.headers["x-erpx-platform-assignment"] !== undefined
          ? {"x-erpx-platform-assignment": req.headers["x-erpx-platform-assignment"]} : {}),
        ...(options.shellPreference === "workspace" ? workspacePreferencePreconditions(req.headers) : {}),
        ...(((options.directHoldingResource && !signedDirectRoute && options.directHoldingResource !== "procurement-rfqs") || transferDetailDirect) ? directReadPreconditions(req.headers, workspace, options.directHoldingResource === "supplier-bills") : {}),
        ...(rfqStamps ? { ...rfqStamps, ...(workspace?.branch ? { "x-erpx-workspace-branch": workspace.branch } : {}), ...(workspace?.department ? { "x-erpx-workspace-department": workspace.department } : {}) } : {}),
        ...(withdrawal || assetCommand || maintenanceCommand || customerAccessCommand || (staffWork && req.method === "POST") ? { "content-type": "application/json" } : {}),
        ...(maintenanceCommand ? { origin: req.headers.origin ?? `https://${req.headers.host}` } : {}),
        ...(withdrawal && renderedSelectionHeaders.every(name => req.headers[name] === context[name])
          ? { "x-erpx-withdraw-rendered": "1" } : {}),
        ...(handoverVersion === undefined ? {} : { "x-erpx-handover-version": handoverVersion }),
        "x-erpx-api-transport": "public" },
    }, response => {
      res.writeHead(response.statusCode ?? 502, response.headers);
      response.pipe(res);
      response.once("end", done); response.once("error", () => { res.destroy(); done(); });
    });
    upstream.once("error", () => {
      if (res.headersSent) res.destroy();
      else if (brandingBrowser) nativeBrandingBrowserUnavailable(res, req.method);
      else if (platformForecast) nativeApiError(res, 503, "NATIVE_BILLING_UNAVAILABLE", "The native Billing projection is temporarily unavailable.");
      else if (options.portalTicketAcknowledgement) nativePortalTicketUnavailable(res);
      else if (options.directHoldingResource) nativeHoldingRouteUnavailable(res, options.directHoldingResource);
      else if (options.shellPreference) nativeApiError(res, 503, "NATIVE_PREFERENCES_UNAVAILABLE", "The native preference service is unavailable.");
      else if (recordAction) nativeApiError(res, 503, "NATIVE_RECORD_REGISTRY_UNAVAILABLE", "The native Records registry service is unavailable.");
      else if (quality) nativeQualityUnavailable(res);
      else if (contextGuard) unavailableContext();
      else if (routineCommand || requiresSession) routineUnavailable();
      else {
        res.writeHead(502, { "Content-Type": "text/plain; charset=utf-8", "Cache-Control": "private, no-store" });
        res.end("Bad Gateway\n");
      }
      done();
    });
    req.pipe(upstream);
  });
}
