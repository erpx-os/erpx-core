import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeFilesRead} from "./native-files-command";
/** Fixed Minio preservation facts, evaluated in the caller's active transaction. */
export function runtimeMinioPreservationSources(db:SqlDatabase){return {
ready:()=>nativeFilesRead<{present:unknown}>("RD_FILES_ORPHAN_PRESENT",[],db).then(row=>row?.present??null),
pendingOwner:(key:string)=>nativeFilesRead("RD_FILES_ORPHAN_PENDING",[key],db)
};}
