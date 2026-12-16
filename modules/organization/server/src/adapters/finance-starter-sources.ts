import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgAll, nativeOrgLock} from './native-organization-owner-write';

/** Company-owning row lock planned by the native Organization owner. */
export async function lockFinanceStarterCompany(db:SqlDatabase,companyId:string){return (await nativeOrgLock(db,companyId,'org_lock_finance_starter_company',[companyId])).first();}

/** Native-owned branch/department list. The authoritative SQL and its single
 * Company bind live in the Organization owner crate; no TS statement remains. */
export async function financeStarterOrganizationNodes(db:SqlDatabase,companyId:string){return nativeOrgAll<{id:string;kind:string;display_name:string}>(db,companyId,'finance_starter_organization_nodes',[companyId]);}
