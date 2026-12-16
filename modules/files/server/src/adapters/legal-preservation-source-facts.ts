import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFilesRead} from './native-files-command';
export function legalPreservationSource(db:SqlDatabase,companyId:string,attachmentId:string){
  return nativeFilesRead<{
    object_key: string;
    media_type: string;
    original_name: string;
    owner_type: string;
    owner_id: string;
    checksum_sha256: string;
    source_state: string;
    attachment_link_id: string | null;
  }>('RD_FILES_LEGAL_PRESERVATION_SOURCE',[attachmentId, companyId], db, companyId);
}
