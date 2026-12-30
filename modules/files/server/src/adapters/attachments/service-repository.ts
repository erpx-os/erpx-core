import { nativeFilesGuard, nativeFilesRead, nativeFilesReadAll, nativeWrite } from '../native-files-command';
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { hospitalityOwnerProjectionSources as legalProjectionSources } from "@erpx/legal-server/public/hospitality-owner-projection-sources";
import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { AttachmentSourceState, AttachmentComponentKind } from "@erpx/files-server/domain/attachments/types";
import type { SetRow, LinkRow } from "@erpx/files-server/domain/attachments/service-models";
export function repository(db: SqlDatabase, unit?: Readonly<{ companyId?: string; userId?: string; assignmentId?: string; holdingId?: string; holdingSlug?: string }>) {
    const scopeError = () => new ApiError(503, 'NATIVE_FILES_OFFLINE_ACTOR_UNAVAILABLE', 'The native Files offline actor is unavailable.');
    const unitCompany = unit?.companyId || undefined;
    const unitActor = (() => { const userId = unit?.userId, assignmentId = unit?.assignmentId; if (!userId && !assignmentId) return undefined; if (!userId || !assignmentId) throw scopeError(); return { userId, assignmentId }; })();
    const unitOptions = (unit?.holdingId || unit?.holdingSlug) ? { holdingId: unit.holdingId, holdingSlug: unit.holdingSlug } : undefined;
    const resolveActor = (actor?: Readonly<{ userId?: string; assignmentId?: string }>) => {
        if ((actor?.userId && unitActor?.userId && actor.userId !== unitActor.userId) || (actor?.assignmentId && unitActor?.assignmentId && actor.assignmentId !== unitActor.assignmentId)) throw scopeError();
        const userId = actor?.userId ?? unitActor?.userId, assignmentId = actor?.assignmentId ?? unitActor?.assignmentId;
        if ((userId || assignmentId) && (!userId || !assignmentId)) throw scopeError();
        return (userId && assignmentId) ? { userId, assignmentId } : undefined;
    };
    const checkCompany = (companyId?: string) => { if (companyId && unitCompany && companyId !== unitCompany) throw scopeError(); };
    const checkHolding = (holdingId?: string, holdingSlug?: string) => { if ((holdingId && unit?.holdingId && holdingId !== unit.holdingId) || (holdingSlug && unit?.holdingSlug && holdingSlug !== unit.holdingSlug)) throw scopeError(); };
    const checkFacts = (facts: unknown) => {
        if (!facts || typeof facts !== 'object') return;
        const f = facts as { companyId?: unknown; company_id?: unknown; userId?: unknown; assignmentId?: unknown; holdingId?: unknown; holdingSlug?: unknown; actor?: { companyId?: unknown; userId?: unknown; assignmentId?: unknown; holdingId?: unknown; holdingSlug?: unknown } };
        checkCompany(typeof f.companyId === 'string' ? f.companyId : typeof f.company_id === 'string' ? f.company_id : undefined);
        checkCompany(typeof f.actor?.companyId === 'string' ? f.actor.companyId : undefined);
        checkHolding(typeof f.holdingId === 'string' ? f.holdingId : undefined, typeof f.holdingSlug === 'string' ? f.holdingSlug : undefined);
        checkHolding(typeof f.actor?.holdingId === 'string' ? f.actor.holdingId : undefined, typeof f.actor?.holdingSlug === 'string' ? f.actor.holdingSlug : undefined);
        if ((typeof f.userId === 'string' && unitActor?.userId && f.userId !== unitActor.userId) || (typeof f.assignmentId === 'string' && unitActor?.assignmentId && f.assignmentId !== unitActor.assignmentId) || (typeof f.actor?.userId === 'string' && unitActor?.userId && f.actor.userId !== unitActor.userId) || (typeof f.actor?.assignmentId === 'string' && unitActor?.assignmentId && f.actor.assignmentId !== unitActor.assignmentId)) throw scopeError();
    };
    const guard = <T extends object>(repo: T): T => { const record = repo as Record<string, unknown>; for (const key of Object.keys(record)) { const fn = record[key]; if (typeof fn !== 'function') continue; record[key] = (facts?: unknown) => { checkFacts(facts); return (fn as (facts?: unknown) => unknown)(facts); }; } return repo; };
    const advisory = (key: string, actor?: Readonly<{ userId?: string; assignmentId?: string }>) => nativeFilesRead('RD_FILES_ADVISORY', [key], db, unitCompany, resolveActor(actor), unitOptions).then(() => ({ results: [] as Record<string, unknown>[] }));
    const native = (kind: string, values: unknown[], companyId?: string, actor?: Readonly<{ userId?: string; assignmentId?: string }>, options?: Readonly<{ systemActor?: boolean; holdingId?: string; holdingSlug?: string }>) => { checkCompany(companyId); return {
        first: <T = Record<string, unknown>>(column?: string): Promise<T | null> =>
            nativeFilesRead<T & Record<string, unknown>>(kind, values, db, companyId || unitCompany, resolveActor(actor), options ?? unitOptions).then(row => {
                if (!row) return null;
                return (column ? (row as Record<string, unknown>)[column] : row) as T;
            }),
        all: <T = Record<string, unknown>>() => nativeFilesReadAll<T>(kind, values, db, companyId || unitCompany, resolveActor(actor), options ?? unitOptions),
    }; };
    const systemCleanupOptions = () => { if (unitCompany || unitActor) throw scopeError(); const holdingId = unit?.holdingId, holdingSlug = unit?.holdingSlug; if (!holdingId || !holdingSlug) throw scopeError(); return { systemActor: true, holdingId, holdingSlug }; };
    const scanOptions = (facts: {holdingId?: string; holdingSlug?: string; systemActor?: boolean}) => {
        if (facts.systemActor) { checkHolding(facts.holdingId, facts.holdingSlug); return systemCleanupOptions(); }
        checkHolding(facts.holdingId, facts.holdingSlug);
        const holdingId = facts.holdingId ?? unit?.holdingId, holdingSlug = facts.holdingSlug ?? unit?.holdingSlug;
        if ((holdingId || holdingSlug) && !unitCompany) throw scopeError();
        return (holdingId || holdingSlug) ? {holdingId, holdingSlug} : undefined;
    };
    const scanWrite = (kind: string, values: unknown[], facts: {holdingId?: string; holdingSlug?: string; systemActor?: boolean; company_id?: unknown}) => {
        if (facts.systemActor) { checkHolding(facts.holdingId, facts.holdingSlug); const options = systemCleanupOptions(); const companyId = typeof facts.company_id === 'string' && facts.company_id ? facts.company_id : undefined; return nativeWrite(kind, values).withContext(companyId ? {...options, companyId} : options); }
        checkHolding(facts.holdingId, facts.holdingSlug);
        const effect = nativeWrite(kind, values);
        const holdingId = facts.holdingId ?? unit?.holdingId, holdingSlug = facts.holdingSlug ?? unit?.holdingSlug;
        if (!unitCompany && (holdingId || holdingSlug || unitActor)) throw scopeError();
        if (!holdingId && !holdingSlug && !unitCompany && !unitActor) return effect;
        const actor = resolveActor();
        return effect.withContext({companyId: unitCompany, userId: actor?.userId, assignmentId: actor?.assignmentId, holdingId, holdingSlug});
    };
    const cleanupWrite = (kind: string, values: unknown[]) => { const options = systemCleanupOptions(); return nativeWrite(kind, values).withContext({ db, ...options }); };
    const publicationWrite = (kind: string, values: unknown[]) => { const actor = resolveActor(); if (!unitCompany || !actor) throw scopeError(); return nativeWrite(kind, values).withContext({ db, companyId: unitCompany, userId: actor.userId, assignmentId: actor.assignmentId, holdingId: unit?.holdingId, holdingSlug: unit?.holdingSlug }); };
    const accessContext = (companyId: string, userId: string) => { if (!unitActor || typeof companyId !== 'string' || !companyId || (unitCompany && companyId !== unitCompany) || userId !== unitActor.userId) throw scopeError(); return { db, companyId, holdingId: unit?.holdingId, holdingSlug: unit?.holdingSlug, userId: unitActor.userId, assignmentId: unitActor.assignmentId }; };
    const repo = {
        readAttachmentSetAlias: (facts:{id:string;companyId:string;userId:string;assignmentId?:string}) => native('RD_FILES_SET_ALIAS', [`set-alias-${facts.id}`,facts.companyId,facts.userId,facts.id], facts.companyId, {userId: facts.userId, assignmentId: facts.assignmentId}).first<SetRow>(),
        stepAttachmentSetAlias: (facts:{id:string;companyId:string;userId:string;setId:string;now:number}) => nativeWrite('SR_001', [`set-alias-${facts.id}`,facts.userId,facts.id,facts.now,facts.setId,facts.companyId,facts.userId]),
        readAttachmentSets1: (facts: {
            id: string;
            companyId: string;
            userId?: string;
            assignmentId?: string;
        }) => { return nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID', [facts.id, facts.companyId], db, facts.companyId, resolveActor({userId: facts.userId, assignmentId: facts.assignmentId}), unitOptions); },
        readAttachmentLinks5: (facts: {
            id: string;
            companyId: string;
        }) => {
            return native('RD_FILES_SET_LINK_ROWS', [facts.id, facts.companyId], facts.companyId).all<LinkRow & {
                intent_original_name: string | null;
                intent_media_type: string | null;
            }>();
        },
        readAttachmentEvents6: (facts: {
            id: string;
            company_id: string;
        }) => {
            return nativeFilesRead<Record<string, unknown>>('RD_FILES_SANITIZATION_ATTESTED', [facts.id, facts.company_id], db, facts.company_id, unitActor, unitOptions);
        },
        readAttachmentSets7: (facts: {
            actor: WorkContext;
            input: {
                targetType: string;
                targetId: string;
                purposeKey?: string;
                componentKind?: AttachmentComponentKind;
                expectedTargetVersion?: number;
            };
            readOnly: boolean;
            leaveReview: boolean;
        }) => {
            const { actor, input, readOnly, leaveReview } = facts;
            const optional = [input.purposeKey || null, input.componentKind || null, input.expectedTargetVersion || null];
            const kind = readOnly ? 'RD_FILES_SETS_BOUND' : leaveReview ? 'RD_FILES_SETS_OPEN' : 'RD_FILES_SETS_OWN';
            const values = readOnly || leaveReview
                ? [actor.companyId, input.targetType, input.targetId, ...optional]
                : [actor.companyId, input.targetType, input.targetId, actor.userId, ...optional];
            return native(kind, values, actor.companyId).all<SetRow>();
        },
        lock8: (facts: {
            arg1: string;
            userId?: string;
            assignmentId?: string;
        }) => { return advisory(facts.arg1, {userId: facts.userId, assignmentId: facts.assignmentId}); },
        readAttachmentSets9: (facts: {
            id: string;
            companyId: string;
            userId?: string;
            assignmentId?: string;
        }) => { return nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID', [facts.id, facts.companyId], db, facts.companyId, resolveActor({userId: facts.userId, assignmentId: facts.assignmentId}), unitOptions); },
        readAttachmentEvents10: (facts: {
            id: string;
            companyId: string;
        }) => { return native('RD_FILES_COMPAT_SET_CREATED', [facts.id, facts.companyId], facts.companyId).first(); },
        readAttachmentSets11: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
            componentKind: "record" | "action" | "line" | "event" | "message" | "publication";
            componentRef: string | null;
            purposeKey: string;
            expectedTargetVersion: number;
            userId: string;
            assignmentId?: string;
            arg9: boolean;
        }) => {
            return native('RD_FILES_DRAFT_SET', [facts.companyId, facts.targetType, facts.targetId, facts.componentKind, facts.componentRef, facts.purposeKey, facts.expectedTargetVersion, facts.userId, facts.arg9], facts.companyId, {userId: facts.userId, assignmentId: facts.assignmentId}).first<SetRow>();
        },
        stepAttachmentSets12: (facts: {
            id: string;
            companyId: string;
            branchId: string | null;
            departmentId: string | null;
            targetType: string;
            targetId: string;
            componentKind: "record" | "action" | "line" | "event" | "message" | "publication";
            componentRef: string | null;
            purposeKey: string;
            expectedTargetVersion: number;
            version: number;
            classification: import("@erpx/files-server/domain/attachments/types").AttachmentClassification;
            arg13: string;
            key: string | null;
            versionValue15: number | null;
            retainUntil: null;
            destructionMode: "review" | null;
            requiredCount: number;
            maxFiles: number;
            userId: string;
            now: number;
        }) => {
            return nativeWrite('SR_002', [facts.id, facts.companyId, facts.branchId, facts.departmentId, facts.targetType, facts.targetId, facts.componentKind, facts.componentRef, facts.purposeKey, facts.expectedTargetVersion, facts.version, facts.classification, facts.arg13, facts.key, facts.versionValue15, facts.retainUntil, facts.destructionMode, facts.requiredCount, facts.maxFiles, facts.userId, facts.now, facts.now]);
        },
        stepAttachmentEvents13: (facts: {
            arg1: string;
            companyId: string;
            id: string;
            userId: string;
            arg5: "set.created";
            arg6: string;
            now: number;
        }) => { return nativeWrite('SR_003', [facts.arg1, facts.companyId, facts.id, facts.userId, facts.arg5, facts.arg6, facts.now]); },
        readAttachmentLinks14: (facts: {
            supersedesLinkId: string;
            companyId: string;
            target_type: string;
            target_id: string;
            purpose_key: string;
        }) => { return native('RD_FILES_SUPERSEDES_LINK', [facts.supersedesLinkId, facts.companyId, facts.target_type, facts.target_id, facts.purpose_key], facts.companyId).first(); },
        lock15: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readUploadIntents16: (facts: {
            token: string;
            companyId: string;
            userId: string;
        }) => {
            return native('RD_FILES_UPLOAD_INTENT_LINK', [facts.token, facts.companyId, facts.userId], facts.companyId).first<{
                attachment_set_id: string;
                attachment_link_id: string;
                original_name: string;
                media_type: string;
                declared_bytes: number;
                expires_at: number;
                caption: string | null;
                supersedes_link_id: string | null;
            }>();
        },
        readAttachmentLinks17: (facts: {
            setId: string;
            companyId: string;
        }) => { return nativeFilesRead<{ count: number | string }>('RD_FILES_DRAFT_LINK_COUNT', [facts.setId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        readAttachmentStorageLedger18: (facts: {
            companyId: string;
        }) => { return nativeFilesRead<Record<string,unknown>>('RD_FILES_USED_STORAGE',[facts.companyId],db,facts.companyId,unitActor,unitOptions); },
        readUploadIntents19: (facts: {
            companyId: string;
            now: number;
        }) => { return nativeFilesRead<Record<string,unknown>>('RD_FILES_PENDING_STORAGE',[facts.companyId,facts.now],db,facts.companyId,unitActor,unitOptions); },
        stepAttachmentLinks21: (facts: {
            linkId: string;
            setId: string;
            caption: string | null;
            arg4: string | null;
            userId: string;
            now: number;
            draftExpires: number;
        }) => { return nativeWrite('SR_004', [facts.linkId, facts.setId, facts.caption, facts.arg4, facts.userId, facts.now, facts.draftExpires]); },
        stepUploadIntents22: (facts: {
            token: string;
            target_type: string;
            target_id: string;
            purpose_key: string;
            filename: string;
            mediaType: string;
            bytes: number;
            objectKey: string;
            arg9: "pending";
            userId: string;
            reserveExpires: number;
            now: number;
            expected_target_version: number;
            setId: string;
            linkId: string;
            companyId: string;
        }) => {
            return nativeWrite('SR_005', [facts.token, facts.target_type, facts.target_id, facts.purpose_key, facts.filename, facts.mediaType, facts.bytes, facts.objectKey, facts.arg9, facts.userId, facts.reserveExpires, facts.now, facts.now, facts.expected_target_version, facts.setId, facts.linkId, facts.companyId, facts.objectKey]);
        },
        stepAttachmentLinks23: (facts: {
            token: string;
            linkId: string;
        }) => { return nativeWrite('SR_006', [facts.token, facts.linkId]); },
        stepAttachmentEvents24: (facts: {
            arg1: string;
            companyId: string;
            linkId: string;
            setId: string;
            userId: string;
            arg6: "file.reserved";
            arg7: string;
            now: number;
        }) => { return nativeWrite('SR_007', [facts.arg1, facts.companyId, facts.linkId, facts.setId, facts.userId, facts.arg6, facts.arg7, facts.now]); },
        readUploadIntents25: (facts: {
            uploadIntentId: string;
            userId: string;
            companyId: string;
            arg4: number;
        }) => {
            return native('RD_FILES_UPLOAD_INTENT_READY', [facts.uploadIntentId, facts.userId, facts.companyId, facts.arg4], facts.companyId).first<Record<string, unknown>>();
        },
        readAttachments26: (facts: {
            attachmentId: string;
            companyId: string;
        }) => { return nativeFilesRead<{ checksum_sha256: string; source_state: AttachmentSourceState }>('RD_FILES_ATTACHMENT_CHECKSUM', [facts.attachmentId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        lock27: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readUploadIntents28: (facts: {
            uploadIntentId: string;
            userId: string;
            companyId: string;
        }) => { return native('RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK', [facts.uploadIntentId, facts.userId, facts.companyId], facts.companyId).first<Record<string, unknown>>(); },
        readAttachments29: (facts: {
            attachmentId: string;
            companyId: string;
        }) => { return nativeFilesRead<{ checksum_sha256: string; source_state: AttachmentSourceState }>('RD_FILES_ATTACHMENT_CHECKSUM', [facts.attachmentId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        readAttachmentLinks30: (facts: {
            attachment_link_id: unknown;
            attachment_set_id: unknown;
            companyId: string;
        }) => {
            return native('RD_FILES_LINK_ATTACHMENT_ID', [facts.attachment_link_id, facts.attachment_set_id, facts.companyId], facts.companyId).first<{
                attachment_id: string | null;
            }>();
        },
        readAttachmentLinks31: (facts: {
            attachment_link_id: unknown;
            attachment_set_id: unknown;
            companyId: string;
        }) => {
            return native('RD_FILES_LINK_STATE_LOCK', [facts.attachment_link_id, facts.attachment_set_id, facts.companyId], facts.companyId).first<{
                state: string;
                set_id: string;
            }>();
        },
        readAttachmentSets32: (facts: {
            attachment_set_id: unknown;
            companyId: string;
        }) => { return nativeFilesRead<{ state: string }>('RD_FILES_SET_LOCK', [facts.attachment_set_id, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        stepAttachments33: (facts: {
            attachmentId: string;
            uploadIntentId: string;
            owner_type: unknown;
            owner_id: unknown;
            purpose: unknown;
            objectKey: string;
            revision: unknown;
            original_name: unknown;
            media_type: unknown;
            byteLength: number;
            checksum: string;
            userId: string;
            now: number;
            companyId: string;
            detected: "image/png" | "image/jpeg" | "image/webp" | "image/heic" | "image/heif" | "application/pdf" | "text/csv" | "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
        }) => {
            return nativeWrite('SR_008', [facts.attachmentId, facts.uploadIntentId, facts.owner_type, facts.owner_id, facts.purpose, facts.objectKey, facts.revision, facts.original_name, facts.media_type, facts.byteLength, facts.checksum, facts.userId, facts.now, facts.companyId, facts.detected]);
        },
        stepUploadIntents34: (facts: {
            byteLength: number;
            checksum: string;
            detected: "image/png" | "image/jpeg" | "image/webp" | "image/heic" | "image/heif" | "application/pdf" | "text/csv" | "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
            objectKey: string;
            now: number;
            uploadIntentId: string;
            companyId: string;
        }) => { return nativeWrite('SR_009', [facts.byteLength, facts.checksum, facts.detected, facts.objectKey, facts.now, facts.uploadIntentId, facts.companyId]); },
        stepAttachmentLinks35: (facts: {
            attachmentId: string;
            attachment_link_id: unknown;
            companyId: string;
            ownerType: unknown;
        }) => {
            const kind = facts.ownerType === "leave_request" ? 'SR_057' : 'SR_056';
            return nativeWrite(kind, [facts.attachmentId, facts.attachment_link_id, facts.companyId]);
        },
        stepAttachmentScanAttempts36: (facts: {
            arg1: string;
            attachmentId: string;
            now: number;
        }) => { return nativeWrite('SR_010', [facts.arg1, facts.attachmentId, facts.now]); },
        stepAttachmentStorageLedger37: (facts: {
            arg1: string;
            companyId: string;
            attachmentId: string;
            objectKey: string;
            byteLength: number;
            now: number;
        }) => { return nativeWrite('SR_011', [facts.arg1, facts.companyId, facts.attachmentId, facts.objectKey, facts.byteLength, facts.now]); },
        stepAttachmentEvents38: (facts: {
            arg1: string;
            companyId: string;
            attachmentId: string;
            attachment_link_id: unknown;
            attachment_set_id: unknown;
            userId: string;
            arg7: "file.quarantined";
            arg8: string;
            now: number;
        }) => { return nativeWrite('SR_012', [facts.arg1, facts.companyId, facts.attachmentId, facts.attachment_link_id, facts.attachment_set_id, facts.userId, facts.arg7, facts.arg8, facts.now]); },
        readAttachmentLinks39: (facts: {
            linkId: string;
            companyId: string;
        }) => {
            return native('RD_FILES_LINK_PROJECTION', [facts.linkId, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        readAttachmentScanAttempts40: (facts: {
            attachment_id: unknown;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_SCAN_ATTEMPT', [facts.attachment_id], db, unitCompany, unitActor, unitOptions); },
        writeAttachmentAccessEvents41: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            linkId: string;
            userId: string;
            arg6: number;
        }) => { const ctx = accessContext(facts.companyId, facts.userId); return nativeWrite('SR_013', [facts.arg1, facts.companyId, facts.attachment_id, facts.linkId, facts.userId, facts.arg6, facts.attachment_id]).withContext(ctx).run(); },
        readAttachmentLinks42: (facts: {
            linkId: string;
            companyId: string;
        }) => {
            return native('RD_FILES_LINK_SOURCE', [facts.linkId, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        writeAttachmentAccessEvents43: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            linkId: string;
            userId: string;
            variant: "original" | "preview";
            arg7: number;
        }) => { const ctx = accessContext(facts.companyId, facts.userId); return nativeWrite('SR_014', [facts.arg1, facts.companyId, facts.attachment_id, facts.linkId, facts.userId, facts.variant, facts.arg7]).withContext(ctx).run(); },
        writeAttachmentAccessEvents44: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            linkId: string;
            userId: string;
            variant: "original" | "preview";
            arg7: string;
            arg8: number;
        }) => { const ctx = accessContext(facts.companyId, facts.userId); return nativeWrite('SR_015', [facts.arg1, facts.companyId, facts.attachment_id, facts.linkId, facts.userId, facts.variant, facts.arg7, facts.arg8]).withContext(ctx).run(); },
        lock49: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readAttachmentEvents50: (facts: {
            eventId: string;
            companyId: string;
            userId: string;
        }) => { return native('RD_FILES_SANITIZATION_EVENT', [facts.eventId, facts.companyId, facts.userId], facts.companyId).first<{
            set_id: string | null;
            details_json: string;
        }>(); },
        readAttachmentSets51: (facts: {
            setId: string;
            companyId: string;
        }) => { return nativeFilesRead<{ state: string }>('RD_FILES_SET_LOCK', [facts.setId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        readAttachmentLinks52: (facts: {
            setId: string;
            companyId: string;
        }) => {
            return native('RD_FILES_DRAFT_LINKS', [facts.setId, facts.companyId], facts.companyId).all<{
                id: string;
                source_id: string | null;
                original_name: string | null;
                checksum_sha256: string | null;
                media_type: string | null;
                bytes: number | null;
                source_state: AttachmentSourceState | null;
                caption: string | null;
            }>();
        },
        stepAttachmentEvents53: (facts: {
            eventId: string;
            companyId: string;
            setId: string;
            userId: string;
            arg5: "sanitization.attested";
            details: string;
            now: number;
        }) => { return nativeWrite('SR_016', [facts.eventId, facts.companyId, facts.setId, facts.userId, facts.arg5, facts.details, facts.now]); },
        stepAttachmentSets54: (facts: {
            now: number;
            setId: string;
            companyId: string;
        }) => { return nativeWrite('SR_017', [facts.now, facts.setId, facts.companyId]); },
        readAttachmentLinks55: (facts: {
            sourceLinkId: string;
            companyId: string;
        }) => {
            return native('RD_FILES_LINK_SOURCE_STATE', [facts.sourceLinkId, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        lock56: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readAttachmentSets57: (facts: {
            setId: string;
            companyId: string;
        }) => { return nativeFilesRead<SetRow>('RD_FILES_SET_BY_ID_FOR_UPDATE', [facts.setId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        readAttachmentLinks58: (facts: {
            id: string;
            companyId: string;
        }) => { return native('RD_FILES_LINK_CAPTION', [facts.id, facts.companyId], facts.companyId).first<{
            set_id: string;
            attachment_id: string;
            caption: string | null;
        }>(); },
        readAttachmentLinks59: (facts: {
            setId: string;
            attachment_id: unknown;
            companyId: string;
        }) => { return native('RD_FILES_LINK_BY_ATTACHMENT', [facts.setId, facts.attachment_id, facts.companyId], facts.companyId).first<{
            id: string;
        }>(); },
        readAttachmentLinks60: (facts: {
            setId: string;
            companyId: string;
        }) => { return nativeFilesRead<{ count: number | string }>('RD_FILES_DRAFT_LINK_COUNT', [facts.setId, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        stepAttachmentLinks61: (facts: {
            id: string;
            setId: string;
            attachment_id: unknown;
            caption: string | null;
            userId: string;
            now: number;
            arg7: number;
        }) => { return nativeWrite('SR_018', [facts.id, facts.setId, facts.attachment_id, facts.caption, facts.userId, facts.now, facts.arg7]); },
        stepAttachmentEvents62: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            id: string;
            setId: string;
            userId: string;
            arg7: "link.reused";
            arg8: string;
            now: number;
        }) => { return nativeWrite('SR_019', [facts.arg1, facts.companyId, facts.attachment_id, facts.id, facts.setId, facts.userId, facts.arg7, facts.arg8, facts.now]); },
        readAttachmentSets63: (facts: {
            companyId: string;
            setIds: (string)[];
        }) => {
            return native('RD_FILES_DRAFT_SET_COUNT', [facts.companyId, JSON.stringify(facts.setIds)], facts.companyId).first("count");
        },
        readAttachmentLinks64: (facts: {
            id: string;
            companyId: string;
        }) => {
            return native('RD_FILES_DRAFT_LINK_ROWS', [facts.id, facts.companyId], facts.companyId).all<{
                link_id: string;
                attachment_id: string | null;
                checksum_sha256: string | null;
                media_type: string | null;
                bytes: number | null;
                source_state: AttachmentSourceState | null;
            }>();
        },
        readAttachmentEvents65: (facts: {
            id: string;
            companyId: string;
        }) => {
            return nativeFilesRead<Record<string, unknown>>('RD_FILES_SANITIZATION_ATTESTED', [facts.id, facts.companyId], db, facts.companyId, unitActor, unitOptions);
        },
        stepAttachmentLinks66: (facts: {
            now: number;
            bindingType: string;
            bindingId: string;
            link_id: string;
            companyId: string;
        }) => { return nativeWrite('SR_058', [facts.now, facts.bindingType, facts.bindingId, facts.link_id, facts.companyId]); },
        stepAttachmentSets67: (facts: {
            now: number;
            commandId: string;
            id: string;
            companyId: string;
        }) => { return nativeWrite('SR_020', [facts.now, facts.commandId, facts.now, facts.id, facts.companyId]); },
        stepAttachmentEvents68: (facts: {
            arg1: string;
            companyId: string;
            id: string;
            userId: string;
            arg5: "set.bound";
            arg6: string;
            now: number;
        }) => { return nativeWrite('SR_021', [facts.arg1, facts.companyId, facts.id, facts.userId, facts.arg5, facts.arg6, facts.now]); },
        readAttachmentLinks75: (facts: {
            sourceLinkId: string;
            companyId: string;
        }) => {
            return native('RD_FILES_BOUND_LINK_SOURCE', [facts.sourceLinkId, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        readAttachmentPublications76: (facts: {
            id: string;
            companyId: string;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_PUBLICATION_BY_ID', [facts.id, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        lock77: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readAttachmentPublications78: (facts: {
            id: string;
            companyId: string;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_PUBLICATION_BY_ID', [facts.id, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        readAttachmentPublications79: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
        }) => { return native('RD_FILES_PUBLICATION_NEXT_REVISION', [facts.companyId, facts.targetType, facts.targetId], facts.companyId).first("next_revision"); },
        stepAttachmentPublications80: (facts: {
            id: string;
            companyId: string;
            sourceLinkId: string;
            targetType: string;
            targetId: string;
            key: string;
            preview_media_type: unknown;
            checksum: string;
            byteLength: number;
            alt: string;
            ordinal: number;
            revision: number;
            userId: string;
            now: number;
        }) => {
            return publicationWrite('SR_022', [facts.id, facts.companyId, facts.sourceLinkId, facts.targetType, facts.targetId, facts.key, facts.preview_media_type, facts.checksum, facts.byteLength, facts.alt, facts.ordinal, facts.revision, facts.userId, facts.now]);
        },
        stepAttachmentPublicationOrders81: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
            userId: string;
            now: number;
        }) => { return publicationWrite('SR_023', [facts.companyId, facts.targetType, facts.targetId, facts.userId, facts.now]); },
        stepAttachmentStorageLedger82: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            key: string;
            byteLength: number;
            now: number;
        }) => { return publicationWrite('SR_024', [facts.arg1, facts.companyId, facts.attachment_id, facts.key, facts.byteLength, facts.now]); },
        stepAttachmentEvents83: (facts: {
            arg1: string;
            companyId: string;
            attachment_id: unknown;
            sourceLinkId: string;
            userId: string;
            arg6: "publication.created";
            arg7: string;
            now: number;
        }) => { return publicationWrite('SR_025', [facts.arg1, facts.companyId, facts.attachment_id, facts.sourceLinkId, facts.userId, facts.arg6, facts.arg7, facts.now]); },
        readAttachmentPublications84: (facts: {
            id: string;
        }) => { return native('RD_FILES_PUBLICATION_DERIVATIVE_BY_ID', [facts.id], undefined).first<Record<string, unknown>>(); },
        readAttachmentPublications85: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
            canManage: boolean;
        }) => {
            return (facts.canManage
                ? native('RD_FILES_PUBLICATION_LIST_MANAGE', [facts.companyId, facts.targetType, facts.targetId], facts.companyId)
                : native('RD_FILES_PUBLICATION_LIST_APPROVED', [facts.companyId, facts.targetType, facts.targetId], facts.companyId)).all<Record<string, unknown>>();
        },
        readAttachmentPublicationOrders86: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
        }) => { return nativeFilesRead<{ version: number }>('RD_FILES_PUBLICATION_ORDER_VERSION', [facts.companyId, facts.targetType, facts.targetId], db, facts.companyId, unitActor, unitOptions); },
        readPublicationRevocation: (facts:{eventId:string;companyId:string;userId:string;publicationId:string;reason:string;}) => native('RD_FILES_PUBLICATION_REVOCATION_EVENT', [facts.publicationId,facts.reason,facts.eventId,facts.companyId,facts.userId], facts.companyId).first<{id:string}>(),
        readAttachmentPublications87: (facts: {
            id: string;
            companyId: string;
        }) => {
            return native('RD_FILES_PUBLICATION_SETTINGS', [facts.id, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        readAttachmentPublications88: (facts: {
            id: string;
            companyId: string;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE', [facts.id, facts.companyId], db, facts.companyId, unitActor, unitOptions); },
        stepAttachmentPublications89: (facts: {
            userId: string;
            now: number;
            text: string;
            id: string;
            companyId: string;
        }) => { return publicationWrite('SR_026', [facts.userId, facts.now, facts.text, facts.id, facts.companyId]); },
        stepAttachmentEvents90: (facts: {
            arg1: string;
            companyId: string;
            source_link_id: unknown;
            userId: string;
            arg5: "publication.revoked";
            arg6: string;
            now: number;
        }) => { return publicationWrite('SR_027', [facts.arg1, facts.companyId, facts.source_link_id, facts.userId, facts.arg5, facts.arg6, facts.now]); },
        lock92: (facts: {
            arg1: string;
        }) => { return advisory(facts.arg1); },
        readAttachmentEvents93: (facts: {
            eventId: string;
            companyId: string;
            userId: string;
        }) => { return native('RD_FILES_PUBLICATION_REORDER_EVENT', [facts.eventId, facts.companyId, facts.userId], facts.companyId).first<{
            details_json: string;
        }>(); },
        readAttachmentPublicationOrders94: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
        }) => { return native('RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE', [facts.companyId, facts.targetType, facts.targetId], facts.companyId).first<{
            version: number;
        }>(); },
        readAttachmentPublications95: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
        }) => { return native('RD_FILES_PUBLICATION_IDS', [facts.companyId, facts.targetType, facts.targetId], facts.companyId).all<{
            id: string;
        }>(); },
        stepAttachmentPublications96: (facts: {
            ordinal: number;
            id: string;
            companyId: string;
        }) => { return nativeWrite('SR_028', [facts.ordinal, facts.id, facts.companyId]); },
        stepAttachmentPublicationOrders97: (facts: {
            companyId: string;
            targetType: string;
            targetId: string;
            userId: string;
            now: number;
            expectedVersion: number;
        }) => { return nativeWrite('SR_029', [facts.companyId, facts.targetType, facts.targetId, facts.userId, facts.now, facts.expectedVersion]); },
        stepAttachmentEvents98: (facts: {
            eventId: string;
            companyId: string;
            userId: string;
            arg4: "publication.reordered";
            arg5: string;
            now: number;
        }) => { return nativeWrite('SR_030', [facts.eventId, facts.companyId, facts.userId, facts.arg4, facts.arg5, facts.now]); },
        readAttachmentPublications99: (facts: {
            id: string;
            companyId: string;
        }) => {
            return native('RD_FILES_PUBLICATION_DETAIL', [facts.id, facts.companyId], facts.companyId).first<Record<string, unknown>>();
        },
        readAttachmentPublications100: (facts: {
            id: string;
            companyId: string;
        }) => { return native('RD_FILES_PUBLICATION_STATE_LOCK', [facts.id, facts.companyId], facts.companyId).first<{
            state: string;
        }>(); },
        stepAttachmentPublications102: (facts: {
            userId: string;
            now: number;
            id: string;
            companyId: string;
        }) => { return nativeWrite('SR_031', [facts.userId, facts.now, facts.id, facts.companyId]); },
        stepAttachmentEvents103: (facts: {
            arg1: string;
            companyId: string;
            source_link_id: unknown;
            userId: string;
            arg5: "publication.approved";
            arg6: string;
            now: number;
        }) => { return nativeWrite('SR_032', [facts.arg1, facts.companyId, facts.source_link_id, facts.userId, facts.arg5, facts.arg6, facts.now]); },
        readAttachmentPublications105: (facts: {
            id: string;
        }) => { return native('RD_FILES_PUBLICATION_APPROVED_DERIVATIVE', [facts.id], undefined, undefined, {systemActor:true}).first<{
            derivative_object_key: string;
            derivative_media_type: string;
            derivative_checksum_sha256: string;
            alt_text: string;
            revision: number;
        }>(); },
        legacyScanGuard: (facts: {sourceId:string;jobId:string;lease:string;holdingId?:string;holdingSlug?:string;systemActor?:boolean}) => { if (facts.systemActor) { checkHolding(facts.holdingId, facts.holdingSlug); const options = systemCleanupOptions(); return nativeWrite('RD_FILES_ASSERT_LEGACY_SCAN',[facts.sourceId,facts.jobId,facts.lease]).withContext({db, ...options}); } const effect = nativeWrite('RD_FILES_ASSERT_LEGACY_SCAN',[facts.sourceId,facts.jobId,facts.lease]).withContext({db}); checkHolding(facts.holdingId, facts.holdingSlug); const holdingId = facts.holdingId ?? unit?.holdingId, holdingSlug = facts.holdingSlug ?? unit?.holdingSlug; if (!unitCompany && (holdingId || holdingSlug || unitActor)) throw scopeError(); if (!holdingId && !holdingSlug && !unitCompany && !unitActor) return effect; const actor = resolveActor(); return effect.withContext({companyId: unitCompany, userId: actor?.userId, assignmentId: actor?.assignmentId, holdingId, holdingSlug}); },
        legacyScanMark: (facts: {sourceId:string;holdingId?:string;holdingSlug?:string;systemActor?:boolean}) => scanWrite('SR_033', [facts.sourceId], facts),
        readAttachmentScanAttempts106: (facts: {
            now: number;
            arg2: number;
            lease: string;
            arg4: string | null;
            arg5: string | null;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => {
            return nativeFilesRead<Record<string, unknown>>('RD_FILES_CLAIM_LEGACY_SCAN',[facts.now, facts.arg2, facts.lease, facts.arg4],db,unitCompany,unitActor,scanOptions(facts));
        },
        readAttachments107: (facts: {
            attachment_id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_ATTACHMENT_STAR', [facts.attachment_id], db, unitCompany, unitActor, scanOptions(facts)); },
        stepAttachmentScanAttempts109: (facts: {
            engine: string;
            signature: string | null;
            definitionUpdatedAt: number;
            arg4: number;
            id: unknown;
            lease: string;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_034', [facts.engine, facts.signature, facts.definitionUpdatedAt, facts.arg4, facts.id, facts.lease], facts); },
        stepAttachments110: (facts: {
            detected: "image/png" | "image/jpeg" | "image/webp" | "image/heic" | "image/heif" | "application/pdf" | "text/csv" | "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
            arg2: number;
            definitionUpdatedAt: number;
            id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_035', [facts.detected, facts.arg2, facts.definitionUpdatedAt, facts.id], facts); },
        stepAttachmentEvents111: (facts: {
            arg1: string;
            company_id: unknown;
            id: unknown;
            arg4: "system:jobs";
            arg5: "scan.malware_rejected";
            arg6: string;
            arg7: number;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_036', [facts.arg1, facts.company_id, facts.id, facts.arg4, facts.arg5, facts.arg6, facts.arg7], facts); },
        stepAttachmentScanAttempts112: (facts: {
            engine: string;
            definitionUpdatedAt: number;
            completed: number;
            id: unknown;
            lease: string;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_037', [facts.engine, facts.definitionUpdatedAt, facts.completed, facts.id, facts.lease], facts); },
        stepAttachments113: (facts: {
            detected: "image/png" | "image/jpeg" | "image/webp" | "image/heic" | "image/heif" | "application/pdf" | "text/csv" | "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
            completed: number;
            definitionUpdatedAt: number;
            previewKey: string | null;
            arg5: "image/jpeg" | "image/webp" | null;
            previewChecksum: string | null;
            arg7: number | null;
            id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_038', [facts.detected, facts.completed, facts.definitionUpdatedAt, facts.previewKey, facts.arg5, facts.previewChecksum, facts.arg7, facts.id], facts); },
        stepUploadIntents114: (facts: {
            completed: number;
            upload_id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_039', [facts.completed, facts.upload_id], facts); },
        stepAttachmentLinks115: (facts: {
            arg1: number;
            upload_id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_040', [facts.arg1, facts.upload_id], facts); },
        stepAttachmentEvents116: (facts: {
            arg1: string;
            company_id: unknown;
            id: unknown;
            arg4: "system:jobs";
            arg5: "scan.available";
            arg6: string;
            completed: number;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_041', [facts.arg1, facts.company_id, facts.id, facts.arg4, facts.arg5, facts.arg6, facts.completed], facts); },
        stepAttachmentStorageLedger117: (facts: {
            arg1: string;
            company_id: unknown;
            id: unknown;
            previewKey: string;
            byteLength: number;
            completed: number;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_042', [facts.arg1, facts.company_id, facts.id, facts.previewKey, facts.byteLength, facts.completed], facts); },
        stepAttachmentScanAttempts118: (facts: {
            code: string;
            completed: number;
            id: unknown;
            lease: string;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_043', [facts.code, facts.completed, facts.id, facts.lease], facts); },
        stepAttachments119: (facts: {
            id: unknown;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_044', [facts.id], facts); },
        stepAttachmentEvents120: (facts: {
            arg1: string;
            company_id: unknown;
            id: unknown;
            arg4: "system:jobs";
            arg5: "scan.error";
            arg6: string;
            completed: number;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_045', [facts.arg1, facts.company_id, facts.id, facts.arg4, facts.arg5, facts.arg6, facts.completed], facts); },
        stepAttachmentScanAttempts121: (facts: {
            arg1: string;
            id: unknown;
            arg3: number;
            arg4: number;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => { return scanWrite('SR_046', [facts.arg1, facts.id, facts.arg3, facts.arg4], facts); },
        readAttachments122: (facts: {
            attachmentId: string;
            holdingId?: string;
            holdingSlug?: string;
            systemActor?: boolean;
        }) => {
            if (facts.systemActor || (!unitCompany && !unitActor && unit?.holdingId && unit?.holdingSlug)) { checkHolding(facts.holdingId, facts.holdingSlug); return nativeFilesRead<{source_state: AttachmentSourceState}>('RD_FILES_SOURCE_STATE', [facts.attachmentId], db, undefined, undefined, systemCleanupOptions()); }
            return native('RD_FILES_SOURCE_STATE', [facts.attachmentId], undefined).first<{
                source_state: AttachmentSourceState;
            }>();
        },
        readAttachments123: (facts: {
            attachmentId: string;
        }) => { return nativeFilesRead<{source_state: string; legal_hold: number}>('RD_FILES_SOURCE_STATE_HOLD', [facts.attachmentId], db, undefined, undefined, systemCleanupOptions()); },
        readAttachmentLinks124: (facts: {
            now: number;
            attachmentId: string;
        }) => nativeFilesRead<{active_links: number; closed_due_links: number; review_obligations: number; retain_until: number | null}>('RD_FILES_LINK_RETENTION', [facts.now, facts.attachmentId], db, undefined, undefined, systemCleanupOptions()),
        readAttachmentSets126: (facts: {
            now: number;
            arg2: number;
        }) => {
            return nativeFilesReadAll<{company_id: string; target_id: string}>('RD_FILES_DRAFT_SET_TARGETS', [facts.now, facts.arg2], db, undefined, undefined, systemCleanupOptions());
        },
        readAttachments138: (facts: {
            now: number;
        }) => {
            return nativeFilesReadAll<{id:string}>('RD_FILES_ORPHAN_CLEANUP_CANDIDATES',[facts.now, facts.now],db,undefined,undefined,systemCleanupOptions());
        },
        lock139: (facts: {
            arg1: string;
        }) => { return nativeFilesRead('RD_FILES_ADVISORY', [facts.arg1], db, undefined, undefined, systemCleanupOptions()).then(() => ({ results: [] as Record<string, unknown>[] })); },
        lock140: () => { return nativeFilesRead('RD_FILES_LEGAL_ADVISORY', [], db, undefined, undefined, systemCleanupOptions()).then(() => ({ results: [] as Record<string, unknown>[] })); },
        readAttachments141: (facts: {
            id: string;
        }) => { return nativeFilesRead<{id: string}>('RD_FILES_ATTACHMENT_AVAILABLE_LOCK', [facts.id], db, undefined, undefined, systemCleanupOptions()); },
        readAttachments142: (facts: {
            now: number;
            id: string;
        }) => { return cleanupWrite('SR_051', [facts.now, facts.id]).first<{
            company_id: string;
        }>(); },
        writeAttachmentStorageLedger143: (facts: {
            now: number;
            id: string;
        }) => { return cleanupWrite('SR_052', [facts.now, facts.id]).run(); },
        writeAttachmentEvents144: (facts: {
            arg1: string;
            company_id: string;
            id: string;
            now: number;
        }) => { return cleanupWrite('SR_053', [facts.arg1, facts.company_id, facts.id, facts.now]).run(); },
        readAttachments145: () => {
            return nativeFilesReadAll<{id: string; company_id: string; object_key: string; preview_object_key: string | null}>('RD_FILES_ATTACHMENT_OBJECT_KEYS', [], db, undefined, undefined, systemCleanupOptions());
        },
        readAttachments148: (facts: {
            id: string;
        }) => { return nativeFilesRead<{company_id: string; object_key: string; preview_object_key: string | null; source_state: string; legal_hold: number}>('RD_FILES_ATTACHMENT_LOCK', [facts.id], db, undefined, undefined, systemCleanupOptions()); },
        readAttachmentEvents149: (facts: {
            id: string;
        }) => { return nativeFilesRead<Record<string, unknown>>('RD_FILES_SOURCE_BYTES_DELETED', [facts.id], db, undefined, undefined, systemCleanupOptions()); },
        readAttachmentStorageLedger150: (facts: {
            id: string;
        }) => { return nativeFilesReadAll<{object_key: string}>('RD_FILES_LEDGER_OBJECT_KEYS', [facts.id], db, undefined, undefined, systemCleanupOptions()); },
        writeAttachmentEvents151: (facts: {
            eventId: string;
            company_id: string;
            id: string;
            arg4: number;
        }) => { return cleanupWrite('SR_054', [facts.eventId, facts.company_id, facts.id, facts.arg4]).run(); },
        writeAttachmentEvents152: (facts: {
            arg1: string;
            id: string;
            arg3: string;
            arg4: number;
        }) => { return cleanupWrite('SR_055', [facts.arg1, facts.id, facts.arg3, facts.arg4, facts.id]).run(); },
        bindingGuard1: (facts: {
            commandId: string;
            step: string;
            values: (string | number | null)[];
        }) => nativeFilesGuard('files_guard_binding_sanitization', facts.commandId, facts.step, facts.values),
        bindingGuard2: (facts: {
            commandId: string;
            step: string;
            values: (string | number | null)[];
            historicalLeave: boolean;
        }) => nativeFilesGuard(facts.historicalLeave ? 'files_guard_binding_set_version_le' : 'files_guard_binding_set_version', facts.commandId, facts.step, facts.values),
        bindingGuard3: (facts: {
            commandId: string;
            step: string;
            values: (string | number | null)[];
        }) => nativeFilesGuard('files_guard_binding_link_attachment', facts.commandId, facts.step, facts.values) };
    return guard(repo);
}
