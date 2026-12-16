import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesRead} from './native-files-command';
/** Manage ERPX beta storage summary. The owner SQL and every correlated
 * owner clause are closed in the native Files registry; the caller passes only
 * its six Company scope binds, in the original order. */
export function betaManagementFacts(db:SqlDatabase){return {async files(companyId:string,companyId2:string,companyId3:string,companyId4:string,companyId5:string,companyId6:string){return nativeFilesRead<{bytes:number}>('RD_FILES_BETA_MANAGEMENT_STORAGE',[companyId,companyId2,companyId3,companyId4,companyId5,companyId6],db);}};}
