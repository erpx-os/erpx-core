import 'server-only';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {effectiveWorkModules} from '@erpx/identity-access-server/public/rules/work-modules';
import {readPurchasedAccess} from '@erpx/commercial-server/public/purchase-command-boundary';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import {expenseVisibleRecordIds} from '@erpx/people-payroll-server/adapters/expense-read';
import {peopleFinancialPresentationAllowed,type PeopleFinancialEntry} from '@erpx/people-payroll-server/domain/financial-product-entry';
import {moduleRegistry} from '@erpx/platform-catalogue/module-registry';
import {isReleaseModule} from '@erpx/platform-shared-ui/lib/hospitality-rollout';
import {engineeringVerificationPredicate} from '@erpx/platform-administration-server/public/engineering-verification';
import artifact from '@erpx/platform-catalogue/release-artifact.json';
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
type PeopleFinancialProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string;beta?:boolean};
/** Read-only candidate proof before Work selection. The original IAM, actual
 * module ceiling and native record reader authorize only these owner pages;
 * this does not construct an acting WorkContext or grant general discovery. */
export async function peopleFinancialProductEntry(database:SqlDatabase,scope:PeopleFinancialProductScope,target:PeopleFinancialEntry){
 if(scope.beta||scope.branchId||scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;
 try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}
 catch(error){if(error instanceof ApiError&&[401,403].includes(error.status))return null;throw error;}
 const capability=target.kind==='expense'?'people.expenses':'people.payroll';
 const purchase=await readPurchasedAccess(database,'enforced',{companyId:scope.companyId,capability});
 if(!purchase.history)return null;
 const actor:StaffActor={userId:scope.userId,assignmentId:scope.assignmentId,role:scope.role,companyId:scope.companyId,branchId:null,departmentId:null,iam};
 const current=await currentAssignmentReadScope(actor,'workforce_actor_scope');
 const scheduledEngineering=(moduleId:string)=>moduleRegistry.some(module=>module.id===moduleId)?engineeringVerificationPredicate('engineering_subject.company_id'):'FALSE';
 const hr=iam.hrAppointmentVersion!==undefined;
 const engPredicates=['people_payroll','finance'].map(moduleId=>scheduledEngineering(moduleId));
 const releaseFlagsOk=['people_payroll','finance'].every(moduleId=>isReleaseModule(moduleId)===true);
 const production=process.env.NODE_ENV==='production';
 /** Every production shape is planned in Rust: the fixed unbuilt segment,
  * the built segment (release literal stamped from the same compiled
  * artifact; planner fails closed while unbuilt) and the
  * engineering-attestation segment (the identical non-FALSE predicate for
  * every scheduled release, re-validated and reconstructed
  * identity-exact by the Rust planner). The dispatch below is the exact
  * gate each kind was censused under; a mixed shape (unreachable with the
  * current catalogue) fails closed. */
 const prodEng=production&&releaseFlagsOk&&engPredicates[0]!=='FALSE'&&engPredicates.every(predicate=>predicate===engPredicates[0]);
 const prodBuilt=production&&artifact.softwareVersion!=='unbuilt'&&releaseFlagsOk&&engPredicates.every(predicate=>predicate==='FALSE');
 const nativeKind=process.env.NODE_ENV!=='production'?(target.kind==='payroll'?(hr?'people_payroll_rd_financial_product_entry_dev_payroll_hr':'people_payroll_rd_financial_product_entry_dev_payroll_nohr'):(hr?'people_payroll_rd_financial_product_entry_dev_expense_hr':'people_payroll_rd_financial_product_entry_dev_expense_nohr')):artifact.softwareVersion==='unbuilt'&&['people_payroll','finance'].every(moduleId=>scheduledEngineering(moduleId)==='FALSE'&&isReleaseModule(moduleId)===true)?(target.kind==='payroll'?(hr?'people_payroll_rd_financial_product_entry_prod_unbuilt_payroll_hr':'people_payroll_rd_financial_product_entry_prod_unbuilt_payroll_nohr'):(hr?'people_payroll_rd_financial_product_entry_prod_unbuilt_expense_hr':'people_payroll_rd_financial_product_entry_prod_unbuilt_expense_nohr')):null;
 const binds=[scope.companyId,scope.assignmentId,scope.userId,scope.role,scope.assignmentVersion,...current.args,scope.sessionId,target.id??null,target.id??null];
 const planned=nativeKind?{kind:nativeKind,values:binds}:prodEng?{kind:target.kind==='payroll'?(hr?'people_payroll_rd_financial_product_entry_prod_eng_payroll_hr':'people_payroll_rd_financial_product_entry_prod_eng_payroll_nohr'):(hr?'people_payroll_rd_financial_product_entry_prod_eng_expense_hr':'people_payroll_rd_financial_product_entry_prod_eng_expense_nohr'),values:[...binds,engPredicates[0]]}:prodBuilt?{kind:target.kind==='payroll'?(hr?'people_payroll_rd_financial_product_entry_prod_built_payroll_hr':'people_payroll_rd_financial_product_entry_prod_built_payroll_nohr'):(hr?'people_payroll_rd_financial_product_entry_prod_built_expense_hr':'people_payroll_rd_financial_product_entry_prod_built_expense_nohr'),values:binds}:null;
 if(!planned)throw new ApiError(503,'PEOPLE_PAYROLL_NATIVE_READ_UNAVAILABLE','The native People Payroll read service is unavailable.');
 const row=await (await nativePeoplePayrollReadAll<{modules_json:string|string[]}>(planned.kind,planned.values,database)).results[0]??null as {modules_json:string|string[]}|null;if(!row)return null;
 const assigned=typeof row.modules_json==='string'?JSON.parse(row.modules_json) as string[]:row.modules_json;
 const modules=effectiveWorkModules(scope.role,assigned,iam.permissions,false);
 if(!peopleFinancialPresentationAllowed({scopeKind:'holding',beta:false,modules,permissions:iam.permissions},target.kind))return null;
 // Reuse the original Expense visibility+second-stage reader, including
 // cancelled-parent native payment duties. Inspection performs no Flow writes.
 if(target.kind==='expense'&&target.id&&!(await expenseVisibleRecordIds(database,actor,[target.id],true)).has(target.id))return null;
 const final=await (await nativePeoplePayrollReadAll<{modules_json:string|string[]}>(planned.kind,planned.values,database)).results[0]??null as {modules_json:string|string[]}|null;
 if(!final||JSON.stringify(final.modules_json)!==JSON.stringify(row.modules_json))return null;
 return {revision:createHash('sha256').update(JSON.stringify([scope,target,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,modules,purchase.revision])).digest('hex'),purchasePurpose:'history' as const};
}
