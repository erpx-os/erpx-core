import {executeWithNativeEffects} from '@erpx/workflow-server/public/native-workflow-evidence';
import "server-only";
import {randomUUID} from "node:crypto";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import {iamMutationGuards} from "@erpx/identity-access-server/public/iam-store";
import {workContextGuards} from '@erpx/workflow-server/public/command-guards';
import {holdingResources} from "../../../../../platform/runtime/server/src/public/runtime";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {checkPurchasedCapability, readPurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {commercePackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {nativeProcurementReadFirst} from './native-procurement-read';

const capability="supply.purchasing";
type SupplierBillPurchase={newWork:boolean;settleExisting:boolean;history:boolean;revision:string};
const billScopeKinds:Record<string,string>={"commerce.read":'procurement_rd_bill_scope_commerce_read',"finance.read":'procurement_rd_bill_scope_finance_read',"finance.write":'procurement_rd_bill_scope_finance_write',"finance.approve":'procurement_rd_bill_scope_finance_approve'};
async function authority(database:SqlDatabase,actor:WorkContext,permissions:readonly string[],key:string){
 for(const permission of permissions){const kind=billScopeKinds[permission];if(!kind)throw new ApiError(403,"SUPPLIER_BILL_ACCESS_CHANGED","Choose a current authorized supplier-invoice work role.");const row=await nativeProcurementReadFirst<{allowed:boolean}>(kind,[actor.assignmentId,actor.userId,actor.role,actor.companyId,actor.branchId,actor.departmentId],database);if(!row?.allowed)throw new ApiError(403,"SUPPLIER_BILL_ACCESS_CHANGED","Choose a current authorized supplier-invoice work role.");}
 await executeWithNativeEffects(database, [...workContextGuards(database,actor,key),...iamMutationGuards(database,actor,key),clearWorkflowCommandAssertions(database, key)], {db:database,companyId:actor.companyId,key,now:Date.now()});
}
export async function supplierBillPurchaseAccess(database:SqlDatabase,actor:WorkContext){const mode=await commercePackageEnforcementMode();if(mode==="disabled")return undefined;await authority(database,actor,["finance.read"],`bill-read:${randomUUID()}`);return readPurchasedAccess(database,mode,{companyId:actor.companyId,capability});}
export async function withSupplierBillPurchasedRead<Result>(actor:WorkContext,run:(database?:SqlDatabase,purchase?:SupplierBillPurchase)=>Promise<Result>,provided?:SqlDatabase,id?:string){const mode=await commercePackageEnforcementMode();if(mode==="disabled")return run(provided);const database=provided??(await holdingResources(actor.holdingId)).write;await checkPurchasedCapability(database,mode,{companyId:actor.companyId,capability,purpose:"history"});const access=await supplierBillPurchaseAccess(database,actor);if(id&&!await image(database,actor,id))throw new ApiError(404,"SUPPLIER_BILL_NOT_FOUND","The actual supplier invoice source was not found.");return run(database,access?{newWork:access.newWork,settleExisting:access.settleExisting,history:access.history,revision:access.revision}:undefined);}
async function image(database:SqlDatabase,actor:WorkContext,id:string){
 return nativeProcurementReadFirst<string>('procurement_rd_supplier_bill_purchase_image',[id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId],database);
}
