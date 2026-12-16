import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
/** Enforced-mode binds for the CRM native analytics kinds, which own every
 * statement (open and enforced variants) in the CRM owner registry. This port
 * composes no query text: the CRM consumer spreads these binds into its native
 * plans and uses the empty list to pick the open variant. Bind order and count
 * are the retired clocked-report frame order for the kind (touch carries the
 * extra assignment triple ahead of the record-scope and module binds). */
export async function marketingAnalyticsSource(database:SqlDatabase,actor:WorkContext,kind:'campaign'|'candidate'|'touch'|'cost'){
 if(await commercePackageEnforcementMode()!=='enforced')return {args:[] as unknown[]};
 return {args:[actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,...(kind==='touch'?[actor.assignmentId,actor.userId,actor.role]:[]),actor.branchId,actor.departmentId,actor.assignmentId,actor.userId,actor.role,actor.assignmentId]};
}
