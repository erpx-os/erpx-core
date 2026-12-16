import 'server-only';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {nativeFilesReadAll} from './native-files-command';
const sources=new WeakMap<SqlDatabase,string>();
export async function lockPerformanceFilePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){
 const {database,companyId}=packageSettlementSource(owner,lock);await nativeFilesReadAll('RD_FILES_PERFORMANCE_OBLIGATION_LOCK', [], database, companyId);sources.set(database,companyId);
}
/** Private bound evidence and Legal-held bytes are retained history. Actual
 * unfinished uploads/scans and any existing public approval remain duties. */
export async function performanceFilePackageObligationFacts(owner:PostgresDatabase,database:SqlDatabase,companyId:string){
 owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('PERFORMANCE_FILES_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
 return (await nativeFilesReadAll<{kind:string;id:string;target_id:string;image:unknown;pending:boolean}>('RD_FILES_PERFORMANCE_OBLIGATION_FACTS', [companyId], database, companyId)).results;
}
