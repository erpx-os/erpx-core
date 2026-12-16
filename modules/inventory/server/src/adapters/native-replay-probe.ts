import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeInventoryReadFirst} from './native-inventory-read';

/** Owner-native command-receipt replay probes. The Rust registry owns both
 * byte-identical statements; these bridges emit no SQL and fail closed. */
export async function purchaseReplayExists(database:SqlDatabase,key:string,operation:string,id:string,userId:string,companyId:string):Promise<boolean>{
  return !!(await nativeInventoryReadFirst<Record<string,unknown>>('inventory_rd_purchase_replay',[key,operation,id,userId,companyId],database));
}

export async function commandReplayExists(database:SqlDatabase,key:string,operation:string,userId:string,companyId:string):Promise<boolean>{
  return !!(await nativeInventoryReadFirst<Record<string,unknown>>('inventory_rd_command_replay',[key,operation,userId,companyId],database));
}
