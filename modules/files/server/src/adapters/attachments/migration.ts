import { nativeFilesRead, nativeFilesReadAll, nativeWrite, resolveNativeEffects } from '../native-files-command';
import { legacyAttachmentOwnerScope, legacyHoldingBrandCompanies } from '@erpx/files-server/adapters/attachments/migration-owner-sources';
import type { HoldingIdentity } from '@erpx/records-server/public/attachment-migration-owner';
import { attachmentMigrationcollaboration } from '@erpx/collaboration-server/public/attachment-migration-facts';
import { attachmentMigrationlegal } from '@erpx/legal-server/public/attachment-migration-facts';
import { attachmentMigrationpos } from '@erpx/pos-server/public/attachment-migration-facts';
import { attachmentMigrationpeoplepayroll } from '@erpx/people-payroll-server/public/attachment-migration-facts';
import "server-only";
import { createHash } from "node:crypto";
import sharp from "sharp";
import type { FileStore, SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { attachmentPolicy, attachmentRetentionSnapshot } from "@erpx/files-server/public/attachments/policy";
import { legacyAttachmentPolicy } from "@erpx/files-server/public/attachments/legacy-policy";
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import type { LegacySource } from '@erpx/files-server/domain/attachments/migration';
import { createAttachmentMigrationApplication, type AttachmentMigrationRepository } from '@erpx/files-server/application/attachments-migration';
function application(db: SqlDatabase, context?: HoldingIdentity) {
    const database = db;
    const native = (kind: string, values: unknown[] = [], companyId?: string) => ({
        first: (column?: string): Promise<any> => nativeFilesRead<Record<string, unknown>>(kind, values, database, companyId, undefined, { systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }).then(row => row && column ? row[column] : row),
        all: <T = Record<string, unknown>>() => nativeFilesReadAll<T>(kind, values, database, companyId, undefined, { systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }),
    });
    const repository: AttachmentMigrationRepository<SqlStatement> = { readBackfillSpecializedAttachmentsMessaging() { return attachmentMigrationcollaboration(database).readBackfillSpecializedAttachmentsMessaging(); },
        readBackfillSpecializedAttachmentsDocuments() { return attachmentMigrationlegal(database).readBackfillSpecializedAttachmentsDocuments(); },
        readBackfillSpecializedAttachmentsExternal() { return attachmentMigrationlegal(database).readBackfillSpecializedAttachmentsExternal(); },
        readBackfillSpecializedAttachmentsImages() { return attachmentMigrationpos(database).readBackfillSpecializedAttachmentsImages(); },
        stageBackfillSpecializedAttachmentsEffect(setId: string, companyId: string, branchId: string | null, departmentId: string | null, targetType: "messaging_room" | "legal_item" | "product", targetId: string, componentKind: "record" | "action" | "line" | "event" | "message" | "publication", componentRef: string, purposeKey: string, targetVersion: number, version: number, classification: import("@erpx/files-server/domain/attachments/types").AttachmentClassification, value: string, key: string | null, version2: number | null, retainUntil: null, destructionMode: "review" | null, requiredCount: number, maxFiles: number, createdBy: string, createdAt: number, now: number) {
            return nativeWrite('MIG_001', [setId, companyId, branchId, departmentId, targetType, targetId, componentKind, componentRef, purposeKey, targetVersion, version, classification, value, key, version2, retainUntil, destructionMode, requiredCount, maxFiles, createdBy, createdAt, now]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillSpecializedAttachmentsEffect2(linkId: string, setId: string, createdBy: string, createdAt: number, expiresAt: number) { return nativeWrite('MIG_002', [linkId, setId, createdBy, createdAt, expiresAt]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect3(uploadId: string, targetType: "messaging_room" | "legal_item" | "product", targetId: string, purposeKey: string, originalName: string, mediaType: string, bytes: number, bytes2: number, checksum: string, objectKey: string, objectKey2: string, revision: number, createdBy: string, expiresAt: number, createdAt: number, now: number, targetVersion: number, setId: string, linkId: string, companyId: string, objectKey3: string) {
            return nativeWrite('MIG_003', [uploadId, targetType, targetId, purposeKey, originalName, mediaType, bytes, bytes2, checksum, objectKey, objectKey2, revision, createdBy, expiresAt, createdAt, now, targetVersion, setId, linkId, companyId, objectKey3]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillSpecializedAttachmentsEffect4(uploadId: string, linkId: string) { return nativeWrite('MIG_004', [uploadId, linkId]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect5(attachmentId: string, uploadId: string, targetType: "messaging_room" | "legal_item" | "product", targetId: string, purposeKey: string, objectKey: string, revision: number, originalName: string, mediaType: string, bytes: number, checksum: string, createdBy: string, value: 0 | 1, createdAt: number, companyId: string) {
            return nativeWrite('MIG_005', [attachmentId, uploadId, targetType, targetId, purposeKey, objectKey, revision, originalName, mediaType, bytes, checksum, createdBy, value, createdAt, companyId]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillSpecializedAttachmentsEffect6(attachmentId: string, linkId: string) { return nativeWrite('MIG_006', [attachmentId, linkId]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect7(scanId: string, attachmentId: string, now: number) { return nativeWrite('MIG_007', [scanId, attachmentId, now]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect8(value: string, companyId: string, attachmentId: string, objectKey: string, bytes: number, createdAt: number) { return nativeWrite('MIG_008', [value, companyId, attachmentId, objectKey, bytes, createdAt]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect9(value: string, companyId: string, attachmentId: string, linkId: string, setId: string, value2: string, now: number) { return nativeWrite('MIG_009', [value, companyId, attachmentId, linkId, setId, value2, now]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect10(setId: string, linkId: string, attachmentId: string, id: string, companyId: string) { return attachmentMigrationcollaboration(database).stageBackfillSpecializedAttachmentsEffect10(setId, linkId, attachmentId, id, companyId); },
        stageBackfillSpecializedAttachmentsEffect11(linkId: string, attachmentId: string, id: string, companyId: string) { return attachmentMigrationlegal(database).stageBackfillSpecializedAttachmentsEffect11(linkId, attachmentId, id, companyId); },
        stageBackfillSpecializedAttachmentsEffect12(linkId: string, attachmentId: string, id: string, companyId: string) { return attachmentMigrationlegal(database).stageBackfillSpecializedAttachmentsEffect12(linkId, attachmentId, id, companyId); },
        stageBackfillSpecializedAttachmentsEffect13(setId: string, linkId: string, attachmentId: string, checksum: string, id: string) { return attachmentMigrationpos(database).stageBackfillSpecializedAttachmentsEffect13(setId, linkId, attachmentId, checksum, id) as unknown as SqlStatement; },
        stageBackfillSpecializedAttachmentsEffect14(value: string, attachmentId: string, companyId: string, objectKey: string, checksum: string, checksum2: string, bytes: number, createdBy: string, createdAt: number) {
            return nativeWrite('MIG_023', [value, attachmentId, companyId, objectKey, checksum, checksum2, bytes, createdBy, createdAt]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillSpecializedAttachmentsEffect15(value: string, companyId: string, attachmentId: string, objectKey: string, bytes: number, createdAt: number) {
            return nativeWrite('MIG_024', [value, companyId, attachmentId, objectKey, bytes, createdAt]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillSpecializedAttachmentsEffect16(boundAt: number | null, value: string, id: string, linkId: string) { return nativeWrite('MIG_010', [boundAt, value, id, linkId]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillSpecializedAttachmentsEffect17(boundAt: number | null, value: string, now: number, setId: string) { return nativeWrite('MIG_011', [boundAt, value, now, setId]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        readBackfillLegacyAttachmentsSources() { return native('RD_FILES_MIG_LEGACY_SOURCES').all<LegacySource>(); },
        stageBackfillLegacyAttachmentsEffect(id: string) { return nativeWrite('MIG_012', [id]).withContext({ db: database, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }).run(); },
        stageBackfillLegacyAttachmentsEffect2(id: string) { return nativeWrite('MIG_013', [id]).withContext({ db: database, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }).run(); },
        stageBackfillLegacyAttachmentsEffect3(id: string) { return nativeWrite('MIG_014', [id]).withContext({ db: database, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }).run(); },
        stageBackfillLegacyAttachmentsEffect4(id: string) { return nativeWrite('MIG_015', [id]).withContext({ db: database, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }).run(); },
        stageBackfillLegacyAttachmentsEffect5(setId: string, companyId: string, branchId: string | null, departmentId: string | null, owner_type: string, owner_id: string, componentKind: "record" | "action" | "line" | "event" | "message" | "publication", componentRef: string | null, purposeKey: string, version: number, version2: number, classification: import("@erpx/files-server/domain/attachments/types").AttachmentClassification, value: string, key: string | null, version3: number | null, retainUntil: null, destructionMode: "review" | null, requiredCount: number, maxFiles: number, created_by: string, created_at: number, now: number, now2: number, value2: string) {
            return nativeWrite('MIG_016', [setId, companyId, branchId, departmentId, owner_type, owner_id, componentKind, componentRef, purposeKey, version, version2, classification, value, key, version3, retainUntil, destructionMode, requiredCount, maxFiles, created_by, created_at, now, now2, value2]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillLegacyAttachmentsEffect6(linkId: string, setId: string, id: string, upload_id: string, created_by: string, created_at: number, value: number, now: number, owner_id: string) {
            return nativeWrite('MIG_017', [linkId, setId, id, upload_id, created_by, created_at, value, now, owner_id]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug });
        },
        stageBackfillLegacyAttachmentsEffect7(companyId: string, id: string) { return nativeWrite('MIG_018', [companyId, id]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillLegacyAttachmentsEffect8(setId: string, linkId: string, companyId: string, object_key: string, now: number, upload_id: string) { return nativeWrite('MIG_019', [setId, linkId, companyId, object_key, now, upload_id]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillLegacyAttachmentsEffect9(value: string, id: string, now: number) { return nativeWrite('MIG_020', [value, id, now]).withContext({ systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillLegacyAttachmentsEffect10(value: string, companyId: string, id: string, object_key: string, bytes: number, created_at: number) { return nativeWrite('MIG_021', [value, companyId, id, object_key, bytes, created_at]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        stageBackfillLegacyAttachmentsEffect11(value: string, companyId: string, id: string, linkId: string, setId: string, value2: string, now: number) { return nativeWrite('MIG_022', [value, companyId, id, linkId, setId, value2, now]).withContext({ companyId, systemActor: true, holdingId: context?.holdingId, holdingSlug: context?.holdingSlug }); },
        readReconcileAttachmentStorageRows() { return native('RD_FILES_RECONCILE_SOURCES').all<{
            id: string;
            object_key: string;
            preview_object_key: string | null;
            preview_bytes: number | null;
            preview_checksum_sha256: string | null;
            bytes: number;
            checksum_sha256: string;
            source_state: string;
            company_id: string | null;
            legacy_sanitized_only: boolean;
            owner_type: string;
            owner_id: string;
            purpose: string;
            media_type: string;
        }>(); },
        readReconcileAttachmentStorageScanRows() { return native('RD_FILES_RECONCILE_SCANS').all<{
            attachment_id: string;
            attempt: number;
            state: string;
            result_code: string | null;
            error_code: string | null;
        }>(); },
        readReconcileAttachmentStorageEffect() {
            return native('RD_FILES_RECONCILE_LINKS').all<{
                id: string;
            }>();
        },
        readReconcileAttachmentStorageEffect2() {
            return native('RD_FILES_RECONCILE_INTENTS').all<{
                id: string;
            }>();
        },
        readReconcileAttachmentStorageEffect3() { return native('RD_FILES_RECONCILE_LEDGER').all(); },
        readReconcileAttachmentStorageEffect4() { return native('RD_FILES_RECONCILE_DERIVATIVES').all(); },
        readReconcileAttachmentStorageEffect5() {
            return native('RD_FILES_RECONCILE_PUBLICATIONS').all<{
                id: string;
            }>();
        },
        readReconcileAttachmentStorageStoredLedgerMatches(companyId: string | null, attachmentId: string | null, variant: string, objectKey: string, bytes: number) {
            return companyId ? native('RD_FILES_RECONCILE_STORED_LEDGER', [companyId, attachmentId, variant, objectKey, bytes], companyId).first() : Promise.resolve(null);
        },
        readReconcileAttachmentStorageEffect6() { return native('RD_FILES_ORPHAN_PRESENT').first("present"); },
        readReconcileAttachmentStoragePreserved() {
            return native('RD_FILES_ORPHAN_PRESERVED').all<{
                id: string;
                object_key: string;
                object_sha256: string;
                manifest_sha256: string;
                bytes: number;
                preserved_directory: string;
                preservation_mode: string;
            }>();
        },
        readReconcileAttachmentStoragePublications() {
            return native('RD_FILES_RECONCILE_PUBLICATION_ROWS').all<{
                id: string;
                company_id: string;
                derivative_object_key: string;
                derivative_bytes: number;
                derivative_checksum_sha256: string;
                attachment_id: string | null;
            }>();
        },
        readReconcileAttachmentStorageDerivatives() {
            return native('RD_FILES_RECONCILE_DERIVATIVE_ROWS').all<{
                id: string;
                attachment_id: string;
                company_id: string;
                object_key: string;
                bytes: number;
                checksum_sha256: string;
            }>();
        },
        readReconcileAttachmentStoragePaymentExports() { return attachmentMigrationpeoplepayroll(database).readReconcileAttachmentStoragePaymentExports(); },
        readReconcileAttachmentStoragePayrollReviewExports() { return attachmentMigrationpeoplepayroll(database).readReconcileAttachmentStoragePayrollReviewExports(); },
        readReconcileAttachmentStorageIntents() { return native('RD_FILES_RECONCILE_UPLOAD_INTENTS').all<{
            staging_key: string;
            quarantine_key: string | null;
            final_key: string | null;
        }>(); },
        readReconcileAttachmentStorageEffect7() { return native('RD_FILES_LEDGER_STORED_BYTES').first("coalesce"); },
        readReconcileAttachmentStorageEffect8() { return native('RD_FILES_LEDGER_DUPLICATE_KEYS').first("count"); } };
    return createAttachmentMigrationApplication<SqlStatement>({ repository, clock: { now: Date.now }, policy: attachmentPolicy, legacyPolicy: legacyAttachmentPolicy, retention: attachmentRetentionSnapshot, ownerScope: source => legacyAttachmentOwnerScope(db, source, context), brandCompanies: () => legacyHoldingBrandCompanies(db), digest: value => createHash('sha256').update(value).digest('hex'), bytesDigest: buffer => sha256(new Uint8Array(buffer).slice().buffer), thumbnailChecksum: async (bytes) => createHash('sha256').update(await sharp(bytes, { limitInputPixels: 25000000, animated: false }).rotate().resize(480, 480, { fit: 'cover' }).webp({ quality: 82 }).toBuffer()).digest('hex'), preservationMetadataDigest: head => requireOrphan().preservationMetadataDigest(head), verifiedPreservedDirectory: (...args) => requireOrphan().verifiedPreservedDirectory(...args), batch: async effects => { const resolved = await resolveNativeEffects(effects, { key: 'files-migration', now: Date.now(), db, systemActor: true, ...(context ? { holdingId: context.holdingId, holdingSlug: context.holdingSlug } : {}) }); return db.batch(resolved.statements); } });
}
import * as orphan from '@erpx/files-server/public/attachments/orphan-preservation';
const requireOrphan = () => orphan;
export function backfillSpecializedAttachments(db: SqlDatabase, options: {
    apply?: boolean;
    files?: FileStore;
} = {}, context?: HoldingIdentity) { return application(db, context).backfillSpecializedAttachments(options); }
export function backfillLegacyAttachments(db: SqlDatabase, options: {
    apply?: boolean;
} = {}, context?: HoldingIdentity) { return application(db, context).backfillLegacyAttachments(options); }
export function reconcileAttachmentStorage(db: SqlDatabase, files: FileStore, options: {
    verifyChecksums?: boolean;
} = {}, context?: HoldingIdentity) { return application(db, context).reconcileAttachmentStorage(files, options); }
