import "server-only";
import {materializedClockCteSql} from './finance-read-tail-r19-sql';
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {checkPurchasedCapability} from "@erpx/commercial-server/public/purchase-command-boundary";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {purchasedCapabilityPredicate,packageClockSql} from "@erpx/commercial-server/public/purchased-capability-sql";
import {supplierBatchOwnedSql} from "@erpx/finance-server/adapters/supplier-payment-purchases";
/** Calendar keeps the original person/node/date filters. The owner capability
 * and fresh assignment predicates run before its LIMIT, on the actual Company. */
export async function financeBankCalendarPurchase(database:SqlDatabase,actor:WorkContext,alias:"o"|"b"){
 const mode=await financePackageEnforcementMode();if(mode==="disabled")return {clock:"",where:"TRUE",args:[] as (string|null)[]};
 if(mode==="shadow")await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability:"finance.banking",purpose:"history"});
 const purchase=mode==="enforced"?`(SELECT (${purchasedCapabilityPredicate(`${alias}.company_id`,"finance.banking","history","finance_calendar_clock.now_ms")}${alias==="b"?` OR (${purchasedCapabilityPredicate("b.company_id","finance.inventory-valuation","history","finance_calendar_clock.now_ms")} AND ${supplierBatchOwnedSql("b")})`:""}) FROM finance_calendar_clock)`:"TRUE";
 const branch=alias==="o"?"o.branch_id":"NULL::text",department=alias==="o"?"o.department_id":"NULL::text";
 return {clock:`${materializedClockCteSql('finance_calendar_clock', packageClockSql, true)} `,where:`${purchase} AND ${alias}.company_id=? AND (?::text IS NULL OR ${branch}=?) AND (?::text IS NULL OR ${department}=?) AND (SELECT ${assignmentReadSql("finance_calendar_scope","finance.read")} FROM (SELECT ${alias}.company_id,${branch} branch_id,${department} department_id) finance_calendar_scope)`,args:[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]};
}
