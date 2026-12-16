import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesRead} from './native-files-command';
export function collaborationMessageSource(db:SqlDatabase,id:string,companyId:string){return nativeFilesRead<{object_key:string;checksum_sha256:string}>('RD_FILES_COLLABORATION_MESSAGE_SOURCE',[id,companyId],db,companyId);}
