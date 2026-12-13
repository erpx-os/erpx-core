import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeStatement } from "@erpx/platform-runtime-server/public/native-plan";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import { ecommerceAttachmentVersionStep } from "./ecommerce-read-tail-r32-sources";
import { GD_LISTING_VERSION, RD_LISTING_CHANNEL_ROW, ecommerceNativeListingGuard, ecommerceNativeListingRead } from "./ecommerce-read-tail-r16-sources";
const allowedTargets=new Set<string>(["ecommerce_listing"]);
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
  if (targetType === "ecommerce_listing")
    return ecommerceNativeListingGuard(
      db,
      commandId,
      `attachment-owner-${index}`,
      GD_LISTING_VERSION,
      [targetId, companyId, version],
    );
  return null;
}
function remainingOperationalAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  const sql = ecommerceAttachmentVersionStep(targetType);
  if (!sql) return null;
  return nativeStatement(db, { sql, values: [now, targetId, expectedVersion] });
}
export function OperationalAttachmentEcommerceFacts(db:SqlDatabase){return {
readEcommerceListings1:(facts:{targetId:string;companyId:string;})=>ecommerceNativeListingRead(db,RD_LISTING_CHANNEL_ROW,[facts.targetId,facts.companyId]).first<TargetRow>(),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>remainingOperationalAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>remainingOperationalAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
