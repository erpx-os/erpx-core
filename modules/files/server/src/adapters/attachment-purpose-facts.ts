import {nativeFilesReadAll} from './native-files-command';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
type AttachmentPurposeFact = { id: string; purpose_key: string; component_kind: string; component_ref: string | null };
/** Read purpose descriptors through the caller's already scoped transaction. */
export async function attachmentPurposeFacts(db: SqlDatabase, companyId: string, ids: string[]): Promise<AttachmentPurposeFact[]> {
  if (!ids.length) return [];
  return (await nativeFilesReadAll<AttachmentPurposeFact>('RD_FILES_SET_PURPOSES', [companyId, JSON.stringify(ids)], db, companyId)).results;
}
