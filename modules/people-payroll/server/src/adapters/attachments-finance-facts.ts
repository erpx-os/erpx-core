import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
const financeGuardKinds: Record<string, string> = {
  overtime_request: 'pp_attach_guard_finance_overtime',
  time_entry: 'pp_attach_guard_finance_time_entry',
  people_provision_operation: 'pp_attach_guard_finance_provision',
};
const financeVersionKinds: Record<string, string> = {
  overtime_request: 'pp_attach_finance_overtime',
  time_entry: 'pp_attach_finance_time_entry',
  people_provision_operation: 'pp_attach_finance_provision',
};
import type {Row} from "@erpx/files-server/public/contracts/attachments-finance";
const versionDescriptors:Record<string,{table:string;column?:string;extra?:string}>={"overtime_request": {"table": "overtime_requests"}, "time_entry": {"table": "hr_time_entries"}, "people_provision_operation": {"table": "people_provision_operations"}};
const allowedTargets=new Set(["overtime_request", "time_entry", "people_provision_operation"]);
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
  const item = versionDescriptors[targetType];
  if (!item) return null;
  const kind = financeGuardKinds[targetType];
  if (!kind) return null;
  return nativePpStatement(kind).bind(commandId, `attachment-owner-${index}`, targetId, companyId, version);
}
function financeOperationsAttachmentRecordVersionStep(
  db: SqlDatabase,
  targetType: string,
  targetId: string,
  expectedVersion: number,
  now: number,
): SqlStatement | null {
if(!allowedTargets.has(targetType))return null;
  const item = versionDescriptors[targetType];
  if (!item) return null;
  const kind = financeVersionKinds[targetType];
  if (!kind) return null;
  // Table/column are fixed by this allow-list; the owner owns the SQL.
  return nativePpStatement(kind).bind(now, targetId, expectedVersion);
}
export function FinanceAttachmentPeoplePayrollFacts(db:SqlDatabase){return {
readOwner6:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativePeoplePayrollReadAll<Row>('people_payroll_rd_attachment_time_entry',[facts.targetId,facts.companyId],db).then(result=>result.results[0]??null),
readOwner11:(facts:{companyId:string;targetId:string;targetType:string;purposeKey:string;})=>nativePeoplePayrollReadAll<Row>('people_payroll_rd_attachment_provision',[facts.targetId,facts.companyId],db).then(result=>result.results[0]??null),versionGuard:(commandId:string,targetType:string,targetId:string,companyId:string,version:number,index:number)=>financeOperationsAttachmentTargetVersionGuard(db,commandId,targetType,targetId,companyId,version,index),versionStep:(targetType:string,targetId:string,expectedVersion:number,now:number)=>financeOperationsAttachmentRecordVersionStep(db,targetType,targetId,expectedVersion,now)
};}
