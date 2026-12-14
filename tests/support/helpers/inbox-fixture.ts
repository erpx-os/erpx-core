import { fixtureNativeContext, fixtureNativeHttp } from "./expense-fixture";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";

/** Native Inbox page item (`InboxItemData`): camelCase wire shape, with
 * `source: null` where the retired TS reader left `source` undefined. */
export type NativeInboxItem = {
  id: string;
  eventId: string;
  category: string;
  message: string;
  href: string | null;
  createdAt: number;
  readAt: number | null;
  archivedAt: number | null;
  sourceType: string;
  sourceId: string;
  source: { kind: string; id: string; version?: number; href?: string; label?: string } | null;
};
export type NativeInboxPage = { items: NativeInboxItem[]; nextCursor: string | null; hasMore: boolean };
export type NativeInboxPageQuery = { view?: string; category?: string; search?: string; cursor?: string; limit?: number };

function nativeInboxError(status: number, code: string, message: string) {
  const error = new Error(message) as Error & { status: number; code: string };
  error.status = status;
  error.code = code;
  return error;
}

/** Native PDA Inbox page read (gateway pin
 * `holdings/{slug}/inbox/notifications`), replacing the retired TS
 * `inboxPage(db, actor, query)` test callers. Reuses the expense
 * fixture's minted session (cookie + signed-selection context headers);
 * a captured actor authority, when present, overrides the minted
 * revision facts exactly like the production SSR selected headers.
 * Fails closed with 503 `NATIVE_COLLABORATION_UNAVAILABLE` when the
 * native transport is not published for the suite. */
export async function inboxPageNative(actor: WorkContext, query: NativeInboxPageQuery = {}): Promise<NativeInboxPage> {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG;
  const base = raw ? String((JSON.parse(raw) as { privateBaseUrl?: unknown }).privateBaseUrl ?? "") : "";
  if (!base) throw nativeInboxError(503, "NATIVE_COLLABORATION_UNAVAILABLE", "The native Collaboration service is unavailable.");
  const session = await fixtureNativeContext(actor);
  const context = { ...session.context };
  const authority = (actor as WorkContext & { authority?: { revision?: unknown; assignmentVersion?: unknown } }).authority;
  if (authority) {
    if (typeof authority.revision === "number") context["x-erpx-context-revision"] = String(authority.revision);
    if (typeof authority.assignmentVersion === "number") context["x-erpx-context-assignment-version"] = String(authority.assignmentVersion);
  }
  const params = new URLSearchParams();
  if (query.view !== undefined) params.set("view", query.view);
  if (query.category !== undefined) params.set("category", query.category);
  if (query.search !== undefined) params.set("search", query.search);
  if (query.cursor !== undefined) params.set("cursor", query.cursor);
  if (query.limit !== undefined) params.set("limit", String(query.limit));
  const result = await fixtureNativeHttp(session.base, `/api/v1/holdings/${actor.holdingSlug}/inbox/notifications?${params.toString()}`, {
    method: "GET", host: session.host, origin: `https://${session.host}`, cookie: session.cookie, headers: context,
  });
  const data = result.json?.data as NativeInboxPage | undefined;
  if (result.status < 200 || result.status >= 300 || !data || !Array.isArray(data.items)) {
    throw nativeInboxError(result.status || 503, String(result.json?.error?.code ?? "NATIVE_COLLABORATION_FAILED"), String(result.json?.error?.message ?? "The Collaboration request failed."));
  }
  return data;
}

export type NativeInboxStateReceipt = { id: string; readAt: number | null; archivedAt: number | null };

/** Native PDA Inbox state write (gateway pin
 * `holdings/{slug}/inbox/notifications/{id}/state`, mirroring the
 * retained Next `POST /inbox/notifications/{id}/state` contract),
 * replacing the retired TS `changeInboxState(db, actor, id, state, key?)`
 * test callers. Same minted session + captured-authority override rule
 * as `inboxPageNative`; the native route requires a non-empty
 * `Idempotency-Key`, so a fresh UUID is minted when the caller passes
 * none (the retired TS signature made the key optional). Errors keep
 * the `{status, code}` shape; missing transport fails closed. */
export async function changeInboxStateNative(actor: WorkContext, id: string, state: { read?: boolean; archived?: boolean }, key?: string): Promise<NativeInboxStateReceipt> {
  const raw = process.env.ERPX_NATIVE_ACCOUNT_SESSION_CONFIG;
  const base = raw ? String((JSON.parse(raw) as { privateBaseUrl?: unknown }).privateBaseUrl ?? "") : "";
  if (!base) throw nativeInboxError(503, "NATIVE_COLLABORATION_UNAVAILABLE", "The native Collaboration service is unavailable.");
  const session = await fixtureNativeContext(actor);
  const context = { ...session.context };
  const authority = (actor as WorkContext & { authority?: { revision?: unknown; assignmentVersion?: unknown } }).authority;
  if (authority) {
    if (typeof authority.revision === "number") context["x-erpx-context-revision"] = String(authority.revision);
    if (typeof authority.assignmentVersion === "number") context["x-erpx-context-assignment-version"] = String(authority.assignmentVersion);
  }
  const result = await fixtureNativeHttp(session.base, `/api/v1/holdings/${actor.holdingSlug}/inbox/notifications/${encodeURIComponent(id)}/state`, {
    method: "POST", host: session.host, origin: `https://${session.host}`, cookie: session.cookie,
    headers: { ...context, "idempotency-key": key ?? crypto.randomUUID() }, body: state,
  });
  const data = result.json?.data as NativeInboxStateReceipt | undefined;
  if (result.status < 200 || result.status >= 300 || !data || typeof data.id !== "string") {
    throw nativeInboxError(result.status || 503, String(result.json?.error?.code ?? "NATIVE_COLLABORATION_FAILED"), String(result.json?.error?.message ?? "The Collaboration request failed."));
  }
  return data;
}
