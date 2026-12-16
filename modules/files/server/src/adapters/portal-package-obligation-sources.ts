import 'server-only';
import type {PostgresDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {packageSettlementSource,type PackageSettlementSourceLock} from '@erpx/commercial-server/public/package-settlement-sources';
import {nativeFilesReadAll} from './native-files-command';
const sources=new WeakMap<SqlDatabase,string>();
export async function lockPortalFilePackageObligationSources(owner:PostgresDatabase,lock:PackageSettlementSourceLock){const {database,companyId}=packageSettlementSource(owner,lock);await nativeFilesReadAll('RD_FILES_PORTAL_OBLIGATION_LOCK', [], database, companyId);sources.set(database,companyId);}
export async function portalFilePackageObligationFacts(owner:PostgresDatabase,database:SqlDatabase,companyId:string){owner.assertActiveTransaction(database);if(sources.get(database)!==companyId)throw Error('PORTAL_FILES_PACKAGE_OBLIGATION_SOURCE_REQUIRED');return (await nativeFilesReadAll<{kind:string;id:string;fact:unknown;pending:boolean|null}>('RD_FILES_PORTAL_OBLIGATION_FACTS', [companyId], database, companyId)).results;}
