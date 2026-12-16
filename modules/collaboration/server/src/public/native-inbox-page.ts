import 'server-only';
import { cookies, headers } from "next/headers";
import { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { InboxItem } from "@erpx/platform-contracts/inbox";

/** Strict owner transport for the native Collaboration inbox reads.
 * The workplace SSR inbox screen is native-only through these SSR variants;
 * configuration or transport failures fail closed (503) here. No TS read
 * fallback exists behind them. */
type NativeInboxConfiguration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): NativeInboxConfiguration {
  const raw = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  if (raw === undefined)
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  let value: NativeInboxConfiguration;
  try {
    value = JSON.parse(raw) as NativeInboxConfiguration;
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_CONFIGURATION_INVALID', 'Collaboration transport is misconfigured.');
  }
  let base: URL;
  try {
    base = new URL(value.privateBaseUrl);
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_CONFIGURATION_INVALID', 'Collaboration transport is misconfigured.');
  }
  const port = Number(base.port);
  if (
    base.protocol !== 'http:' ||
    !['127.0.0.1', '[::1]'].includes(base.hostname) ||
    !base.port ||
    reserved.has(port) ||
    (port >= 3200 && port <= 3299) ||
    base.username ||
    base.password ||
    value.privateBaseUrl !== base.origin ||
    !Number.isInteger(value.timeoutMs) ||
    value.timeoutMs < 250 ||
    value.timeoutMs > 30_000
  )
    throw new ApiError(503, 'NATIVE_COLLABORATION_CONFIGURATION_INVALID', 'Collaboration transport is misconfigured.');
  return value;
}

export function nativeInboxAvailable(): boolean {
  return process.env.ERPX_NATIVE_COLLABORATION_CONFIG !== undefined;
}

function selectedHeaders(actor: WorkContext, host: string | null, cookie: string | null): Headers {
  if (!actor.authority)
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before retrying.');
  if (!host)
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  const selected = new Headers({
    accept: 'application/json',
    host,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority.revision),
    'x-erpx-context-assignment-version': String(actor.authority.assignmentVersion),
  });
  if (cookie) selected.set('cookie', cookie);
  if (actor.scope.kind !== 'holding' && actor.scope.branchSlug)
    selected.set('x-erpx-workspace-branch', actor.scope.branchSlug);
  if (actor.scope.kind === 'department') selected.set('x-erpx-workspace-department', actor.scope.departmentSlug);
  return selected;
}

async function read(request: Request, actor: WorkContext, path: string): Promise<unknown> {
  const config = configuration();
  const outgoing = selectedHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  return fetchNative(config, actor.holdingSlug, path, outgoing);
}

async function fetchNative(config: NativeInboxConfiguration, holdingSlug: string, path: string, outgoing: Headers): Promise<unknown> {
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/inbox${path}`, config.privateBaseUrl),
      { method: 'GET', headers: Object.fromEntries(outgoing) },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  }
  return unpack(response);
}

async function unpack(response: Response): Promise<unknown> {
  const payload = (await response.json().catch(() => null)) as
    | { data?: unknown; error?: { code?: string; message?: string } }
    | null;
  if (!response.ok)
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_COLLABORATION_FAILED',
      payload?.error?.message ?? 'The Collaboration request failed.',
    );
  return payload?.data;
}

async function ssrHeaders(actor: WorkContext): Promise<Headers> {
  const [incoming, jar] = await Promise.all([headers(), cookies()]);
  return selectedHeaders(actor, incoming.get('host'), jar.toString());
}

/** Server-component variants use the same selected authority as browser reads. */
export async function nativeInboxNotificationsSSR(actor: WorkContext, search: string): Promise<NativeInboxNotificationsPage> {
  const config = configuration();
  return asPage(await fetchNative(config, actor.holdingSlug, `/notifications${search}`, await ssrHeaders(actor)));
}

export async function nativeInboxSummarySSR(actor: WorkContext): Promise<NativeInboxSummary> {
  const config = configuration();
  return asSummary(await fetchNative(config, actor.holdingSlug, '/summary', await ssrHeaders(actor)));
}

type NativeInboxNotificationsPage = {
  items: InboxItem[];
  nextCursor: string | null;
  hasMore: boolean;
};

type NativeInboxSummary = {
  unread: number;
  categories: Record<string, number>;
};

const inboxCategories = ["work", "calendar", "mention", "notice", "system"] as const;

function failed(): ApiError {
  return new ApiError(503, 'NATIVE_COLLABORATION_FAILED', 'The Collaboration request failed.');
}

function asPage(data: unknown): NativeInboxNotificationsPage {
  if (!data || typeof data !== "object") throw failed();
  const { items, nextCursor, hasMore } = data as { items?: unknown; nextCursor?: unknown; hasMore?: unknown };
  if (!Array.isArray(items)) throw failed();
  for (const item of items) {
    if (!item || typeof item !== "object") throw failed();
    const row = item as Record<string, unknown>;
    if (typeof row.id !== "string" || typeof row.eventId !== "string" || typeof row.message !== "string"
      || typeof row.createdAt !== "number" || typeof row.sourceType !== "string" || typeof row.sourceId !== "string"
      || (typeof row.category !== "string" || !(inboxCategories as readonly string[]).includes(row.category))
      || (row.href !== null && typeof row.href !== "string")
      || (row.readAt !== null && typeof row.readAt !== "number")
      || (row.archivedAt !== null && typeof row.archivedAt !== "number")) throw failed();
  }
  if (nextCursor !== null && typeof nextCursor !== "string") throw failed();
  return { items: items as InboxItem[], nextCursor, hasMore: hasMore === true };
}

function asSummary(data: unknown): NativeInboxSummary {
  if (!data || typeof data !== "object") throw failed();
  const { unread, categories } = data as { unread?: unknown; categories?: unknown };
  if (typeof unread !== "number" || !categories || typeof categories !== "object") throw failed();
  return { unread, categories: categories as Record<string, number> };
}

export function nativeInboxSummary(request: Request, actor: WorkContext) {
  return read(request, actor, '/summary');
}

export function nativeInboxPeople(request: Request, actor: WorkContext, query: string) {
  return read(request, actor, `/people?q=${encodeURIComponent(query)}`);
}

const noticeNumber = z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER);
const noticeHeader = z.object({ id: z.string(), title: z.string(), created_at: noticeNumber });
const noticeList = z.array(noticeHeader.extend({
  accepted_count: noticeNumber, delivered_count: noticeNumber,
})).max(50);
const noticeDetail = noticeHeader.extend({
  body: z.string(), recipient_count: noticeNumber, acceptedCount: noticeNumber, completedCount: noticeNumber,
});

export async function nativeInboxNotices(request: Request, actor: WorkContext) {
  const reply = noticeList.safeParse(await read(request, actor, '/notices'));
  if (!reply.success) throw failed();
  return reply.data;
}

export async function nativeInboxNotice(request: Request, actor: WorkContext, id: string) {
  const data = await read(request, actor, `/notices/${encodeURIComponent(id)}`);
  if (data === null) throw new ApiError(404, 'NOTICE_NOT_FOUND', 'Notice unavailable.');
  const reply = noticeDetail.safeParse(data);
  if (!reply.success || reply.data.id !== id) throw failed();
  return reply.data;
}

export async function nativeInboxNotifications(request: Request, actor: WorkContext, query: URLSearchParams) {
  const params = new URLSearchParams();
  if (query.get('view') === 'all') params.set('view', 'all');

  const category = query.get('category');
  if (category && (inboxCategories as readonly string[]).includes(category))
    params.set('category', category);

  const search = query.get('search')?.trim().slice(0, 100);
  if (search) params.set('search', search);

  const cursor = query.get('cursor');
  if (cursor) params.set('cursor', cursor);

  const rawLimit = query.get('limit');
  if (rawLimit !== null) {
    const limit = Math.trunc(Math.max(1, Math.min(100, Number(rawLimit))));
    params.set('limit', String(limit));
  }

  return asPage(await read(request, actor, `/notifications?${params}`));
}
