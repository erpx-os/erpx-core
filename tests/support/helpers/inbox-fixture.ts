import { fixtureNativeContext, fixtureNativeHttp } from "./expense-fixture";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { InboxEventInput } from "@erpx/collaboration-server/domain/inbox";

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

/** Native seeding of one inbox event plus its deliveries, mirroring the
 * retired `publishInboxEvent` sequencing with the owner literals pinned
 * in `adapters/inbox_write.rs` (`INSERT_EVENT_SQL`, `EVENT_BY_KEY_SQL`,
 * `INSERT_DELIVERY_SQL`): insert by key, read the id back, deliver once
 * per de-duplicated recipient. Returns the event id. */
export async function publishInboxEventNative(db: SqlDatabase, input: InboxEventInput): Promise<string> {
  const now = input.createdAt ?? Date.now();
  await db.prepare("INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING")
    .bind(crypto.randomUUID(), input.companyId, input.key, input.sourceType, input.sourceId, input.sourceVersion, input.actorUserId ?? null, input.category, input.preview, now).run();
  const event = await db.prepare("SELECT id FROM inbox_events WHERE company_id=? AND event_key=?").bind(input.companyId, input.key).first<{ id: string }>();
  if (!event) throw new Error("INBOX_EVENT_MISSING");
  for (const userId of new Set(input.recipientIds)) {
    await db.prepare("INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING")
      .bind(crypto.randomUUID(), event.id, input.companyId, userId, now).run();
  }
  return event.id;
}

export type NativeNoticePublishInput = {
  noticeId: string;
  companyId: string;
  senderUserId: string;
  title: string;
  body: string;
  recipientIds: string[];
  createdAt?: number;
};

export async function publishNoticeNative(db: SqlDatabase, input: NativeNoticePublishInput): Promise<string> {
  const now = input.createdAt ?? Date.now();
  const recipients = [...new Set(input.recipientIds.filter((userId) => userId !== input.senderUserId))];
  await db.prepare("INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?)")
    .bind(input.noticeId, input.companyId, input.senderUserId, input.title, input.body, JSON.stringify({ kind: "named", ids: recipients }), recipients.length, now).run();
  const key = `notice:${input.noticeId}`;
  await db.prepare("INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING")
    .bind(crypto.randomUUID(), input.companyId, key, "notice", input.noticeId, 1, input.senderUserId, "notice", `${input.title} \u2014 ${input.body}`, now).run();
  const event = await db.prepare("SELECT id FROM inbox_events WHERE company_id=? AND event_key=?").bind(input.companyId, key).first<{ id: string }>();
  if (!event) throw new Error("INBOX_EVENT_MISSING");
  for (const userId of recipients) {
    await db.prepare("INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING")
      .bind(crypto.randomUUID(), event.id, input.companyId, userId, now).run();
  }
  return event.id;
}

async function nativeInboxPost<T>(actor: WorkContext, path: string, body: unknown, key: string): Promise<T> {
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
  const result = await fixtureNativeHttp(session.base, path, {
    method: "POST", host: session.host, origin: `https://${session.host}`, cookie: session.cookie, headers: { ...context, "idempotency-key": key }, body,
  });
  const payload = result.json as { data?: T; error?: { code?: unknown; message?: unknown } } | null;
  const data = payload?.data;
  if (result.status < 200 || result.status >= 300 || !data) {
    throw nativeInboxError(result.status || 503, String(payload?.error?.code ?? "NATIVE_COLLABORATION_FAILED"), String(payload?.error?.message ?? "The Collaboration request failed."));
  }
  return data;
}

export type NativeNoticeInput = {
  title: string;
  body: string;
  recipients?: string[];
  audience?: { kind: "company" | "branch" | "department"; id: string };
};
export type NativeNoticeReceipt = { id: string; recipientCount: number };

/** Native notice send (`POST /inbox/notices`, gateway pin
 * `holdings/{slug}/inbox/notices`), replacing the retired TS `sendNotice`
 * test callers. Named sends deliver directly; audience sends leave
 * pending targets for `drainInboxNoticesNative`. */
export async function sendNoticeNative(actor: WorkContext, input: NativeNoticeInput, key: string): Promise<NativeNoticeReceipt> {
  return nativeInboxPost<NativeNoticeReceipt>(actor, `/api/v1/holdings/${actor.holdingSlug}/inbox/notices`, input, key);
}

export type NativeInboxStateInput = { read?: boolean; archived?: boolean };
export type NativeInboxStateReceipt = { id: string; readAt: number | null; archivedAt: number | null };

/** Native delivery-state change (`POST /inbox/notifications/{id}/state`),
 * replacing the retired TS `changeInboxState` test callers so the native
 * owner applies its own source qualification. */
export async function changeInboxStateNative(actor: WorkContext, id: string, state: NativeInboxStateInput, key?: string): Promise<NativeInboxStateReceipt> {
  return nativeInboxPost<NativeInboxStateReceipt>(actor, `/api/v1/holdings/${actor.holdingSlug}/inbox/notifications/${encodeURIComponent(id)}/state`, state, key ?? crypto.randomUUID());
}

/** Replicates the retired `drainInboxNotices` end state for fixture-active
 * recipients with the owner literals (`inbox_pending_targets`,
 * `inbox_notice_target_complete`, `inbox_delivery_insert`): deliver each
 * pending notice target once (idempotent on retry) and stamp it complete.
 * Production fan-out is the native worker's; tests seed its outcome. */
export async function drainInboxNoticesNative(db: SqlDatabase): Promise<number> {
  const targets = (await db.prepare("SELECT notice_id,company_id,user_id FROM inbox_notice_targets WHERE delivered_at IS NULL ORDER BY notice_id,user_id LIMIT 50").bind().all<{ notice_id: string; company_id: string; user_id: string }>()).results;
  for (const target of targets) {
    const event = await db.prepare("SELECT id FROM inbox_events WHERE company_id=? AND event_key=?").bind(target.company_id, `notice:${target.notice_id}`).first<{ id: string }>();
    if (event) {
      await db.prepare("INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES(?,?,?,?,?) ON CONFLICT(event_id,user_id) DO NOTHING")
        .bind(crypto.randomUUID(), event.id, target.company_id, target.user_id, Date.now()).run();
    }
    await db.prepare("UPDATE inbox_notice_targets SET delivered_at=? WHERE notice_id=? AND user_id=? AND delivered_at IS NULL")
      .bind(Date.now(), target.notice_id, target.user_id).run();
  }
  return targets.length;
}

/** Legacy staff-notification read acknowledgement with the owner literal
 * (`STAFF_NOTIFICATION_READ_SQL` in `adapters/inbox_write.rs`), replacing
 * the retired TS `markStaffNotificationRead` test caller for rows that
 * have no inbox delivery. */
export async function markStaffNotificationReadNative(db: SqlDatabase, actor: WorkContext, id: string, now: number): Promise<void> {
  await db.prepare("UPDATE staff_notifications SET read_at=? WHERE id=? AND company_id=? AND user_id=?")
    .bind(now, id, actor.companyId, actor.userId).run();
}
