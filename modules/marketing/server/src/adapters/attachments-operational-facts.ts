import "server-only";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import { nativeMarketingGuard } from "./native-marketing-guard";
import { nativeMarketingReadFirst, nativeMarketingStatement } from "./native-marketing-read";
const allowedTargets=new Set<string>(["marketing_asset"]);
function remainingOperationalAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  return nativeMarketingGuard(
    db,
    commandId,
    `attachment-owner-${index}`,
    "marketing_guard_attachment_asset_version",
    [targetId, companyId, version],
  );
}
function remainingOperationalAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
  companyId: string,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
if(!companyId)throw new ApiError(422,"ATTACHMENT_COMPANY_REQUIRED","This file target requires a company scope.");
  return nativeMarketingStatement(db, "marketing_attachment_asset_version_step", [now, targetId, companyId, expectedVersion]);
}
export function OperationalAttachmentMarketingFacts(db:SqlDatabase){return {
readMarketingAssets1:(facts:{targetId:string;companyId:string;})=>nativeMarketingReadFirst<TargetRow & { kind: string }>("marketing-attachment-fact-asset",{recordId:facts.targetId,companyId:facts.companyId},db),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>remainingOperationalAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number,companyId:string)=>remainingOperationalAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now,companyId)
};}
