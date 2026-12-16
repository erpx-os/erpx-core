import { nativePrepare } from '@erpx/identity-access-server/public/native-identity-write';
import "server-only";
import { createHmac } from "node:crypto";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { sendBetaEmail } from "@erpx/manage-erpx-server/public/beta-email";
import type { BetaEnvironment } from "@erpx/manage-erpx-server/public/beta-config";
import { createInvitationDeliveryApplication, type InvitationDeliveryRepository } from "@erpx/identity-access-server/application/invitation-delivery";
import type { DeliverableInvitation, InvitationDeliveryJob } from "@erpx/identity-access-server/domain/invitation-delivery";
import { applicationOrigin } from "@erpx/platform-runtime-ui/lib/application-origins";
import { executeNativeAll, executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import {planIdentityControlRead,planIdentityStatement} from './native-control-read-plan';

type DeliveryEnv = BetaEnvironment & { BETTER_AUTH_SECRET?: unknown; ERPX_PUBLIC_ORIGIN?: unknown; BETTER_AUTH_URL?: unknown; CONTROL_DB?: SqlDatabase };
function repository(control: SqlDatabase, holding?: SqlDatabase): InvitationDeliveryRepository {
  return {
    async waiting(holdingId) { const plan = await planIdentityControlRead('pc_invitation_waiting',[holdingId]); return (await executeNativeAll<{ id: string; invitation_id: string }>(control, plan)).results; },
    async review(invitationId) { if (!holding) throw new Error("INVITATION_APPROVAL_REPOSITORY_REQUIRED"); return (await planIdentityStatement(holding,'pc_invitation_review_status',[invitationId]).first<{ status: string }>())?.status ?? null; },
    async promote(id, now) { await nativePrepare("w_65b69e372c88").bind(now, now, id).run(); },
    async reject(id, now) { await nativePrepare("w_b55dfa1352b0").bind(now, id).run(); },
    async recoverInterrupted(now) { await nativePrepare("w_22accdf2db68").bind(now, now, now).run(); },
    claim: (lease, now) => nativePrepare("w_44ab5b3afcae").bind(lease, now + 30000, now, now).first<InvitationDeliveryJob>(),
    async invitation(id) { const plan = await planIdentityControlRead('pc_deliverable_invitation',[id]); return executeNativeFirst<DeliverableInvitation>(control, plan); },
    async cancel(id, lease, now) { await nativePrepare("w_256766a43bfa").bind(now, id, lease).run(); },
    async sent(id, lease, providerId, now) { await nativePrepare("w_11a8c78c2f43").bind(now, providerId, now, id, lease).run(); },
    async failed(id, lease, failure, now) { await nativePrepare("w_3392a4f9af95").bind(failure.state, failure.code, failure.nextAttemptAt, now, id, lease).run(); },
  };
}
export async function promoteAccountInvitationDeliveries(control: SqlDatabase, holding: SqlDatabase, holdingId: string, now = Date.now()) {
  const application = createInvitationDeliveryApplication({ repository: repository(control, holding), clock: { now: () => now }, identifiers: { next: () => crypto.randomUUID() }, activationLink: () => { throw new Error("DELIVERY_NOT_REQUESTED"); }, send: async () => { throw new Error("DELIVERY_NOT_REQUESTED"); } });
  await application.promote(holdingId);
}
export async function deliverAccountInvitation(control: SqlDatabase, env: DeliveryEnv, send: (env: DeliveryEnv, to: string, subject: string, url: string, key?: string) => Promise<string | null | void> = ((deliveryEnv,to,subject,url,key)=>sendBetaEmail(deliveryEnv as Parameters<typeof sendBetaEmail>[0],to,subject,url,key)), now = Date.now()) {
  return createInvitationDeliveryApplication({ repository: repository(control), clock: { now: () => now }, identifiers: { next: () => crypto.randomUUID() },
    activationLink(id) { const secret = String(env.BETTER_AUTH_SECRET ?? ""), origin = applicationOrigin("account", String(env.ERPX_PUBLIC_ORIGIN ?? env.BETTER_AUTH_URL ?? "")); if (!secret) throw new Error("INVITATION_SECRET_NOT_CONFIGURED"); if (!origin) throw new Error("PUBLIC_ORIGIN_NOT_CONFIGURED"); const token = createHmac("sha256", secret).update(`invitation:${id}`).digest("hex"); return new URL(`/activate?token=${encodeURIComponent(token)}`, origin).href; },
    send: (to, subject, url, key) => send(env, to, subject, url, key),
  }).deliver();
}
