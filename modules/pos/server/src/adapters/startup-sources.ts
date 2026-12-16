import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativePosStartupSourceStateStatement} from './native-pos-core-statement';
import {nativePosLockContract} from './native-pos-lock';
export function posStartupSourceReadLocks(database:SqlDatabase){return nativePosLockContract('pos_lock_startup_sources',database);}
export async function posStartupSourceState(database:SqlDatabase,companyId:string){
 const state=await nativePosStartupSourceStateStatement<{economics:boolean;image:string}>(database,companyId);
 if(!state)throw Error('Original POS startup source unavailable');return state;
}
