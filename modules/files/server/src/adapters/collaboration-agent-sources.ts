import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { nativeFilesRead,nativeFilesReadAll } from './native-files-command';
export function collaborationAgentSources(db: SqlDatabase) {
    return { async legacyPostImages(post_id: string, post_id2: string, companyId: string) {
            return nativeFilesReadAll<{ id: string }>('RD_FILES_AGENT_LEGACY_POST_IMAGES',[post_id,post_id2,companyId],db,companyId);
        }, async imageSource(id: string, companyId: string, post_id: string, post_id2: string, post_id3: string, value: string | null) {
            return nativeFilesRead<{object_key:string;checksum_sha256:string;media_type:string;bytes:number}>('RD_FILES_AGENT_IMAGE_SOURCE',[id,companyId,post_id,post_id2,post_id3,value],db,companyId);
        } };
}
