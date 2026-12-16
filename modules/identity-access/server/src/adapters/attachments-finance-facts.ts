import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { executeNativeFirst } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityAssertion, planIdentityControlRead, planIdentityStatement } from "./native-control-read-plan";
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
const guardKinds:Record<string,string>={"iam_review":'pc_finance_attachment_review_guard',"iam_migration":'pc_finance_attachment_migration_guard'};
const stepKinds:Record<string,string>={"iam_review":'pc_attachment_review_version_step',"iam_migration":'pc_attachment_migration_version_step'};
function financeOperationsAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
if(!guardKinds[targetType])return null;
  return planIdentityAssertion(db, commandId, `attachment-owner-${index}`, guardKinds[targetType], [targetId, companyId, version]);
}
function financeOperationsAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
const kind=stepKinds[targetType];if(!kind)return null;
  return planIdentityStatement(db, kind, [targetId, expectedVersion]);
}
export function FinanceAttachmentIdentityAccessFacts(db:SqlDatabase){return {
readOwner9:async(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>{const kind=facts.targetType==="iam_review"?'pc_finance_attachment_review_version':facts.targetType==="iam_migration"?'pc_finance_attachment_migration_version':null;if(!kind)throw new Error("UNSUPPORTED_IDENTITY_ACCESS_ATTACHMENT_TARGET");return executeNativeFirst<Row>(db, await planIdentityControlRead(kind,[facts.targetId,facts.companyId]));},versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>financeOperationsAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>financeOperationsAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
