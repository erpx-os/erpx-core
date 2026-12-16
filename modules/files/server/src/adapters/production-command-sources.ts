
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesReadAll} from './native-files-command';
export function productionCommandSources(db:SqlDatabase){return {async attachmentSets(companyId:string,attachmentSetIds:string[]){return nativeFilesReadAll<{id:string;purpose_key:string;component_kind:string;component_ref:string|null}>('RD_FILES_SET_PURPOSES', [companyId, JSON.stringify(attachmentSetIds)], db, companyId);}};}
