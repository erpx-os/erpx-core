import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import {nativeAssetsReadFirst} from "./native-assets-read";
/** Operational attachment owner version guards for Assets resolve to the
 * attachment-service owner contract or another module; this closed target list
 * is empty and keeps the fallback null without a TypeScript SQL literal. */
const allowedTargets=new Set<string>([]);
function remainingOperationalAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
  void db;void commandId;void targetId;void companyId;void version;void index;
  if(!allowedTargets.has(targetType))return null;
  return null;
}
function remainingOperationalAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
  void db;void targetId;void expectedVersion;void now;
  if(!allowedTargets.has(targetType))return null;
  return null;
}
export function OperationalAttachmentAssetsFacts(db:SqlDatabase){return {
readModuleScoped:(facts:{targetType:string;targetId:string;companyId:string;})=>facts.targetType==="asset"?nativeAssetsReadFirst<TargetRow>("asset-attachment-descriptor",{targetId:facts.targetId,companyId:facts.companyId},db):Promise.resolve(null),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>remainingOperationalAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>remainingOperationalAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
