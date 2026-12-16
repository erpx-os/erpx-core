import "server-only";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { nativeHoldingConfiguration } from "@erpx/platform-native-sdk/holding-target";
import { nativeFieldInboxStateRequest } from "@erpx/platform-native-sdk/field-service-parts";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { InboxEventInput } from "@erpx/collaboration-server/public/inbox";
import { nativeOwnerWrite, nativeOwnerWriteRow } from "./native-owner-write";

const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === "object" && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === "string" && v.length > 0;
const integer = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v);
const nullableNumber = (v: unknown): v is number | null => v === null || integer(v);
const equalSet = (a: readonly string[], b: unknown) => Array.isArray(b) && b.every(text) && new Set(a).size === new Set(b).size && a.every(x => b.includes(x));

function fail(code: string, status = 503): never {
  throw new ApiError(status, code, "The native Field Inbox is unavailable.");
}

async function transportKey(prefix: string, material: string): Promise<string> {
  return `${prefix}-${await sha256(material)}`;
}

/** Native generic inbox publish over the Work owner-write route. Mirrors
 * the retained publishInboxEvent sequencing: the owner inserts the event
 * by key, reads its id back and delivers once per de-duplicated recipient. */
export async function nativeInboxPublish(input: InboxEventInput): Promise<string> {
  const now = input.createdAt ?? Date.now();
  const recipients = [...new Set(input.recipientIds)];
  const row = await nativeOwnerWriteRow<{ id?: unknown }>(
    "wp_inbox_publish",
    [
      crypto.randomUUID(),
      input.companyId,
      input.key,
      input.sourceType,
      input.sourceId,
      input.sourceVersion,
      input.actorUserId ?? null,
      input.category,
      input.preview,
      now,
      JSON.stringify(recipients),
      JSON.stringify(recipients.map(() => crypto.randomUUID())),
    ],
    await transportKey("wp-inbox-publish", `${input.companyId}\0${input.key}`),
    { companyId: input.companyId, now },
  );
  if (!row || typeof row.id !== "string" || !row.id)
    throw new ApiError(503, "INBOX_EVENT_MISSING", "The inbox event is unavailable.");
  return row.id;
}

/** Native-owned Field delivery state command, mirroring the retained
 * nativeFieldInboxState validation over the caller's own request. */
async function fieldState(request: Request, actor: WorkContext, id: string, key: string) {
  const raw = process.env.ERPX_NATIVE_FIELD_SERVICE_SOURCE_RECORD_CONFIG;
  if (!raw) fail("NATIVE_FIELD_INBOX_CONFIGURATION_REQUIRED");
  const profile = process.env.NODE_ENV === "development" && process.env.NEXT_PUBLIC_ERPX_DEV_ORIGIN_PROFILE === "container-localhost" ? "contributor" as const : "public" as const;
  let config: ReturnType<typeof nativeHoldingConfiguration>;
  try {
    config = nativeHoldingConfiguration(raw, profile);
  } catch {
    return fail("NATIVE_FIELD_INBOX_CONFIGURATION_INVALID");
  }
  const incoming = request.headers;
  const target = config.holdings.find(h => new URL(h.origin).host === incoming.get("host") && h.holdingId === actor.holdingId && h.holdingSlug === actor.holdingSlug);
  if (!target || !actor.authority || !actor.iam) fail("WORK_CONTEXT_CHANGED", 409);
  if (incoming.get("origin") !== target.origin) fail("ORIGIN_FORBIDDEN", 403);
  if (!key || new TextEncoder().encode(key).length > 200) fail("COMMAND_KEY_REQUIRED", 422);
  const cookie = incoming.get("cookie"), h = new Headers({ host: new URL(target.origin).host, origin: target.origin, accept: "application/json", "content-type": "application/json", "idempotency-key": key });
  if (cookie) { if (new TextEncoder().encode(cookie).length > 8192) fail("NATIVE_FIELD_INBOX_COOKIE_LIMIT"); h.set("cookie", cookie); }
  h.set("x-erpx-context-company", actor.companyId); h.set("x-erpx-context-assignment", actor.assignmentId); h.set("x-erpx-context-revision", String(actor.authority.revision)); h.set("x-erpx-context-assignment-version", String(actor.authority.assignmentVersion));
  if (actor.scope.kind !== "holding" && actor.scope.branchSlug) h.set("x-erpx-workspace-branch", actor.scope.branchSlug); if (actor.scope.kind === "department") h.set("x-erpx-workspace-department", actor.scope.departmentSlug);
  let reply: Awaited<ReturnType<typeof nativeFieldInboxStateRequest>>;
  try {
    reply = await nativeFieldInboxStateRequest({ baseUrl: config.privateBaseUrl, slug: target.holdingSlug, headers: h, timeoutMs: config.timeoutMs, id, body: '{"read":true}' });
  } catch {
    return fail("NATIVE_FIELD_INBOX_UNAVAILABLE");
  }
  const b = reply.body;
  if (reply.status !== 200) { if (object(b) && object(b.error) && text(b.error.code)) fail(b.error.code, [401, 403, 404, 409, 422].includes(reply.status) ? reply.status : 503); fail("NATIVE_FIELD_INBOX_UNAVAILABLE"); }
  if (!object(b) || !object(b.context) || !object(b.data)) fail("NATIVE_FIELD_INBOX_RESPONSE_INVALID", 502);
  const c = b.context, expected = { holdingId: actor.holdingId, userId: actor.userId, companyId: actor.companyId, assignmentId: actor.assignmentId, assignmentVersion: actor.authority.assignmentVersion, revision: actor.authority.revision, role: actor.role, branchId: actor.branchId, departmentId: actor.departmentId };
  if (Object.entries(expected).some(([k, v]) => c[k] !== v) || !equalSet(actor.modules, c.modules) || !equalSet(actor.iam.permissions, c.permissions) || !integer(c.expiresAt) || c.expiresAt <= Date.now()) fail("WORK_CONTEXT_CHANGED", 409);
  if (b.data.id !== id || !nullableNumber(b.data.readAt) || !nullableNumber(b.data.archivedAt)) fail("NATIVE_FIELD_INBOX_RESPONSE_INVALID", 502);
  return { id, readAt: b.data.readAt, archivedAt: b.data.archivedAt };
}

/** Staff notification read over the owner-write route. Native-owned Field
 * deliveries delegate to the Field state port; every other id runs the
 * legacy staff_notifications read update, exactly as retained. */
export async function nativeStaffNotificationRead(request: Request, actor: WorkContext, id: string, key: string, now: number): Promise<unknown> {
  const owned = await nativeOwnerWriteRow<{ native_owned?: unknown }>(
    "wp_inbox_delivery_native_owned",
    [id, actor.companyId, actor.userId],
    await transportKey("wp-inbox-owned", `${actor.companyId}\0${actor.userId}\0${id}`),
    { companyId: actor.companyId, now },
  );
  if (owned?.native_owned === 1) return fieldState(request, actor, id, key);
  return nativeOwnerWrite(
    "wp_inbox_staff_notification_read",
    [now, id, actor.companyId, actor.userId],
    await transportKey("wp-staff-read", `${actor.companyId}\0${actor.userId}\0${id}\0${key}`),
    { companyId: actor.companyId, now },
  );
}
