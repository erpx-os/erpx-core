import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {transactionDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import type {PoolClient} from 'pg';
import {nativeOrgOne,nativeOrgUnboundOne} from './native-organization-owner-write';

export function betaInvitationSources(db:SqlDatabase,c?:PoolClient){return {async activeBranch(branchId:string,companyId:string){return !!(await nativeOrgOne(transactionDatabase(c!),companyId,'org_read_branch_active',[branchId,companyId]));},
async invitationBranch(branch_id:string){return nativeOrgUnboundOne<{ company_id: string }>(db,'org_read_system_branch_company',[branch_id]);}};}
