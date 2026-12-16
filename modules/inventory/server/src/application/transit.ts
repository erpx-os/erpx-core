import type {WorkContext} from '@erpx/identity-access-server/public/authorization';import type {TransferRow as Row} from '@erpx/inventory-server/domain/transfers';import {samePerson} from "@erpx/platform-contracts/iam";import {hasPermission} from "@erpx/platform-contracts/permissions";import {BusinessRuleError} from '@erpx/platform-shared-server/index';
export interface InventoryTransitReadRepository{scopedTransit(id:string,companyId:string,branchId:string | null,branchId2:string | null,branchId3:string | null):Promise<Row|null>;
transits(companyId:string,branchId:string | null,branchId2:string | null,branchId3:string | null):Promise<{results:Row[]}>;
transitLines(id:string):Promise<{results:Row[]}>;
transitLots(id:string):Promise<{results:Row[]}>;
transitEvents(id:string):Promise<{results:Row[]}>;
postingPeriods(companyId:string):Promise<{results:Row[]}>;
lossAccounts(companyId:string,chart_id:string | number | null):Promise<{results:Row[]}>;
}
type RequirePermission=(actor:WorkContext,permission:string)=>WorkContext;
function requireTransitReadAccess(requirePermission: RequirePermission, a: WorkContext) {
  requirePermission(a, 'inventory.read');
  if (a.departmentId) throw new BusinessRuleError(403, 'INVENTORY_SCOPE_REQUIRED', 'Use a Company or Branch inventory assignment.');
}

export function createInventoryTransitReadApplication(
  r: InventoryTransitReadRepository,
  requirePermission: RequirePermission,
) {
async function getTransit(a:WorkContext,id:string){requireTransitReadAccess(requirePermission,a);const d=await r.scopedTransit(id,a.companyId,a.branchId,a.branchId,a.branchId);if(!d)throw new BusinessRuleError(404,'TRANSIT_NOT_FOUND','Transport record not found in this scope.');return d;}
async function listTransit(a:WorkContext){requireTransitReadAccess(requirePermission,a);return (await r.transits(a.companyId,a.branchId,a.branchId,a.branchId)).results;}
async function transitDetail(a:WorkContext,id:string){const d=await getTransit(a,id);const [lines,lots,events,periods,accounts]=await Promise.all([
 r.transitLines(id),
 r.transitLots(id),
 r.transitEvents(id),
 r.postingPeriods(a.companyId),
 hasPermission(a,'finance.approve')&&!a.branchId?r.lossAccounts(a.companyId,d.chart_id):Promise.resolve({results:[] as Row[]}),
 ]);return {transit:d,lines:lines.results,lots:lots.results,events:events.results.map<Row>(p=>({...p,can_review:hasPermission(a,'finance.approve')&&!a.branchId&&!samePerson(a,d.dispatched_by)&&!samePerson(a,p.actor_id)?1:0})),periods:periods.results,accounts:accounts.results,userId:a.userId,canDispatch:d.status==='awaiting_dispatch'&&hasPermission(a,'inventory.prepare')&&(!a.branchId||a.branchId===d.source_branch_id),canReceive:d.status==='in_transit'&&Number(d.receivable_count)>0&&hasPermission(a,'inventory.prepare')&&(!a.branchId||a.branchId===d.target_branch_id)&&!samePerson(a,d.dispatched_by)&&!samePerson(a,d.created_by),canReviewLoss:hasPermission(a,'finance.approve')&&!a.branchId&&!samePerson(a,d.dispatched_by)};}
  return {getTransit,listTransit,transitDetail};
}
