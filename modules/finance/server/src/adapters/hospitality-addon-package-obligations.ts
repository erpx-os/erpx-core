import "server-only";
import {nativeFinanceLock} from './native-finance-lock';
import {nativeFinanceReadAll} from './native-finance-read';
import { assertPosAddonPackageObligationSources } from "@erpx/pos-server/public/addon-package-obligations";
import { assertPmsAddonPackageObligationSources } from "@erpx/pms-server/public/addon-package-obligations";
import { createHash } from "node:crypto";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { packageSettlementSource,type PackageSettlementSourceLock } from "@erpx/commercial-server/public/package-settlement-sources";

type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};
const sources=new WeakMap<SqlDatabase,string>();
export async function lockHospitalityAddonFinancePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
  const {database,companyId}=packageSettlementSource(owner,lock);
  await database.batch(await nativeFinanceLock('finance_lock_invoices_payments_share', [], database));
  sources.set(database,companyId);
}
export async function hospitalityAddonFinancePackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
  owner.assertActiveTransaction(database);
  if(sources.get(database)!==input.companyId)throw new Error('HOSPITALITY_ADDON_FINANCE_SOURCE_REQUIRED');
  if(input.moduleId!=='finance'||!['pos-restaurant','pos-hotel-charge','pms-minibar-linen'].includes(input.packageId)||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw new Error('HOSPITALITY_ADDON_FINANCE_SCOPE_REQUIRED');
  const posSource=input.packageId!=='pms-minibar-linen',pmsSource=input.packageId!=='pos-restaurant';
  if(posSource)assertPosAddonPackageObligationSources(owner,database,input.companyId,input.packageId);
  if(pmsSource)assertPmsAddonPackageObligationSources(owner,database,input.companyId,input.packageId);
  // Each query is selected by the exact owner package, not a caller supplied
  // record label. Shared Company clearing balances remain with the base owner.
  const posKind=posSource?(input.packageId==='pos-restaurant'?'hospitality_addon_pos_restaurant':'hospitality_addon_pos_hotel'):null;
  const pmsKind=pmsSource?(input.packageId==='pos-hotel-charge'?'hospitality_addon_pms_hotel':'hospitality_addon_pms_minibar'):null;
  const posFacts=posKind?(await nativeFinanceReadAll(posKind,[input.companyId,input.packageId],database)).results:[];
  const pmsFacts=pmsKind?(await nativeFinanceReadAll(pmsKind,[input.companyId,input.packageId],database)).results:[];
  const facts=[...posFacts,...pmsFacts];
  return {companyId:input.companyId,packageId:input.packageId,moduleId:'finance',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageId:input.packageId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.length};
}
