import "server-only";
import lockPlans from "./files-lock-plans.json" with {type: "json"};
import {nativeStatement} from "@erpx/platform-runtime-server/public/native-plan";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";

/** Owner lock kinds shared with the Rust `native_files_lock_sql` registry. */
export const FILES_LOCK_MARKETING_CREATIVE_SOURCES = "files_lock_marketing_creative_sources";
export const FILES_LOCK_MARKETING_PUBLICATION_SHARE = "files_lock_marketing_publication_share";
export const FILES_LOCK_MESSAGING_SETTLEMENT_SOURCES = "files_lock_messaging_settlement_sources";
export const FILES_LOCK_PRIVATE_READ_SOURCES = "files_lock_private_read_sources";
export const FILES_LOCK_RECORD_VERSION_SOURCES = "files_lock_record_version_sources";
export const FILES_LOCK_SOCIAL_AGENT_IMAGE_SOURCES = "files_lock_social_agent_image_sources";
export const FILES_LOCK_TASK_PRIVATE_SOURCES = "files_lock_task_private_sources";

const plans = lockPlans as Readonly<Record<string,string>>;

/** Synchronous owner-contract lock statement for callers that must return one
 * statement or batch synchronously. The statement text is the Rust-bound JSON
 * contract; the platform helper prepares it on the caller's open unit. */
export function nativeFilesLock(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement{
 if(!/^files_lock_[a-z0-9_]{1,100}$/.test(kind)||!Object.hasOwn(plans,kind))
  throw new ApiError(503,"FILES_LOCK_PLAN_UNAVAILABLE","The native Files lock plan is unavailable.");
 if(plans[kind].split("?").length-1!==values.length)
  throw new ApiError(503,"FILES_LOCK_PLAN_UNAVAILABLE","The native Files lock plan is unavailable.");
 return nativeStatement(database,{sql:plans[kind],values:[...values]});
}

/** Synchronous owner-contract batch for the existing array-returning helper
 * contracts consumed by Files, Marketing, Collaboration, Legal and People. */
export function nativeFilesLockContract(kind:string,database:SqlDatabase,values:readonly unknown[]=[]):SqlStatement[]{
 return [nativeFilesLock(kind,database,values)];
}
