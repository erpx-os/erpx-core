import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import {nativeProcurementGuard,nativeProcurementReadFirst,nativeProcurementWriteStatement} from "./native-procurement-read";
/** Owner-native read: the statement is planned by the Procurement native read
 * port (`RD_OPERATIONAL_ATTACHMENT_BILL_MATCH`) and executed on the caller's
 * open unit. This module carries no SQL for this read. */
const versionOwners:Record<string,string>={"supplier_bill_match": "procurement_bill_matches"};
const allowedTargets=new Set<string>(["supplier_bill_match"]);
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
  return nativeProcurementGuard(
    db,
    commandId,
    `attachment-owner-${index}`,
    'procurement_rd_operational_attachment_bill_version_guard',
    [targetId, companyId, version],
  );
}
function remainingOperationalAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  const table = versionOwners[targetType];
  if (!table) return null;
  return nativeProcurementWriteStatement(db, 'procurement_write_attachment_version_bill', [now, targetId, expectedVersion]);
}
export function OperationalAttachmentProcurementFacts(db:SqlDatabase){return {
readProcurementBillMatches1:(facts:{targetId:string;companyId:string;})=>nativeProcurementReadFirst<TargetRow>('procurement_rd_operational_attachment_bill_match',[facts.targetId,facts.companyId],db),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>remainingOperationalAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>remainingOperationalAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
