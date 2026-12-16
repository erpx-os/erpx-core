import { z } from 'zod';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
import { BusinessRuleError, type Clock, type IdentifierSource } from '@erpx/platform-shared-server/index';
import { sourceType, type Row, type Source, type Card } from '@erpx/collaboration-server/domain/collaboration-work';
export interface CollaborationWorkRepository {
    recordRelations(actor: WorkContext): Promise<{
        results: Row[];
    }>;
    actionCards(actor: WorkContext): Promise<{
        results: Card[];
    }>;
    eligiblePeople(actor: WorkContext): Promise<{
        results: Row[];
    }>;
    actionHistory(actor: WorkContext, id: string): Promise<{
        results: Row[];
    }>;
}
interface OwnerCommands<Effect> {
    replay<Result = Record<string, unknown>>(actor: WorkContext, key: string, operation: string, id: string, input: unknown): Promise<Result | null>;
    commit<Result>(actor: WorkContext, key: string, operation: string, input: unknown, id: string, version: number, result: Result, effects: Effect[], scope?: Pick<WorkContext, 'companyId' | 'branchId' | 'departmentId'>): Promise<Result>;
}
interface CollaborationWorkPorts<Effect> {
    repository: CollaborationWorkRepository;
    commands: OwnerCommands<Effect>;
    clock: Clock;
    identifiers: IdentifierSource;
    requirePermission(actor: WorkContext, permission: string): WorkContext;
    sha256(value: string): string;
    readSourceRecord(actor: WorkContext, reference: {
        kind: Source["kind"];
        id: string;
    }): Promise<Omit<Source, "type">>;
    sourceRecordGuards(actor: WorkContext, key: string, source: Source, step: string): Promise<Effect[]>;
}
export function createCollaborationWorkApplication<Effect>(ports: CollaborationWorkPorts<Effect>) {
    const r = ports.repository;
    function access(a: WorkContext, write = false) {
        ports.requirePermission(a, write ? "records.write" : "records.read");
        if (!hasModuleAccess(a.modules, "collaboration"))
            throw new BusinessRuleError(403, "MODULE_FORBIDDEN", "Your current role cannot access Collaboration.");
    }
    async function source(a: WorkContext, type: z.infer<typeof sourceType>, id: string): Promise<Source> {
        const record = await ports.readSourceRecord(a, { kind: type, id });
        return { ...record, type, title: record.title };
    }
    async function visibleSource(a: WorkContext, type: z.infer<typeof sourceType>, id: string) {
        try {
            return await source(a, type, id);
        }
        catch (e) {
            if (e instanceof BusinessRuleError && [403, 404].includes(e.status))
                return null;
            throw e;
        }
    }
    async function collaborationWorkspace(a: WorkContext) {
        access(a);
        const relations = (await r.recordRelations(a)).results, cards = (await r.actionCards(a)).results, people = (await r.eligiblePeople(a)).results;
        const visible = [];
        for (const r of relations) {
            const left = await visibleSource(a, sourceType.parse(r.source_type), String(r.source_id)), right = await visibleSource(a, sourceType.parse(r.target_type), String(r.target_id));
            if (left && right) {
                visible.push(r);
            }
        }
        const visibleCards: Card[] = [];
        for (const card of cards) {
            const record = await visibleSource(a, sourceType.parse(card.source_type), String(card.source_id));
            if (record) visibleCards.push({ ...card, source_title: record.title, source_href: record.href });
        }
        return {
            relations: visible,
            cards: visibleCards,
            people,
            sourceTypes: sourceType.options.filter(kind=>kind!=='field_service_order'),
            canWrite: hasPermission(a, "records.write"),
            canReview: hasPermission(a, "records.review"),
        };
    }
    async function collaborationActionDetail(a: WorkContext, id: string) {
        const data = await collaborationWorkspace(a), card = data.cards.find((x) => x.id === id);
        if (!card)
            throw new BusinessRuleError(404, "ACTION_CARD_NOT_FOUND", "Action card not found.");
        return {
            ...data,
            card,
            history: (await r.actionHistory(a, id)).results,
        };
    }
    async function collaborationActionWork(a: WorkContext): Promise<WorkItem[]> {
        if (!hasPermission(a, "records.read") ||
            !hasModuleAccess(a.modules, "collaboration"))
            return [];
        const data = await collaborationWorkspace(a);
        return data.cards.map((c) => {
            const terminal = c.status !== "open", own = c.owner_id === a.userId && Number(c.owner_eligible) > 0, manage = hasPermission(a, "records.review");
            return {
                id: String(c.id),
                type: "collaboration_action" as const,
                title: String(c.title),
                detail: `${c.source_type} · ${c.source_id}`,
                href: "/collaboration",
                status: String(c.status),
                updatedAt: Number(c.updated_at),
                dueAt: Number(c.due_at),
                queue: terminal
                    ? ("completed" as const)
                    : own || manage
                        ? ("todo" as const)
                        : ("waiting" as const),
                canAct: !terminal && (own || manage),
                responsibleQueue: "Assigned action owner",
                nextAction: own
                    ? "Complete with evidence"
                    : "Review routing and source context",
                blocker: Number(c.owner_eligible)
                    ? null
                    : "Assigned owner is no longer eligible; reviewer reassignment is required",
                relationships: [
                    own
                        ? ("assigned" as const)
                        : c.created_by === a.userId
                            ? ("requested" as const)
                            : ("team" as const),
                ],
            };
        });
    }
    return { collaborationWorkspace, collaborationActionDetail, collaborationActionWork };
}
