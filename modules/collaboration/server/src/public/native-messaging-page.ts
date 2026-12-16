import 'server-only';
import { cookies, headers } from 'next/headers';
import type { MessagingHistory, MessagingOverview } from '@erpx/collaboration-ui/lib/messaging';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import { nativeRequest } from '@erpx/platform-runtime-server/public/native-http';
import { z } from 'zod';

/** Strict owner transport for the native Collaboration messaging reads. */
type NativeMessagingConfiguration = Readonly<{
  privateBaseUrl: string;
  timeoutMs: number;
}>;

const reserved = new Set([3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080]);

function configuration(): NativeMessagingConfiguration {
  const raw = process.env.ERPX_NATIVE_COLLABORATION_CONFIG;
  if (raw === undefined)
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  let value: NativeMessagingConfiguration;
  try {
    value = JSON.parse(raw) as NativeMessagingConfiguration;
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

export function nativeMessagingAvailable(): boolean {
  return process.env.ERPX_NATIVE_COLLABORATION_CONFIG !== undefined;
}

async function read(request: Request, holdingSlug: string, path: string): Promise<unknown> {
  return readHeaders(request.headers, holdingSlug, path);
}

async function readHeaders(incoming: Pick<Headers, 'get'>, holdingSlug: string, path: string): Promise<unknown> {
  const config = configuration();
  const headers = new Headers({ accept: 'application/json' });
  const host = incoming.get('host');
  const origin = incoming.get('origin');
  if (host) headers.set('host', host);
  if (origin) headers.set('origin', origin);
  const cookie = incoming.get('cookie');
  if (cookie) headers.set('cookie', cookie);
  for (const name of [
    'x-erpx-context-company',
    'x-erpx-context-assignment',
    'x-erpx-context-revision',
    'x-erpx-context-assignment-version',
    'x-erpx-workspace-branch',
    'x-erpx-workspace-department',
  ]) {
    const value = incoming.get(name);
    if (value) headers.set(name, value);
  }
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/messaging${path}`, config.privateBaseUrl),
      { method: 'GET', headers: Object.fromEntries(headers.entries()) },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  }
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

function selectedReadHeaders(
  actor: WorkContext,
  host: string | null,
  cookie: string | null,
): Headers {
  if (!actor.authority)
    throw new ApiError(409, 'WORK_CONTEXT_CHANGED', 'Your work role changed. Reload and review before retrying.');
  if (!host)
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  const selected = new Headers({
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

/** Use the selected context resolved for the page, not browser-provided CAS
 * headers or the session's default branch. Both reads share this capture. */
export async function nativeMessagingWorkspaceSSR(
  actor: WorkContext,
  roomId?: string,
): Promise<{ overview: MessagingOverview; history?: MessagingHistory }> {
  const [incoming, jar] = await Promise.all([headers(), cookies()]);
  const selected = selectedReadHeaders(actor, incoming.get('host'), jar.toString());
  const overview = overviewPayload(await readHeaders(selected, actor.holdingSlug, ''));
  if (!roomId || !overview.rooms.some((room) => room.id === roomId)) return { overview };
  const history = historyPayload(await readHeaders(
    selected, actor.holdingSlug, `/rooms/${encodeURIComponent(roomId)}/messages`,
  ));
  if (history.room.id !== roomId) throw invalidReadPayload();
  return { overview, history };
}

const overviewRoom = z.object({
  id: z.string(), name: z.string(), kind: z.enum(['direct', 'group', 'channel']),
  organizationNodeId: z.string().nullable().optional(),
  teamId: z.string().nullable(), ownerId: z.string(), private: z.boolean(),
  version: z.number(), lastSeq: z.number(), unread: z.number(),
  preview: z.string().nullable(), updatedAt: z.number(),
}).transform(({ organizationNodeId, teamId, ownerId, lastSeq, updatedAt, ...room }) => ({
  ...room, organization_node_id: organizationNodeId, team_id: teamId,
  owner_id: ownerId, last_seq: lastSeq, updated_at: updatedAt,
}));

const overviewSchema = z.object({
  rooms: z.array(overviewRoom),
  teams: z.array(z.object({
    id: z.string(), name: z.string(), ownerId: z.string(),
    organizationManaged: z.boolean(), version: z.number(),
  }).transform(({ ownerId, organizationManaged, ...team }) => ({
    ...team, owner_id: ownerId, organization_managed: organizationManaged,
  }))),
  purchase: z.object({
    newWork: z.boolean(), settleExisting: z.boolean(), history: z.boolean(), revision: z.string(),
  }).optional(),
});

const historySchema = z.object({
  room: overviewRoom,
  hasMore: z.boolean(),
  messages: z.array(z.object({
    id: z.string(), body: z.string(), seq: z.number(), senderId: z.string(),
    senderName: z.string(), createdAt: z.number(),
    files: z.array(z.object({
      id: z.string(), name: z.string(), type: z.string(), bytes: z.number(),
    }).transform(({ name, type, ...file }) => ({ ...file, original_name: name, media_type: type }))),
  }).transform(({ senderId, senderName, createdAt, ...message }) => ({
    ...message, sender_id: senderId, sender_name: senderName, created_at: createdAt,
  }))),
});

function invalidReadPayload(): ApiError {
  return new ApiError(503, 'NATIVE_COLLABORATION_FAILED', 'The Collaboration request failed.');
}

function overviewPayload(data: unknown): MessagingOverview {
  const parsed = overviewSchema.safeParse(data);
  if (!parsed.success) throw invalidReadPayload();
  return parsed.data;
}

function historyPayload(data: unknown): MessagingHistory {
  const parsed = historySchema.safeParse(data);
  if (!parsed.success) throw invalidReadPayload();
  return parsed.data;
}

async function command(
  request: Request,
  holdingSlug: string,
  path: string,
  body: unknown,
  key: string,
): Promise<unknown> {
  return commandHeaders(request.headers, holdingSlug, path, body, key);
}

async function commandHeaders(
  incoming: Pick<Headers, 'get'>,
  holdingSlug: string,
  path: string,
  body: unknown,
  key: string,
): Promise<unknown> {
  const config = configuration();
  const headers = new Headers({ accept: 'application/json', 'content-type': 'application/json' });
  const host = incoming.get('host');
  const cookie = incoming.get('cookie');
  const origin = incoming.get('origin');
  if (host) headers.set('host', host);
  if (cookie) headers.set('cookie', cookie);
  if (origin) headers.set('origin', origin);
  headers.set('idempotency-key', key);
  for (const name of [
    'x-erpx-context-company',
    'x-erpx-context-assignment',
    'x-erpx-context-revision',
    'x-erpx-context-assignment-version',
    'x-erpx-workspace-branch',
    'x-erpx-workspace-department',
  ]) {
    const value = incoming.get(name);
    if (value) headers.set(name, value);
  }
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(holdingSlug)}/messaging${path}`, config.privateBaseUrl),
      {
        method: 'POST',
        headers: Object.fromEntries(headers.entries()),
        body: JSON.stringify(body),
      },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  }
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

export async function nativeMessagingHistory(
  request: Request,
  actor: WorkContext,
  roomId: string,
  before?: number,
  after?: number,
) {
  const query = new URLSearchParams();
  if (before !== undefined) query.set('before', String(before));
  if (after !== undefined) query.set('after', String(after));
  const suffix = query.size ? `?${query.toString()}` : '';
  const selected = selectedReadHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  return historyPayload(await readHeaders(
    selected, actor.holdingSlug, `/rooms/${encodeURIComponent(roomId)}/messages${suffix}`,
  ));
}

export function nativeCreateRoom(request: Request, holdingSlug: string, body: unknown, key: string) {
  return command(request, holdingSlug, '/rooms', body, key);
}

export function nativeSendMessage(
  request: Request,
  holdingSlug: string,
  roomId: string,
  body: unknown,
  key: string,
) {
  return command(request, holdingSlug, `/rooms/${encodeURIComponent(roomId)}/messages`, body, key);
}

export async function nativeMarkRead(
  request: Request,
  actor: WorkContext,
  roomId: string,
  seq: number,
  key: string,
) {
  const selected = selectedReadHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  const origin = request.headers.get('origin');
  if (origin) selected.set('origin', origin);
  const receipt = await commandHeaders(
    selected,
    actor.holdingSlug,
    `/rooms/${encodeURIComponent(roomId)}/read`,
    { seq },
    key || crypto.randomUUID(),
  );
  if (!receipt || typeof receipt !== 'object' || !('status' in receipt) || receipt.status !== 'read')
    throw invalidReadPayload();
  return { ok: true };
}

export async function nativeCreateTeam(request: Request, actor: WorkContext, body: unknown, key: string) {
  const selected = selectedReadHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  const origin = request.headers.get('origin');
  if (origin) selected.set('origin', origin);
  const receipt = await commandHeaders(selected, actor.holdingSlug, '/teams', body, key);
  const id = `team-${key}`;
  if (!receipt || typeof receipt !== 'object' || !('id' in receipt) || receipt.id !== id)
    throw invalidReadPayload();
  return { id, roomId: `general-${key}` };
}

export function nativeCreateChannel(
  request: Request,
  holdingSlug: string,
  teamId: string,
  body: unknown,
  key: string,
) {
  return command(request, holdingSlug, `/teams/${encodeURIComponent(teamId)}/channels`, body, key);
}

export async function nativeMessagingFileContent(
  request: Request,
  actor: WorkContext,
  fileId: string,
  variant: 'original' | 'preview',
): Promise<Response> {
  const config = configuration();
  const headers = selectedReadHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  let response: Response;
  try {
    response = await nativeRequest(
      new URL(`/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/messaging/files/${encodeURIComponent(fileId)}?variant=${variant}`, config.privateBaseUrl),
      { method: 'GET', headers: Object.fromEntries(headers.entries()) },
      config.timeoutMs,
    );
  } catch {
    throw new ApiError(503, 'NATIVE_COLLABORATION_UNAVAILABLE', 'The native Collaboration service is unavailable.');
  }
  if (!response.ok) {
    const payload = (await response.json().catch(() => null)) as
      | { error?: { code?: string; message?: string } }
      | null;
    throw new ApiError(
      response.status,
      payload?.error?.code ?? 'NATIVE_COLLABORATION_FAILED',
      payload?.error?.message ?? 'The Collaboration request failed.',
    );
  }
  const outgoing = new Headers();
  for (const name of [
    'content-type',
    'content-disposition',
    'cache-control',
    'x-content-type-options',
    'content-security-policy',
  ]) {
    const value = response.headers.get(name);
    if (value) outgoing.set(name, value);
  }
  return new Response(await response.arrayBuffer(), { headers: outgoing });
}

export async function nativeMessagingOverview(request: Request, holdingSlug: string) {
  return overviewPayload(await read(request, holdingSlug, ''));
}

type MessagingPerson = { id: string; name: string; email: string };

/** Native, complete people picker. The owner executes the SQL and returns the
 *  whole array; a malformed reply fails closed instead of falling back to the
 *  retired TypeScript repository. */
export async function nativeMessagingPeople(
  request: Request,
  holdingSlug: string,
  query = '',
  team?: string,
): Promise<MessagingPerson[]> {
  const search = new URLSearchParams();
  if (query) search.set('q', query.slice(0, 160));
  if (team) search.set('team', team);
  const suffix = search.size ? `?${search.toString()}` : '';
  const value = await read(request, holdingSlug, `/people${suffix}`);
  if (!Array.isArray(value) || value.length > 100)
    throw new ApiError(502, 'NATIVE_MESSAGING_PEOPLE_RESPONSE_INVALID', 'The native Messaging people reply is invalid.');
  const seen = new Set<string>();
  const result: MessagingPerson[] = [];
  for (const row of value) {
    if (
      !row || typeof row !== 'object' || Array.isArray(row) ||
      typeof row.id !== 'string' || !row.id ||
      typeof row.name !== 'string' ||
      typeof row.email !== 'string' || seen.has(row.id)
    )
      throw new ApiError(502, 'NATIVE_MESSAGING_PEOPLE_RESPONSE_INVALID', 'The native Messaging people reply is invalid.');
    seen.add(row.id);
    result.push({ id: row.id, name: row.name, email: row.email });
  }
  return result;
}

const memberDetail = z.object({
  id: z.string(),
  companyId: z.string(),
  name: z.string(),
  ownerId: z.string(),
  version: z.number(),
  createdAt: z.number(),
});
const membersSchema = z.object({
  id: z.string(),
  isTeam: z.boolean(),
  members: z.array(z.object({ id: z.string(), name: z.string(), email: z.string() })),
  detail: z.union([
    memberDetail.extend({ kind: z.literal('team'), organizationManaged: z.boolean() }),
    memberDetail.extend({
      kind: z.enum(['direct', 'group', 'channel']),
      organizationNodeId: z.string().nullable(),
      teamId: z.string().nullable(),
      directKey: z.string().nullable(),
      private: z.boolean(),
      lastSeq: z.number(),
    }),
  ]),
});

export async function nativeMessagingMembers(
  request: Request,
  actor: WorkContext,
  id: string,
  isTeam: boolean,
) {
  const selected = selectedReadHeaders(actor, request.headers.get('host'), request.headers.get('cookie'));
  const data = await readHeaders(
    selected,
    actor.holdingSlug,
    `/${isTeam ? 'teams' : 'rooms'}/${encodeURIComponent(id)}/members`,
  );
  const reply = membersSchema.safeParse(data);
  if (!reply.success || reply.data.id !== id || reply.data.detail.id !== id ||
      reply.data.detail.companyId !== actor.companyId ||
      reply.data.isTeam !== isTeam || (reply.data.detail.kind === 'team') !== isTeam)
    throw invalidReadPayload();
  const { detail, members } = reply.data;
  const common = {
    ...detail,
    company_id: detail.companyId,
    owner_id: detail.ownerId,
    created_at: detail.createdAt,
    isTeam,
    members,
  };
  return detail.kind === 'team'
    ? { ...common, organization_managed: detail.organizationManaged }
    : {
      ...common,
      organization_node_id: detail.organizationNodeId,
      team_id: detail.teamId,
      direct_key: detail.directKey,
      last_seq: detail.lastSeq,
    };
}
