import {nativeFinanceReadFirst,nativeFinanceGuard,nativeFinanceReadStatement} from './native-finance-read';
import {nativeManufacturingLock} from "@erpx/manufacturing-server/public/native-manufacturing-read";
import {nativeFinanceLock,nativeFinanceLockEffect} from './native-finance-lock';
import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {AttachmentOperation} from "@erpx/files-server/public/attachments/types";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {readPurchasedAccesses, checkPurchasedCapability, primePurchaseBoundary, observePurchaseResults, companyPurchaseReadLocks} from "@erpx/commercial-server/public/purchase-boundary-client";
import {financePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {commerceFinanceSourceReadLocks} from "@erpx/commerce-server/public/finance-record-sources";
import {maintenanceFinanceSourceReadLocks} from "@erpx/maintenance-server/adapters/finance-record-sources";
import {inventoryFinanceSourceReadLocks} from "@erpx/inventory-server/public/finance-record-sources";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {assertionPlan} from "@erpx/workflow-server/public/command-assertions";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {requireFinanceCurrentAuthority,financeReferenceCapabilities} from "@erpx/finance-server/adapters/purchase-boundary";
import {financeDeferredEffectStatements} from "@erpx/finance-server/adapters/finance-transactions";
import {groupEditionPurchases,groupRecordPurchases} from "@erpx/finance-server/adapters/group-purchase-sources";
import {initialPhysicalStockJournalMarked,requireFinanceDocumentHistory,financeDocumentSourceGuards,financeSourceDocumentReadLocks,type FinanceDocumentKind} from "@erpx/finance-server/adapters/document-purchases";
import { clearWorkflowCommandAssertions } from "@erpx/workflow-server/public/command-assertion-effects";

const advanced=new Set(["finance_book_adjustment","finance_instrument","finance_instrument_run","finance_group_report","finance_ownership_interest","finance_acquisition","finance_intercompany_pair","finance_lease","finance_loan"]);
const banking=new Set(["finance_bank_match_group","finance_bank_statement","finance_bank_transaction","finance_payment","finance_refund_obligation","finance_supplier_batch","invoice_payment"]);
const accounting=new Set(["finance_billing_correction","finance_business_bill","finance_plan_edition","finance_book_rule","finance_collection_case","finance_business_contract","finance_recognition_run","finance_asset_policy","finance_asset_policy_run","finance_journal","finance_accrual_schedule","finance_asset","finance_tax_identity","finance_revenue_contract","supplier_bill"]);
export type FinanceAttachmentPurchase={companyId:string;capability:string;purpose:CapabilityPurpose;actor?:WorkContext;document?:{kind:FinanceDocumentKind;id:string;commerceProof?:"ordinary"|"retained"};supplierBatchWitness?:string;strictPurchase?:true};
/** Files invokes these at the start of its named atomic unit, before any
 * business snapshot. A preflight on the pool is never its source lease. */
export async function financeAttachmentSourceReadLocks(database:SqlDatabase,scopes:readonly FinanceAttachmentPurchase[]){
 if(await financePackageEnforcementMode()==="disabled"&&!scopes.some(scope=>scope.strictPurchase))return [];
 const included=scopes.filter(scope=>scope.document&&["finance.sales-posting","finance.inventory-valuation","assets.parts-costs","finance.production-costing","finance.service-invoice","finance.pos-posting"].includes(scope.capability));
 if(!included.length)return [];
 if(included.some(scope=>scope.capability==="finance.service-invoice"&&scope.document?.kind==="payment")){const locks=[];for(const company of [...new Set(included.map(scope=>scope.companyId))].sort())locks.push(...await financeSourceDocumentReadLocks(database,company,true));return locks;}
 const companies=[...new Set(included.map(scope=>scope.companyId))].sort().map(company=>companyPurchaseReadLocks(database,company));
 return [...(included.some(scope=>scope.strictPurchase&&['finance.production-costing','finance.pos-posting','finance.service-invoice'].includes(scope.capability))?[...(await nativeFinanceLock('finance_lock_company_package_grants_sre', [], database)),...(await nativeFinanceLock('finance_lock_receipts_inventory_sre', [], database))]:[]),...companies.map(locks=>locks[0]),...commerceFinanceSourceReadLocks(database),...(included.some(scope=>scope.capability==="finance.production-costing")?[...await nativeManufacturingLock("manufacturing_lock_planning_sources",[],database),...await nativeManufacturingLock("manufacturing_lock_sources",[],database)]:[]),...(included.some(scope=>scope.capability==="assets.parts-costs")?maintenanceFinanceSourceReadLocks(database):[]),...(included.some(scope=>scope.capability==="finance.inventory-valuation"||["finance.sales-posting","finance.production-costing","finance.pos-posting","finance.service-invoice"].includes(scope.capability)&&scope.document?.kind==="journal")?await inventoryFinanceSourceReadLocks(database):[]),...companies.flatMap(locks=>locks.slice(1))];
}
function financeAttachmentCapability(targetType:string) {
  return advanced.has(targetType)?"finance.advanced":banking.has(targetType)?"finance.banking":targetType==="finance_period"?"finance.close":targetType==="finance_collection_case"?"finance.receivables":accounting.has(targetType)?"finance.accounting":null;
}
/** Original Files policy has already identified the actual retained owner.
 * Extra Company scopes never impersonate an assignment in those Companies. */
export async function financeAttachmentPurchaseScopes(database:SqlDatabase,actor:WorkContext,targetType:string,targetId:string,purpose:CapabilityPurpose="settle-existing"):Promise<FinanceAttachmentPurchase[]> {
  let capability=financeAttachmentCapability(targetType);
  const initial=targetType==='finance_journal'&&await initialPhysicalStockJournalMarked(database,actor.companyId,targetId);
  if(!capability||await financePackageEnforcementMode()==="disabled"&&!initial)return [];
  if(targetType==="finance_journal"||targetType==="finance_payment"||targetType==="finance_refund_obligation"||targetType==="finance_supplier_batch"){
    const kind=targetType==="finance_journal"?"journal" as const:targetType==="finance_refund_obligation"?"refund" as const:targetType==="finance_supplier_batch"?"supplier-batch" as const:"payment" as const;
    const access=await requireFinanceDocumentHistory(database,actor,kind,targetId,purpose);
    const supplierBatchWitness=kind==="supplier-batch"?await nativeFinanceReadFirst<string>('finance_rd_supplier_batch_image',[targetId,actor.companyId],database):undefined;
    return [{companyId:actor.companyId,capability:access.capability,purpose,actor,...(initial?{strictPurchase:true as const}:{}),document:{kind,id:targetId,commerceProof:access.commerceProof},...(supplierBatchWitness?{supplierBatchWitness}:{})},...access.additionalCapabilities.map(capability=>({companyId:actor.companyId,capability,purpose,actor,...(initial?{strictPurchase:true as const}:{})}))];
  }
  if(targetType==="supplier_bill"||targetType==="invoice_payment"){
    const purchased=await readPurchasedAccesses(database,await financePackageEnforcementMode(),actor.companyId,[capability]);
    if(purchased[capability].codes[purpose]!=="GRANTED"){
      const access=await requireFinanceDocumentHistory(database,actor,"invoice",targetId,purpose);
      if(["finance.sales-posting","finance.inventory-valuation","finance.service-invoice"].includes(access.capability))return [{companyId:actor.companyId,capability:access.capability,purpose,actor,document:{kind:"invoice",id:targetId,commerceProof:access.commerceProof}},...access.additionalCapabilities.map(capability=>({companyId:actor.companyId,capability,purpose,actor}))];
    }
  }
  if(targetType==="finance_tax_identity"){
    const access=await readPurchasedAccesses(database,await financePackageEnforcementMode(),actor.companyId,financeReferenceCapabilities());
    capability=Object.keys(access).find(key=>access[key].codes[purpose]==="GRANTED")??capability;
  }
  if(targetType==="finance_asset"){
    // Files has already resolved the actual same-Company Finance asset under
    // its owner policy; this cannot turn an arbitrary GL target into Assets.
    const access=await readPurchasedAccesses(database,await financePackageEnforcementMode(),actor.companyId,["finance.accounting","finance.asset-recognition","finance.asset-disposal"]);
    capability=Object.keys(access).find(key=>access[key].codes[purpose]==="GRANTED")??capability;
  }
  const source=targetType==="finance_group_report"?await groupEditionPurchases(database,actor,targetId):targetType==="finance_ownership_interest"?await groupRecordPurchases(database,actor,"ownership",targetId):targetType==="finance_acquisition"?await groupRecordPurchases(database,actor,"acquisition",targetId):targetType==="finance_intercompany_pair"?await groupRecordPurchases(database,actor,"pair",targetId):[];
  return [{companyId:actor.companyId,capability,purpose,actor},...source];
}
export async function authorizeFinanceAttachmentPurchase(database:SqlDatabase,actor:WorkContext,targetType:string,targetId:string,operation:AttachmentOperation) {
  const scopes=await financeAttachmentPurchaseScopes(database,actor,targetType,targetId,operation==="read"?"history":"settle-existing");
  if(!scopes.length)return;
  const mode=await financePackageEnforcementMode();
  await requireFinanceCurrentAuthority(database,actor,`finance-file-read:${crypto.randomUUID()}`);
  for(const scope of scopes)await checkPurchasedCapability(database,scope.strictPurchase?"enforced":mode,{companyId:scope.companyId,capability:scope.capability,purpose:operation==="read"?"history":scope.purpose});
}
/** Raw file batches and normal commands retain their owner transaction, version,
 * scanner/Legal policy, receipt, audit and final authority/purchase checks. */
export async function financeAttachmentCommandBoundary(database:SqlDatabase,scopes:readonly FinanceAttachmentPurchase[]) {
  if(!scopes.length)return undefined;const mode=await financePackageEnforcementMode();if(mode==="disabled"&&!scopes.some(scope=>scope.strictPurchase))return undefined;
  const unique=[...new Map(scopes.map(scope=>[`${scope.companyId}:${scope.capability}:${scope.purpose}`,scope])).values()].sort((a,b)=>a.companyId.localeCompare(b.companyId)||a.capability.localeCompare(b.capability));
  const boundaries=await Promise.all(unique.map(async scope=>{const key=`finance-file-purchase:${crypto.randomUUID()}`;return {key,boundary:(await primePurchaseBoundary(database,scope.strictPurchase?"enforced":mode,key,scope))!};}));
  const actors=[...new Map(scopes.flatMap(scope=>scope.actor?[[scope.actor.assignmentId,scope.actor] as const]:[])).values()];
  const authority=async(phase:string)=>{const steps=[];for(const actor of actors){
    const key=`finance-file-${phase}:${crypto.randomUUID()}`;
    const plan=await nativeFinanceReadStatement('finance_rd_attachment_purchase_scope',[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId]);
    steps.push(nativeFinanceLockEffect('finance_lock_assignments_rows', [actor.assignmentId,actor.companyId], database),...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),
      assertionPlan(database,key,"finance-file-assignment",plan),clearWorkflowCommandAssertions(database,key));
  }return steps;};
  const source=async(phase:string)=>{const steps=[];for(const scope of scopes){
    if(!scope.document||!scope.actor)continue;
    const key=`finance-file-source-${phase}:${crypto.randomUUID()}`;
    const guards=await financeDocumentSourceGuards(database,scope.actor,scope.document.kind,scope.document.id,scope.capability,key,scope.document.commerceProof);
    const batch=scope.supplierBatchWitness?[nativeFinanceGuard('finance_guard_supplier_batch_owner',key,"finance-supplier-batch-owner",[scope.document.id,scope.companyId,scope.supplierBatchWitness])]:[];
    steps.push(...(guards.length||batch.length?[...guards,...batch,clearWorkflowCommandAssertions(database,key)]:[]));
  }return steps;};
  return {before:[...boundaries.flatMap(item=>item.boundary.before),...await authority("before"),...(await source("before"))],after:[...financeDeferredEffectStatements(database),...await authority("after"),...(await source("after")),...boundaries.flatMap(item=>item.boundary.after),...boundaries.map(item=>clearWorkflowCommandAssertions(database,item.key))],observe:mode==="shadow"?observePurchaseResults:undefined};
}
