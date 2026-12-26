import "server-only";
import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {holdingResources} from "@erpx/platform-runtime-server/public/runtime";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses} from "@erpx/commercial-server/public/purchase-boundary-client";
import {financePackageEnforcementMode} from "@erpx/commercial-server/public/development-package-enforcement";
import {requireFinanceCurrentAuthority,withFinancePurchasedCommand} from "@erpx/finance-server/adapters/purchase-boundary";
import type {CapabilityPurpose} from "@erpx/commercial-server/public/rules/packages";
import {nativeFinanceReadFirst} from './native-finance-read';

type Target={kind:"invoice"|"payment";id:string};
type Command={key:string;operation:string;purpose:CapabilityPurpose};
async function serviceSource(database:SqlDatabase,actor:WorkContext,target:Target){
 const kind=target.kind==='payment'?'service_payment_source_payment':'service_payment_source_invoice';
 return nativeFinanceReadFirst<{id:string;invoice_id:string}>(kind,[target.id,actor.companyId],database);
}
/** Remaining consumer: non-Field Finance banking commands. Field targets are
 * unavailable here; their complete command goes through native ports. Remove
 * this entry when the remaining banking owner migrates. It writes no Field data. */
export async function withLegacyPaymentCommand<Result>(actor:WorkContext,target:Target|undefined,command:Command,run:(database?:SqlDatabase)=>Promise<Result>){
 if(target){
  const database=(await holdingResources(actor.holdingId)).write;
  const kind=target.kind==='invoice'?'service_payment_legacy_invoice':'service_payment_legacy_payment';
  const source=await nativeFinanceReadFirst<{marker:boolean;scoped:boolean}>(kind,[target.id,target.id,actor.companyId],database);
  if(!source||typeof source.marker!=='boolean'||typeof source.scoped!=='boolean')throw new ApiError(503,'PAYMENT_OWNER_UNAVAILABLE','Could not verify this payment.');
  if(source.marker){
   if(!source.scoped)throw new ApiError(404,'PAYMENT_NOT_FOUND','Payment not found in this company.');
   throw new ApiError(503,'NATIVE_SERVICE_PAYMENT_REQUIRED','Use the current payment workflow. Your draft is retained.');
  }
 }
 return withFinancePurchasedCommand(actor,{...command,capability:'finance.banking'},run);
}
/** Minimal owner controls for one actual record, without grant/IAM snapshots. */
export async function servicePaymentPurchase(database:SqlDatabase,actor:WorkContext,target:Target){
 const mode=await financePackageEnforcementMode();if(mode==="disabled")return undefined;
 const source=await serviceSource(database,actor,target);if(!source)return undefined;
 await requireFinanceCurrentAuthority(database,actor,`service-payment-controls:${crypto.randomUUID()}`);
 const access=(await readPurchasedAccesses(database,mode,actor.companyId,["finance.service-invoice"]))["finance.service-invoice"];
 return {capability:"finance.service-invoice",settleExisting:access.settleExisting,history:access.history,revision:access.revision};
}
export async function servicePaymentControls(actor:WorkContext,target:Target){return servicePaymentPurchase((await holdingResources(actor.holdingId)).write,actor,target);}


