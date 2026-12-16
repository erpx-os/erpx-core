import 'server-only';
import {createHash} from 'node:crypto';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {lockMarketingFilePackageObligationSources,marketingFilePackageObligationFacts} from '@erpx/files-server/public/marketing-package-obligation-sources';
import {nativeMarketingLock,nativeMarketingReadAll} from './native-marketing-read';
type Input={companyId:string;packageId:string;packageVersion:number;moduleId:string;now:number};const sources=new WeakMap<SqlDatabase,string>();
export async function lockMarketingPackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await (await nativeMarketingLock('marketing-lock-package-obligation',{},database)).run();await lockMarketingFilePackageObligationSources(owner,lock);sources.set(database,companyId);}
export function assertMarketingPackageObligationSources(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('MARKETING_PACKAGE_OBLIGATION_SOURCE_REQUIRED');}
export async function marketingPackageObligations(owner:PostgresDatabase,database:SqlDatabase,input:Input){
 assertMarketingPackageObligationSources(owner,database,input.companyId);if(input.moduleId!=='marketing'||input.packageId!=='sales-marketing'||input.packageVersion!==1||!Number.isSafeInteger(input.now)||input.now<0)throw Error('MARKETING_PACKAGE_OBLIGATION_SCOPE_REQUIRED');
 const native=(await nativeMarketingReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>('marketing-package-obligations',{companyId:input.companyId},database)).results,files=await marketingFilePackageObligationFacts(owner,database,input.companyId),known=new Set(native.filter(fact=>fact.kind==='asset'||fact.kind==='campaign').map(fact=>`${fact.kind}:${fact.id}`)),facts=[...native,...files.map(fact=>({...fact,pending:fact.pending||!known.has(`${fact.target_type==='marketing_asset'?'asset':'campaign'}:${fact.target_id}`)}))];
 // Domain/provider activation has no native disconnect/callback reconciliation
 // receipt. Retiring its label cannot certify an external obligation as zero.
 return {companyId:input.companyId,packageId:input.packageId,moduleId:'marketing',observedAt:input.now,revision:createHash('sha256').update(JSON.stringify({companyId:input.companyId,packageVersion:input.packageVersion,facts})).digest('hex'),outstanding:facts.filter(fact=>fact.pending).length};
}
