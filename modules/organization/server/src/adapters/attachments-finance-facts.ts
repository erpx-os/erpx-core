import "server-only";
import {headers} from 'next/headers';
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeNodeReferences} from './native-lane-23/client';
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
import { nativeOrgGuard, nativeOrgOne, nativeOrgStatement } from "./native-organization-owner-write";
const versionDescriptors:Record<string,{table:string}>={"organization_change": {"table": "organization_node_changes"}};
const allowedTargets=new Set(["organization_change", "organization_node"]);
function financeOperationsAttachmentTargetVersionGuard(
  db: SqlDatabase,
  commandId: string,
  targetType: string,
  targetId: string,
  companyId: string,
  version: number,
  index: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  if (targetType === "organization_node")
    return nativeOrgGuard('attachment_node_version_guard', commandId, `attachment-owner-${index}`, [targetId, companyId, version], db, companyId);
  const item = versionDescriptors[targetType];
  if (!item) return null;
  return nativeOrgGuard('attachment_change_version_guard', commandId, `attachment-owner-${index}`, [targetId, companyId, version], db, companyId);
}
/** Owner-owned version step. The SQL is selected by the native owner registry
 * from a typed kind; no SQL text is assembled here. */
function financeOperationsAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
  companyId: string,
): Promise<SqlStatement> | null {
if(!allowedTargets.has(targetType))return null;
  if (targetType === "organization_node")
    return nativeOrgStatement(db, companyId, 'org_attachment_node_version_step', [targetId, expectedVersion], `attachment-node:${targetId}:${expectedVersion}`, now);
  const item = versionDescriptors[targetType];
  if (!item) return null;
  return nativeOrgStatement(db, companyId, 'attachment_owner_version_step', [item.table, now, targetId, expectedVersion], `attachment-owner:${targetType}:${targetId}:${expectedVersion}`, now);
}
export function FinanceAttachmentOrganizationFacts(db:SqlDatabase,companyId=''){return {
/** Native owner read: SQL and projection are owned by the Rust crate; this
 * adapter transports validated facts only and fails closed. */
readOwner7:async (facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;}):Promise<Row|null>=> (await nativeNodeReferences(await headers(),{companyId:facts.companyId,nodeId:facts.targetId})).attachment as Row | null,
readOwner8:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>{return nativeOrgOne<Row>(db,facts.companyId,'attachment_finance_change_image',[facts.targetId,facts.companyId]);},versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>financeOperationsAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>financeOperationsAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now,companyId)
};}
