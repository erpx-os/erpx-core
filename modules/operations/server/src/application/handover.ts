import { bangkokToday, handoverKind, type HandoverItem } from "@erpx/operations-server/domain/handover-time";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { WorkSnapshot } from "@erpx/work-projection-server/public/work-items";
import type {readablePost} from '@erpx/collaboration-server/public/social-source';
import type { staffPeople } from "@erpx/operations-server/public/staff-policy";
import type { readablePmsSource } from "@erpx/pms-server/public/pms/source";
import type { pmsSourceRecipients } from "@erpx/pms-server/public/pms/source";
import { type HandoverView, peopleInScope, type HandoverAcknowledgement } from '@erpx/operations-server/domain/handover';
import { BusinessRuleError, type Clock, type IdentifierSource } from '@erpx/platform-shared-server/index';
type Tail<Value extends unknown[]> = Value extends [
    unknown,
    ...infer Rest
] ? Rest : never;
type PortResult<Value, Effect> = Value extends Promise<infer Result> ? Promise<PortResult<Result, Effect>> : Value extends {
    bind(...args: never[]): unknown;
    run(): unknown;
} ? Effect : Value extends (...args: never[]) => unknown ? Value : Value extends readonly unknown[] ? {
    [Index in keyof Value]: PortResult<Value[Index], Effect>;
} : Value extends object ? {
    [Key in keyof Value]: PortResult<Value[Key], Effect>;
} : Value;
export interface HandoverRepository<Effect> {
    readHandoverViewVersions(companyId: string, ids: string[]): Promise<{
        results: ({
            id: string;
            version: number;
        })[];
    }>;
    readHandoverAcknowledgementRecipients(postId: string, author_id: string): Promise<{
        results: ({
            user_id: string;
        })[];
    }>;
    readHandoverAcknowledgementAcknowledgements(postId: string, version: number, ids: string[]): Promise<{
        results: ({
            user_id: string;
        })[];
    }>;
}
interface HandoverPorts<Effect> {
    repository: HandoverRepository<Effect>;
    clock: Clock;
    identifiers: IdentifierSource;
    prepare(holdingId: string): Promise<void>;
    production: boolean;
    batch(effects: Effect[]): Promise<unknown>;
    policyRead<Result>(key: string, read: () => Promise<Result>): Promise<Result>;
    policyNow(): number;
    // Stored daily-plan references resolved against the snapshot; the
    // handover only consumes type/id of the visible planned items.
    readDailyPlan(actor: WorkContext, date: string, snapshot: WorkSnapshot): Promise<{ items: { type: string; id: string }[] }>;
    readablePost(...args: Tail<Parameters<typeof readablePost>>): PortResult<ReturnType<typeof readablePost>, Effect>;
    staffPeople(...args: Tail<Parameters<typeof staffPeople>>): PortResult<ReturnType<typeof staffPeople>, Effect>;
    readablePmsSource(...args: Tail<Parameters<typeof readablePmsSource>>): PortResult<ReturnType<typeof readablePmsSource>, Effect>;
    pmsSourceRecipients(...args: Tail<Parameters<typeof pmsSourceRecipients>>): PortResult<ReturnType<typeof pmsSourceRecipients>, Effect>;
}
export function createHandoverApplication<Effect>(ports: HandoverPorts<Effect>) {
    const r = ports.repository;
    async function handoverView(actor: WorkContext, snapshot: WorkSnapshot, now = ports.clock.now()): Promise<HandoverView> {
        const date = bangkokToday(now);
        const tasks = snapshot.items.filter(item => ["staff_task", "pms"].includes(item.type) && item.status !== "cancelled" && item.status !== "draft");
        const [plan, people, pmsPeople] = await Promise.all([
            ports.readDailyPlan(actor, date, snapshot), ports.staffPeople(actor.companyId), ports.pmsSourceRecipients(actor),
        ]);
        const planned = new Set(plan.items.filter(item => item.type === "staff_task").map(item => item.id));
        const ids = tasks.filter(item => item.type === "staff_task").map(item => item.id), versions = ids.length ? (await r.readHandoverViewVersions(actor.companyId, ids)).results : [];
        const byId = new Map(versions.map(item => [item.id, Number(item.version)]));
        for (const item of tasks.filter(item => item.type === "pms")) {
            try {
                const source = await ports.readablePmsSource(actor, item.id);
                byId.set(item.id, Number(source.version));
            }
            catch (cause) {
                if (!(cause instanceof BusinessRuleError && cause.status === 404))
                    throw cause;
            }
        }
        const midnight = Date.parse(`${date}T00:00:00Z`) - 7 * 60 * 60000;
        const items: HandoverItem[] = tasks.flatMap(item => {
            const sourceVersion = byId.get(item.id);
            if (!sourceVersion)
                return [];
            const kind = handoverKind(item);
            if (kind === "completed" && item.updatedAt < midnight && !planned.has(item.id))
                return [];
            return [{ id: item.id, title: item.title, status: item.status, updatedAt: item.updatedAt, href: item.href,
                    nextAction: item.nextAction, blocker: item.blocker, kind, planned: planned.has(item.id), sourceVersion,
                    sourceKind: item.type === "pms" ? "pms_record" as const : "staff_task" as const }];
        }).sort((a, b) => Number(b.planned) - Number(a.planned) ||
            Number(b.kind === "blocked") - Number(a.kind === "blocked") || b.updatedAt - a.updatedAt).slice(0, 30);
        const unavailable = items.length === 0;
        const suggested = items.filter(item => item.planned || item.kind === "blocked" || item.kind === "completed");
        return { date, ownerKey: JSON.stringify([actor.companyId, actor.userId]), items, defaultIds: (suggested.length ? suggested : items.slice(0, 3))
                .slice(0, 5).map(item => item.id), people: [...new Map([...peopleInScope(actor, people).map(person => ({ id: person.user_id, name: person.legal_name })), ...pmsPeople].map(person => [person.id, person])).values()],
            unavailable, reason: unavailable && snapshot.unavailableSources.includes("Tasks") ? "Tasks are temporarily unavailable. Try again when they return."
                : items.length === 0 ? "No readable task work is available for a handover yet." : null };
    }
    async function handoverAcknowledgement(actor: WorkContext, postId: string): Promise<HandoverAcknowledgement> {
        const post = await ports.readablePost(actor, postId);
        if (post.purpose !== "handover" || post.audience_kind !== "participants")
            throw new BusinessRuleError(404, "HANDOVER_NOT_FOUND", "This handover is unavailable.");
        const recipients = (await r.readHandoverAcknowledgementRecipients(postId, post.author_id)).results;
        const ids = recipients.map(person => person.user_id);
        const acknowledgements = ids.length ? (await r.readHandoverAcknowledgementAcknowledgements(postId, post.version, ids)).results : [];
        const canAcknowledge = ids.includes(actor.userId);
        return { postId, postVersion: post.version, canAcknowledge, acknowledged: canAcknowledge && acknowledgements.some(item => item.user_id === actor.userId),
            recipientCount: ids.length, acknowledgedCount: acknowledgements.length };
    }
    return { handoverView, handoverAcknowledgement };
}
