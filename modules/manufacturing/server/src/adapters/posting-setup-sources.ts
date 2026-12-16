import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {nativeManufacturingReadFirst} from './native-manufacturing-read';
export {manufacturingPurchaseSourceReadLocks as manufacturingPostingSourceReadLocks} from '@erpx/manufacturing-server/adapters/purchases';
/** A specification or an unexecuted planned order is intent, not a production
 * economic fact. Original postings/cost movements and actual issued/reported
 * quantities remain conservative blockers when their mapping is absent. The
 * fixed owner statement now plans through the RD_* registry on the caller unit. */
export async function manufacturingPostingSourceState(database:SqlDatabase,companyId:string){
 const row=await nativeManufacturingReadFirst<{economics:boolean;economic_image:string;image:string}>('posting-source-state',{companyId},database);
 if(!row)throw new ApiError(503,'MANUFACTURING_POSTING_SOURCE_UNAVAILABLE','The original production posting source is unavailable.');return row;
}
