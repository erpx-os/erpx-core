import 'server-only';
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeHoldingNotificationStatement } from './native-system-notification';

/** Native-owned beta cleanup statements. */
export function betaUploadCleanup(db: SqlDatabase, holdingId: string) {
  const read = (kind: string, values: unknown[]) => nativeHoldingNotificationStatement(db, holdingId,
    { userId: '', recordType: '', recordId: '', recordVersion: 0, message: '', kind, values_json: JSON.stringify(values) }, '', 0);
  return {
    async expiredUploads(before: number, limit: number) {
      return (await (await read('beta_upload_expired', [before, limit])).all<{ id: string; revision: number }>()).results;
    },
    async uploadHasAttachment(id: string) {
      return !!await (await read('beta_upload_attachment_exists', [id])).first();
    },
    async expireUpload(id: string, before: number, now: number): Promise<void> {
      const stmt = await nativeHoldingNotificationStatement(db, holdingId,
        { userId: '', recordType: '', recordId: id, recordVersion: 0, message: '', kind: 'beta_expire_upload', timestamp: before }, '', now);
      await stmt.run();
    },
  };
}
