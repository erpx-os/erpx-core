import 'server-only';
import {createHash} from 'node:crypto';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {loadIamAuthority} from '@erpx/identity-access-server/public/iam-store';
import {readPurchasedAccesses} from '@erpx/commercial-server/public/purchase-boundary-client';
import {nativeFinanceReadFirst} from './native-finance-read';
export type AssetsFinancialProductScope={companyId:string;branchId:string|null;departmentId:string|null;userId:string;assignmentId:string;assignmentVersion:number;role:string;sessionId:string;beta?:boolean};
/** Exact Assets financial workspace/record only, before Work role selection.
 * No general Finance, Asset discovery or acting context is manufactured. */
export async function assetsFinancialProductEntry(database:SqlDatabase,scope:AssetsFinancialProductScope,target:{assetId?:string}={}){
 if(scope.beta||scope.branchId||scope.departmentId||!scope.sessionId||!Number.isSafeInteger(scope.assignmentVersion)||scope.assignmentVersion<1)return null;
 let iam:Awaited<ReturnType<typeof loadIamAuthority>>;try{iam=await loadIamAuthority(database,scope.companyId,scope.userId,scope.role,scope.sessionId);}catch(error){if(error instanceof ApiError&&(error.status===401||error.status===403))return null;throw error;}
 const caps=['assets.register','finance.asset-recognition','finance.asset-disposal'] as const,access=await readPurchasedAccesses(database,'enforced',scope.companyId,caps);
 if(!access['assets.register'].history||!access['finance.asset-recognition'].history&&!access['finance.asset-disposal'].history)return null;
 const current=await nativeFinanceReadFirst('finance_rd_assets_financial_product_entry',[scope.companyId,scope.assignmentId,scope.userId,scope.role,scope.assignmentVersion,scope.assignmentId,scope.userId,scope.role,target.assetId??null,target.assetId??null],database);
 return current?{revision:createHash('sha256').update(JSON.stringify([scope.companyId,target.assetId??null,scope.assignmentId,scope.assignmentVersion,scope.role,iam.identityVersion,iam.roleRevision,iam.hrAppointmentVersion,...caps.map(cap=>access[cap].revision)])).digest('hex'),purchasePurpose:'history' as const}:null;
}
