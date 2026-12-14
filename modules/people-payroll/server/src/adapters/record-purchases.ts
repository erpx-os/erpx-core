import contract from './record-purchase-sources.json' with { type: 'json' };
import {nativePeoplePayrollReadAll} from './native-people-payroll-read';
import { ppRd28SourceExistsByIdSql } from './pp-read-tail-r28-sources';
import {expenseSourceReadScope} from '@erpx/people-payroll-server/adapters/expense-record-purchases';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {assignmentReadSql} from "@erpx/identity-access-server/public/record-source-authority";
import {hasPermission} from "@erpx/platform-contracts/permissions";
import {readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {peoplePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {packageClockSql,nativeCommercialCapabilityPredicate} from "@erpx/commercial-server/public/purchased-capability-sql";

type SourceKind="run"|"correction"|"advance"|"final-pay"|"payment";
const tables={run:"hr_payroll_runs",correction:"hr_payroll_corrections",advance:"hr_payroll_advances","final-pay":"hr_payroll_final_pay_preparations",payment:"hr_payment_batches"} as const;
type Fragment={where:string;args:unknown[]};
function render(template:string,subs:readonly (readonly [string,string])[]){
 let sql=template;
 for(const [name,value] of subs)sql=sql.split(`{${name}}`).join(value);
 return sql;
}
/** Notification self-service keeps its original employee-owned policy. A
 * different assignment held by the same account cannot elevate this context. */
async function authority(actor:WorkContext,company:string,branch:string="NULL::text",department:string="NULL::text",permission?:string):Promise<Fragment>{
 if(permission&&!hasPermission(actor,permission))return {where:"FALSE",args:[]};
 const assignment=permission?await assignmentReadSql("payroll_actor_scope",permission):render(contract.payrollAssignmentInline,[['packageClock',packageClockSql]]);
 return {where:render(contract.payrollAuthority,[['assignment',assignment],['company',company],['branch',branch],['department',department]]),args:[actor.assignmentId,actor.userId,actor.role,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId]};
}
async function companyAuthority(actor:WorkContext,company:string,permission:string):Promise<Fragment>{
 return actor.branchId||actor.departmentId?{where:"FALSE",args:[]}:await authority(actor,company,"NULL::text","NULL::text",permission);
}
async function sourceQuery(actor:WorkContext,kind:SourceKind,id:string,company:string,purchased:boolean):Promise<{sql:string;args:unknown[]}>{
 const purchase=purchased?await nativeCommercialCapabilityPredicate("s.company_id","people.payroll","history","payroll_source_clock.now_ms"):"TRUE";
 let policy:Fragment;
 if(kind==="advance"){
  const self=await authority(actor,"s.company_id","payroll_engagement.branch_id","payroll_engagement.department_id"),privileged=await companyAuthority(actor,"s.company_id","payroll.read");
  policy={where:`((p.user_id=? AND ${self.where}) OR (${privileged.where}))`,args:[actor.userId,...self.args,...privileged.args]};
 }else if(kind==="final-pay"){
  const documents=await companyAuthority(actor,"s.company_id","payroll.documents.read"),preparer=await companyAuthority(actor,"s.company_id","payroll.prepare");
  policy={where:`t.clearance_type='payroll' AND (t.assignee_id=? OR t.completed_by=?) AND ${documents.where} AND ${preparer.where}`,args:[actor.userId,actor.userId,...documents.args,...preparer.args]};
 }else{
  policy=await companyAuthority(actor,"s.company_id",kind==="payment"?"payroll.payment.read":"payroll.read");
 }
 return {sql:render(kind==="advance"?contract.payrollSourceAdvance:kind==="final-pay"?contract.payrollSourceFinalPay:kind==="correction"?contract.payrollSourceCorrection:kind==="payment"?contract.payrollSourcePayment:contract.payrollSourceRun,[['id',id],['company',company],['policy',policy.where],['purchase',purchase]]),args:policy.args};
}
async function visible(actor:WorkContext,kinds:readonly SourceKind[],id:string,company:string,purchased:boolean){
 const queries=await Promise.all(kinds.map(kind=>sourceQuery(actor,kind,id,company,purchased)));
 return {sql:`${contract.payrollSourceClock} ${queries.map(query=>query.sql).join(" UNION ALL ")}`,args:queries.flatMap(query=>query.args)};
}
const allKinds=Object.keys(tables) as SourceKind[];
const actualSource=(id:string)=>allKinds.map(kind=>ppRd28SourceExistsByIdSql(tables[kind], id, kind==="payment"?" AND s.source_type='payroll'":"")).join(" OR ");
/** A generic People record only intersects Payroll when its ID resolves to an
 * actual Payroll owner. Directory, learning/project foundations and contractor
 * payment sources retain their own original owner policies. */
async function payrollSourceReadScopeBase(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){
  if(mode==="shadow")await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability:"people.payroll"});
  return {where:"TRUE",args:[] as unknown[]};
 }
 if(surface==="records"){
  const query=await visible(actor,allKinds,"workspace_records.id","workspace_records.company_id",true);
  return {where:`(NOT (module_id='people_payroll' AND (${actualSource("workspace_records.id")})) OR EXISTS(${query.sql}))`,args:query.args};
 }
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type",id=surface==="staff"?"staff_notifications.record_id":"e.source_id",company=surface==="staff"?"staff_notifications.company_id":"e.company_id";
 const correction=await visible(actor,["correction"],id,company,true),advance=await visible(actor,["advance"],id,company,true);
 return {where:`(${type} NOT IN ('payroll_correction','payroll_advance') OR (${type}='payroll_correction' AND EXISTS(${correction.sql})) OR (${type}='payroll_advance' AND EXISTS(${advance.sql})))`,args:[...correction.args,...advance.args]};
}
export async function payrollNotificationTarget(database:SqlDatabase,actor:WorkContext,kind:"correction"|"advance",id:string){
 if(await peoplePackageEnforcementMode()!=="enforced")return undefined;
 const query=await visible(actor,[kind],"payroll_input.id","payroll_input.company_id",true),privileged=!actor.branchId&&!actor.departmentId&&hasPermission(actor,"payroll.read"),readKind=kind==="correction"?(privileged?'people_payroll_rd_payroll_notification_correction_authorized':'people_payroll_rd_payroll_notification_correction_denied'):(privileged?'people_payroll_rd_payroll_notification_advance_authorized':'people_payroll_rd_payroll_notification_advance_denied');
 return (await nativePeoplePayrollReadAll<{target:string}>(readKind,[id,actor.companyId,...query.args],database).then(result=>result.results[0]?.target??null))??null;
}

type PeopleSourceKind="person"|"engagement"|"compensation"|"lifecycle"|"clearance";
const peopleSourceTables={person:"hr_people",engagement:"hr_engagements",compensation:"hr_compensation_revisions",lifecycle:"people_lifecycle_cases",clearance:"people_preparation_tasks"} as const;
const baseKinds=Object.keys(peopleSourceTables) as PeopleSourceKind[];
function baseActual(id:string){return baseKinds.map(kind=>ppRd28SourceExistsByIdSql(peopleSourceTables[kind], id, kind==="clearance"?" AND s.clearance_type IS NOT NULL":"")).join(" OR ");}
async function baseSourceQuery(actor:WorkContext,kind:PeopleSourceKind,id:string,company:string,purchased:boolean,work=false){
 const capability=kind==="lifecycle"||kind==="clearance"?"people.lifecycle":"people.directory";let branch="NULL::text",department="NULL::text",policy:Fragment;
 if(kind==="engagement"){branch="s.branch_id";department="s.department_id";}else{branch="people_engagement.branch_id";department="people_engagement.department_id";}
 const ownerCompany=kind==="compensation"?"people_engagement.company_id":"s.company_id";
 if(kind==="compensation"){
  const reader=await authority(actor,ownerCompany,branch,department,"people.compensation.read"),payroll=await authority(actor,ownerCompany,branch,department,"people.compensation.payroll");policy={where:`((${reader.where}) OR (${payroll.where}))`,args:[...reader.args,...payroll.args]};
 }else if(kind==="clearance"){
  const required:Record<string,string|undefined>={hr:"people.manage",handover:undefined,equipment:undefined,directory:"iam.directory.manage",payroll:"payroll.prepare",finance:"finance.write"};const scopes=await Promise.all(Object.entries(required).map(async([kind,permission])=>{const access=["payroll","finance","directory"].includes(kind)&&Boolean(actor.branchId||actor.departmentId)?{where:"FALSE",args:[]}:await authority(actor,ownerCompany,branch,department,permission);return {where:`(s.clearance_type='${kind}' AND ${access.where})`,args:access.args};}));const hr=await authority(actor,ownerCompany,branch,department,"people.manage");policy=work?{where:`s.clearance_type IS NOT NULL AND ((s.assignee_id=? AND (${scopes.map(s=>s.where).join(" OR ")})) OR (${hr.where}) OR (${scopes.filter((_s,index)=>Object.values(required)[index]!==undefined).map(s=>s.where).join(" OR ")}))`,args:[actor.userId,...scopes.flatMap(s=>s.args),...hr.args,...scopes.filter((_s,index)=>Object.values(required)[index]!==undefined).flatMap(s=>s.args)]}:{where:`s.clearance_type IS NOT NULL AND (s.assignee_id=? OR s.completed_by=?) AND (${scopes.map(s=>s.where).join(" OR ")})`,args:[actor.userId,actor.userId,...scopes.flatMap(s=>s.args)]};
 }else if(work&&kind==="lifecycle"){
  const hr=await authority(actor,ownerCompany,branch,department,"people.manage"),it=await authority(actor,ownerCompany,branch,department,"iam.read");policy={where:`((${hr.where}) OR (${it.where}))`,args:[...hr.args,...it.args]};
 }else policy=await authority(actor,ownerCompany,branch,department,"people.manage");
 const purchase=purchased?await nativeCommercialCapabilityPredicate(ownerCompany,capability,"history","people_source_clock.now_ms"):"TRUE";
 return {sql:render(kind==="person"?contract.peopleSourcePerson:kind==="engagement"?contract.peopleSourceEngagement:kind==="compensation"?contract.peopleSourceCompensation:kind==="lifecycle"?contract.peopleSourceLifecycle:contract.peopleSourceClearance,[['id',id],['company',company],['policy',policy.where],['purchase',purchase]]),args:policy.args,policy};
}
async function baseVisible(actor:WorkContext,kinds:readonly PeopleSourceKind[],id:string,company:string,purchased:boolean,work=false){const queries=await Promise.all(kinds.map(kind=>baseSourceQuery(actor,kind,id,company,purchased,work)));return {sql:`${contract.peopleSourceClock} ${queries.map(q=>q.sql).join(" UNION ALL ")}`,args:queries.flatMap(q=>q.args)};}
/** Actual People identities only. Generic imported records and Organization,
 * Projects worker and Learning learner foundation references retain owners. */
export async function peopleSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const mode=await peoplePackageEnforcementMode();if(mode!=="enforced"){if(mode==="shadow")for(const capability of ["people.directory","people.lifecycle"])await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability});return {where:"TRUE",args:[] as unknown[]};}
 if(surface==="records"){const visible=await baseVisible(actor,baseKinds,"workspace_records.id","workspace_records.company_id",true);return {where:`(NOT(module_id='people_payroll' AND (${baseActual("workspace_records.id")})) OR EXISTS(${visible.sql}))`,args:visible.args};}
 const type=surface==="staff"?"staff_notifications.record_type":"e.source_type",id=surface==="staff"?"staff_notifications.record_id":"e.source_id",company=surface==="staff"?"staff_notifications.company_id":"e.company_id",visible=await baseVisible(actor,["clearance"],id,company,true);
 return {where:`(${type}<>'retirement_clearance' OR EXISTS(${visible.sql}))`,args:visible.args};
}

/** One actual-source query serves owner Work and the shared post-Flow pass.
 * No gate infers authority from a Work title, type label or caller package. */
async function peopleWorkSourceAccess(database:SqlDatabase,actor:WorkContext,ids:readonly string[]){
 const mode=await peoplePackageEnforcementMode();if(mode==="disabled"||!ids.length)return null;
 if(mode==="shadow"){for(const capability of ["people.directory","people.lifecycle","foundation.identity"])await readPurchasedAccess(database,mode,{companyId:actor.companyId,capability});return null;}
 const now="people_source_clock.now_ms",lifecycle=await baseSourceQuery(actor,"lifecycle","people_work_input.id","people_work_input.company_id",true,true),clearance=await baseSourceQuery(actor,"clearance","people_work_input.id","people_work_input.company_id",true,true);
 lifecycle.sql=render(contract.peopleWorkLifecycle,[['purchaseSettle',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","settle-existing",now)],['purchaseNew',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","new-work",now)],['policy',lifecycle.policy.where],['purchase',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","history",now)]]);
 clearance.sql=render(contract.peopleWorkClearance,[['purchaseSettle',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","settle-existing",now)],['policy',clearance.policy.where],['purchase',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","history",now)]]);
 const foundation=await authority(actor,"s.company_id","COALESCE(p.branch_id,ce.branch_id)","COALESCE(p.department_id,ce.department_id)","iam.read"),hr=await authority(actor,"s.company_id","COALESCE(p.branch_id,ce.branch_id)","COALESCE(p.department_id,ce.department_id)","people.manage"),organization=await authority(actor,"s.company_id","COALESCE(p.branch_id,ce.branch_id)","COALESCE(p.department_id,ce.department_id)","organization.manage"),review=await companyAuthority(actor,"s.company_id","iam.review"),directory=await companyAuthority(actor,"s.company_id","iam.read");
 const foundationHistory=await nativeCommercialCapabilityPredicate("s.company_id","foundation.identity","history",now),foundationSettle=await nativeCommercialCapabilityPredicate("s.company_id","foundation.identity","settle-existing",now),lifecycleHistory=await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","history",now),lifecycleNew=await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","new-work",now);
 const preparation=render(contract.peopleWorkPreparation,[['foundationSettle',foundationSettle],['lifecycleSettle',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","settle-existing",now)],['lifecycleNew',lifecycleNew],['foundationHistory',foundationHistory],['lifecycleHistory',lifecycleHistory],['foundation',foundation.where],['hr',hr.where],['organization',organization.where]]);
 const reviews=render(contract.peopleWorkReviews,[['lifecycleSettle',await nativeCommercialCapabilityPredicate("s.company_id","people.lifecycle","settle-existing",now)],['lifecycleNew',lifecycleNew],['review',review.where],['lifecycleHistory',lifecycleHistory]]);
 const operations=render(contract.peopleWorkOperations,[['foundationSettle',foundationSettle],['directory',directory.where],['foundationHistory',foundationHistory]]);
 const manageWork=hasPermission(actor,"people.manage"),iamWork=hasPermission(actor,"iam.read"),workKind=manageWork?(iamWork?'people_payroll_rd_people_work_source_manage_auth_iam_auth_frag':'people_payroll_rd_people_work_source_manage_auth_iam_denied_frag'):(iamWork?'people_payroll_rd_people_work_source_manage_denied_iam_auth_frag':'people_payroll_rd_people_work_source_manage_denied_iam_denied_frag');
 const rows=await nativePeoplePayrollReadAll<{target_id:string;can_act:boolean}>(workKind,[JSON.stringify([...new Set(ids)]),actor.companyId,...lifecycle.args,...clearance.args,...foundation.args,...hr.args,...organization.args,...review.args,...directory.args],database,[clearance.sql,preparation,reviews,operations].join(" UNION ALL "));
 return new Map(rows.results.map(row=>[row.target_id,{history:true,canAct:row.can_act}]));
}
export async function filterPeopleLifecycleWork(database:SqlDatabase,actor:WorkContext,items:import("@erpx/work-projection-ui/lib/work-item").WorkItem[]){
 const access=await peopleWorkSourceAccess(database,actor,items.filter(item=>item.type==="people_lifecycle").map(item=>item.id));if(access===null)return items;
 return items.flatMap(item=>{if(item.type!=="people_lifecycle")return [item];const source=access.get(item.id);if(!source?.history)return [];if(source.canAct)return [item];return [{...item,canAct:false,actionKind:"work" as const,queue:item.queue==="completed"?"completed" as const:"waiting" as const,nextAction:"Review retained People work",flow:item.flow?{...item.flow,canAct:false,canManage:false}:undefined,relationships:(item.relationships??[]).filter(value=>!["assigned","approval"].includes(value))}];});
}

/** Actual Expense sources intersect every existing shared Payroll/People scope. */
export async function payrollSourceReadScope(database:SqlDatabase,actor:WorkContext,surface:"records"|"staff"|"inbox"){
 const payroll=await payrollSourceReadScopeBase(database,actor,surface),expenses=await expenseSourceReadScope(database,actor,surface);return {where:`(${payroll.where}) AND (${expenses.where})`,args:[...payroll.args,...expenses.args]};
}
