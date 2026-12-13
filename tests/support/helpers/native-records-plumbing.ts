import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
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
