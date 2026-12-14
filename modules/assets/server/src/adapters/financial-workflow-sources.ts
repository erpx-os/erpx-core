import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {hasPermission} from '@erpx/platform-contracts/permissions';
import {hasModuleAccess} from '@erpx/platform-catalogue/module-access';
import {assetCallerUnitStatement,ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK} from "./native-caller-unit";
import {nativeAssetsReadAll,nativeAssetsReadFirst} from "./native-assets-read";
/** Exact native physical links and original retirement/Maintenance sources.
 * No physical record is created or relabelled by the Finance continuation. */
export function assetsFinancialPhysicalSourceLocks(database:SqlDatabase){return [assetCallerUnitStatement(database,ASSET_PLAN_FINANCIAL_PHYSICAL_LOCK,[ASSET_FINANCIAL_PHYSICAL_LOCK_TOKEN])];}
export async function assetsFinancialPhysicalSource(database:SqlDatabase,companyId:string,financeAssetId:string){
 const value=await nativeAssetsReadFirst<{image:string;invalid:boolean}>("asset-financial-physical-source",{companyId,financeAssetId},database);
 if(!value)throw Error('Original physical Asset source unavailable');return value;
}
export async function assetsFinancialPhysicalLinks(database:SqlDatabase,actor:WorkContext,financeAssetId:string){
 if(!hasPermission(actor,'records.read')||!hasModuleAccess(actor.modules,'assets'))return [];
 return (await nativeAssetsReadAll<{id:string;code:string;name:string;status:string;version:number}>("asset-financial-physical-links",{companyId:actor.companyId,financeAssetId,branchId:actor.branchId,departmentId:actor.departmentId},database)).results;
}
