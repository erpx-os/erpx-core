import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {FILES_LOCK_RECORD_VERSION_SOURCES,nativeFilesLockContract} from "./native-files-lock";
import contract from "./record-version-head-sources.json" with {type: "json"};
/** Historical owner-version steps from the original Files command, immutable
 * binding event and its exact set. A target label or later set state alone
 * cannot prove that a business owner's terminal version legitimately advanced.
 * The statement bytes live in the Rust-owned contract
 * `record-version-head-sources.json`; callers still interpolate the fragment
 * into their own statement on their supplied transaction. */
export const recordAttachmentVersionSteps=(contract as {readonly recordAttachmentVersionSteps:string}).recordAttachmentVersionSteps;
export function recordAttachmentVersionSourceReadLocks(database:SqlDatabase){
 return nativeFilesLockContract(FILES_LOCK_RECORD_VERSION_SOURCES,database);
}
