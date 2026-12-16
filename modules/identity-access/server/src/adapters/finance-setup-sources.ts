import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {iamRoles} from '@erpx/identity-access-server/public/iam-store';
import {planIdentityStatement} from './native-control-read-plan';
export async function financeSetupCandidates(db:SqlDatabase,companyId:string,now:number){const rows=(await planIdentityStatement(db,'pc_finance_setup_candidates',[companyId,now,now,now,now]).all<{user_id:string;role:string}>()).results,roles=await iamRoles(db,companyId,rows.map(r=>r.role));return {rows,permissions:[...roles].map(([role,definition])=>({role,permissions:definition.permissions}))};}
export async function financeSetupIndependent(db:SqlDatabase,companyId:string,preparers:string[],approvers:string[]){return Boolean(await planIdentityStatement(db,'pc_finance_setup_independent',[JSON.stringify(preparers),JSON.stringify(approvers),companyId]).first('ready'));}
