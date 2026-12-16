import contract from './roster-notification-sources.json' with { type: 'json' };
import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {currentAssignmentReadScope} from '@erpx/identity-access-server/public/record-source-authority';
import {rosterNotificationDepartmentScope} from '@erpx/organization-server/public/roster-source-scope';
type Kind='week'|'request'|'coverage';
function render(template:string,subs:readonly (readonly [string,string])[]){
 let sql=template;
 for(const [name,value] of subs)sql=sql.split(`{${name}}`).join(value);
 return sql;
}
async function source(actor:WorkContext,kind:Kind,id:string,company:string,coverageAsOf?:number){
 const department=rosterNotificationDepartmentScope(actor),current=await currentAssignmentReadScope(actor,'workforce_actor_scope');
 // The contract templates freeze the original active-staff selection with its
 // validity clocks bound to roster_source_clock; manager access does not
 // require an engagement. Actor-varying scopes stay caller fragments.
 if(kind==='coverage'){
  const manage=await currentAssignmentReadScope(actor,'workforce_actor_scope','roster.manage');
  // pg_input_is_valid prevents a malformed notification date from reaching a
  // cast. Coverage may precede a week; the real department supplies its branch.
  const sql=render(coverageAsOf===undefined?contract.rosterNotificationCoverageClock:contract.rosterNotificationCoverageBind,[['id',id],['company',company],['current',current.where],['manage',manage.where]]);
  return {sql,args:[actor.companyId,actor.userId,actor.branchId,actor.departmentId,...current.args,...department.args,...manage.args,...(coverageAsOf===undefined?[]:[coverageAsOf,coverageAsOf])]};
 }
 const permissions=await Promise.all((['roster.read','roster.manage','roster.approve'] as const).map(permission=>currentAssignmentReadScope(actor,'workforce_actor_scope',permission)));
 const manager=`(${permissions.map(permission=>`(${permission.where})`).join(' OR ')})`;
 const sql=render(kind==='week'?contract.rosterNotificationWeek:contract.rosterNotificationRequest,[['id',id],['company',company],['current',current.where],['manager',manager]]);
 return {sql,args:[actor.companyId,actor.userId,actor.branchId,actor.departmentId,...current.args,...department.args,...permissions.flatMap(permission=>permission.args),...(kind==='request'?[actor.userId]:[])]};
}
/** Both candidate kernels compose this before their original 100-row LIMIT. The
 * exact template bytes live in the Rust-owned `roster-notification-sources.json`
 * contract, pinned byte-identically in `tests/unit/people_payroll/read-tail-r21-dedupe.test.ts`;
 * this adapter substitutes only the caller expressions and actor scopes, in
 * that order, and keeps the exported scope shape unchanged. */
export async function rosterNotificationReadScope(actor:WorkContext,surface:'staff'|'inbox',coverageAsOf?:number){
 const type=surface==='staff'?'staff_notifications.record_type':'e.source_type',id=surface==='staff'?'staff_notifications.record_id':'e.source_id',company=surface==='staff'?'staff_notifications.company_id':'e.company_id',queries=await Promise.all((['week','request','coverage'] as const).map(kind=>source(actor,kind,id,company,coverageAsOf)));
 return {where:`(${type} NOT IN('roster_week','roster_request','roster_coverage') OR ${queries.map((query,index)=>`(${type}='roster_${(['week','request','coverage'] as const)[index]}' AND EXISTS(${query.sql}))`).join(' OR ')})`,args:queries.flatMap(query=>query.args)};
}
