import "server-only";
import {nativeFilesRead,nativeFilesReadAll} from './native-files-command';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
export function pmsFilesFacts(db: SqlDatabase) {
    return {
        readAttachmentSets: (facts: {
            companyId: string;
            attachmentSetIds: readonly string[];
        }) => nativeFilesReadAll<{
            id: string;
            purpose_key: string;
            component_kind: string;
            component_ref: string | null;
        }>('RD_FILES_SET_PURPOSES', [facts.companyId, JSON.stringify(facts.attachmentSetIds)], db, facts.companyId),
        readAttachmentPublications: (facts: {
            publicationId: string;
            companyId: string;
            targetType: string;
            targetId: string;
        }) => nativeFilesRead<Record<string,unknown>>('RD_FILES_PMS_APPROVED_PUBLICATION',[facts.publicationId, facts.companyId, facts.targetType, facts.targetId],db,facts.companyId)
    };
}
