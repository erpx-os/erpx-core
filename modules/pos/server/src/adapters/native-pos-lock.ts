import 'server-only';
import lockPlans from './pos-lock-plans.json' with {type:'json'};
import {nativeStatement} from '@erpx/platform-runtime-server/public/native-plan';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import type {SqlDatabase,SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';

const plans = lockPlans as Readonly<Record<string,string>>;

/** Synchronous owner-contract lock statement for callers that must return one
 * statement or batch synchronously. The statement text is the Rust-bound JSON
 * contract; the platform helper prepares it on the caller's open unit. */
export function nativePosLock(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement{
 if(!/^pos_lock_[a-z0-9_]{1,100}$/.test(kind)||!Object.hasOwn(plans,kind))
  throw new ApiError(503,"POS_LOCK_PLAN_UNAVAILABLE","The native POS lock plan is unavailable.");
 if(plans[kind].split("?").length-1!==values.length)
  throw new ApiError(503,"POS_LOCK_PLAN_UNAVAILABLE","The native POS lock plan is unavailable.");
 return nativeStatement(database,{sql:plans[kind],values:[...values]});
}

/** Synchronous owner-contract batch for the existing array-returning helper
 * contracts consumed by Files, Commerce, Finance and Inventory. */
export function nativePosLockContract(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement[]{
 return [nativePosLock(kind,database,values)];
}
