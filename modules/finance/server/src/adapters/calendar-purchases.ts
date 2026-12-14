import "server-only";
import {nativeFinanceReadStatement} from './native-finance-read';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
/** Calendar purchase probes, clock and scope segments are Finance-owned
 * zero-bind fragments (retire.finance.read-tail-fragments-sql), planned once
 * through the native Finance read registry; the cached promise evicts on
 * rejection. Calendar keeps the original person/node/date filters. The owner
 * capability and fresh assignment predicates run before its LIMIT, on the
 * actual Company. */
const fragmentCache=new Map<string,Promise<string>>();
function planFragment(kind:string){let sql=fragmentCache.get(kind);if(!sql){sql=nativeFinanceReadStatement(kind,[]).then(s=>s.sql);sql.catch(()=>fragmentCache.delete(kind));fragmentCache.set(kind,sql);}return sql;}
export async function financeBankCalendarPurchase(database:SqlDatabase,actor:WorkContext,alias:"o"|"b"){
 const mode=await financePackageEnforcementMode();if(mode==="disabled")return {clock:"",where:"TRUE",args:[] as (string|null)[]};
 if(mode==="shadow")await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"finance.banking",purpose:"history"});
 const purchase=mode==="enforced"?await planFragment(alias==="b"?'finance_rd_document_calendar_purchase_b':'finance_rd_document_calendar_purchase_o'):"TRUE";
 const branch=alias==="o"?"o.branch_id":"NULL::text",department=alias==="o"?"o.department_id":"NULL::text";
 const authority=await assignmentReadSql("finance_calendar_scope","finance.read");
 const [clock,probeHead,scopeFrom]=await Promise.all([planFragment('finance_rd_document_calendar_clock'),planFragment('finance_rd_document_clock_probe_head'),planFragment('finance_rd_document_calendar_scope_from')]);
 return {clock:`${clock} `,where:`${purchase} AND ${alias}.company_id=? AND (?::text IS NULL OR ${branch}=?) AND (?::text IS NULL OR ${department}=?) AND ${probeHead}${authority}${scopeFrom}${alias}.company_id,${branch} branch_id,${department} department_id) finance_calendar_scope)`,args:[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]};
}
