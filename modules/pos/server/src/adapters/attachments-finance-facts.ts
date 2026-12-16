import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePosAttachmentGuard, nativePosAttachmentOwnerStatement, nativePosAttachmentVersionStep } from './native-pos-core-statement';
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
type Target = Readonly<{read:string;guard:string;step:string}>;
const targets:Record<string,Target>={
  pos_sale:{read:'pos_attachment_owner_sale',guard:'pos_attachment_guard_sale',step:'pos_attachment_version_step_sale'},
  pos_refund:{read:'pos_attachment_owner_refund',guard:'pos_attachment_guard_refund',step:'pos_attachment_version_step_refund'},
  pos_shift:{read:'pos_attachment_owner_shift',guard:'pos_attachment_guard_shift',step:'pos_attachment_version_step_shift'},
};
const allowedTargets=new Set(Object.keys(targets));
function target(targetType:string):Target|undefined{return allowedTargets.has(targetType)?targets[targetType]:undefined;}
function financeOperationsAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
  const item = target(targetType);
  if (!item) return null;
  return nativePosAttachmentGuard(db, companyId, item.guard, commandId, `attachment-owner-${index}`, targetId, version);
}
function financeOperationsAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
  const item = target(targetType);
  if (!item) return null;
  return nativePosAttachmentVersionStep(item.step, now, targetId, expectedVersion);
}
type AttachmentOwnerFacts={companyId:string;targetId:string;targetType:string;purposeKey:string;};
async function financeOperationsAttachmentOwnerRead(db:SqlDatabase,facts:AttachmentOwnerFacts){const item=target(facts.targetType);return item?nativePosAttachmentOwnerStatement<Row>(db,facts.companyId,item.read,facts.targetId):null;}
export function FinanceAttachmentPosFacts(db:SqlDatabase){return {
readOwner2:(facts:AttachmentOwnerFacts)=>financeOperationsAttachmentOwnerRead(db,facts),
readOwner3:(facts:AttachmentOwnerFacts)=>financeOperationsAttachmentOwnerRead(db,facts),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>financeOperationsAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>financeOperationsAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
