import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { readSourceRecord } from "@erpx/records-server/public/source-record-policy";
import { fixtureNativeSession } from "./expense-fixture";

/** Live plumbing for the native Records detail/registry clients in
 * integration suites. The SSO proxy publishes ERPX_NATIVE_RECORDS_CONFIG
 * once per run keyed by the registered company (with a duplicate-company
 * holdings list), but fixture actors carry an ephemeral company and no
 * authority snapshot, and the detail/registry clients select the Holding
 * by actor company and fail closed without a session cookie. Republish a
 * single-Holding config for the actor company (proxy base URL and Holding
 * origin/slug read from the proxy publication) and enrich the actor with
 * the authority of a real session minted by fixtureNativeSession (the
 * employee-services precedent). Rust re-derives every permission from the
 * cookie; the local iam stays empty and grants nothing. */
const enriched = new Map<string, Promise<{ actor: WorkContext; cookie: string }>>();
const FALLBACK_ORIGINS: Record<string, string> = {
  h001: "https://acme.jesadakorn.com",
  h002: "https://northstar.jesadakorn.com",
  h003: "https://erpx-internal.jesadakorn.com",
};

export function publishRecordsConfig(actor: WorkContext): void {
  const raw = process.env.ERPX_NATIVE_RECORDS_CONFIG;
  if (!raw) return;
  let config: { privateBaseUrl?: unknown; holdings?: unknown };
  try {
    config = JSON.parse(raw) as typeof config;
  } catch {
    return;
  }
  if (typeof config.privateBaseUrl !== "string" || !Array.isArray(config.holdings)) return;
  const hit = config.holdings.find(
    (item): item is { origin?: unknown; holdingSlug?: unknown } =>
      typeof item === "object" && item !== null && (item as { holdingId?: unknown }).holdingId === actor.holdingId,
  );
  const origin = typeof hit?.origin === "string" ? hit.origin : FALLBACK_ORIGINS[String(actor.holdingId)] ?? "https://acme.jesadakorn.com";
  const holdingSlug = typeof hit?.holdingSlug === "string" ? hit.holdingSlug : actor.holdingSlug;
  process.env.ERPX_NATIVE_RECORDS_CONFIG = JSON.stringify({
    privateBaseUrl: config.privateBaseUrl,
    timeoutMs: 10_000,
    holdings: [{ origin, holdingSlug, holdingId: actor.holdingId, companyId: actor.companyId }],
  });
}

export function richRecordsActor(actor: WorkContext): Promise<{ actor: WorkContext; cookie: string }> {
  const cacheKey = `${actor.userId}:${actor.companyId}:${actor.assignmentId}`;
  let pending = enriched.get(cacheKey);
  if (!pending) {
    pending = fixtureNativeSession(actor)
      .then((session) => ({
        cookie: session.cookie,
        actor: {
          ...actor,
          authority: { sessionId: `fixture-${actor.userId}`, revision: session.revision, assignmentVersion: session.assignmentVersion },
          iam: { permissions: [] },
        } as unknown as WorkContext,
      }))
      .catch((error: unknown) => {
        enriched.delete(cacheKey);
        throw error;
      });
    enriched.set(cacheKey, pending);
  }
  return pending;
}

type SourceInput = Parameters<typeof readSourceRecord>[1];
const sourcePermission: Record<string, string> = {
  commerce_order: "commerce.read",
  pms_record: "pms.read",
  pos_sale: "pos.read",
};

/** Republish one native source-record config (proxy base URL, the Holding
 * origin read from the proxy publication) keyed by the fixture actor: the
 * proxy publication carries the registered slug, which never matches a
 * fixture actor slug, so the bridge would find no target Holding. Returns
 * the origin whose host the request-headers holder must carry. */
function publishSourceConfig(actor: WorkContext, key: string): string {
  const fallback = FALLBACK_ORIGINS[String(actor.holdingId)] ?? "https://acme.jesadakorn.com";
  const raw = process.env[key];
  if (!raw) return fallback;
  let config: { privateBaseUrl?: unknown; holdings?: unknown };
  try {
    config = JSON.parse(raw) as typeof config;
  } catch {
    return fallback;
  }
  if (typeof config.privateBaseUrl !== "string" || !Array.isArray(config.holdings)) return fallback;
  const hit = config.holdings.find(
    (item): item is { origin?: unknown } =>
      typeof item === "object" && item !== null && (item as { holdingId?: unknown }).holdingId === actor.holdingId && typeof (item as { origin?: unknown }).origin === "string",
  );
  const origin = typeof hit?.origin === "string" ? hit.origin : fallback;
  process.env[key] = JSON.stringify({
    privateBaseUrl: config.privateBaseUrl,
    timeoutMs: 10_000,
    holdings: [{ origin, holdingSlug: actor.holdingSlug, holdingId: actor.holdingId }],
  });
  return origin;
}

/** Source-record read through the rich plumbing above: republish the native
 * source configs for the actor, carry the minted cookie in the headers
 * holder the suite's `next/headers` mock reads, and keep only the one
 * permission the application layer checks locally (Rust re-derives the
 * full authority from the cookie). */
export async function richReadSourceRecord(actor: WorkContext, input: SourceInput) {
  const origin = publishSourceConfig(actor, "ERPX_NATIVE_ASSETS_CONFIG");
  publishSourceConfig(actor, "ERPX_NATIVE_MAINTENANCE_CONFIG");
  publishSourceConfig(actor, "ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG");
  const rich = await richRecordsActor(actor);
  (globalThis as { __recordsHeaders?: Headers }).__recordsHeaders = new Headers({
    host: new URL(origin).host,
    cookie: rich.cookie,
  });
  const permissions = actor.iam?.permissions?.length ? actor.iam.permissions : [sourcePermission[input.kind] ?? "records.read"];
  const richActor = { ...rich.actor, iam: { ...(actor.iam ?? {}), permissions } } as unknown as WorkContext;
  const native = (await import("@erpx/records-server/public/source-record-policy")).readSourceRecord;
  return native(richActor, input);
}
