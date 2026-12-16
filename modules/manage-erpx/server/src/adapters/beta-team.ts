import { iamCommand } from "@erpx/identity-access-server/public/iam-transactions";
import { grantInput, proposeIamReview } from "@erpx/identity-access-server/public/iam-service";
import {validateIamGrant} from '@erpx/identity-access-server/public/iam-grants';
import { requireFreshMfa } from "@erpx/identity-access-server/public/iam-mfa";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { z } from "zod";
import { nativeManageCommit } from "./native-command-commit";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {
  authorityGuard,
  requireCompanyAuthority,
  type StaffActor,
} from "@erpx/operations-server/public/staff-policy";
import {
  branchStatements,
  memberStatements,
  type BetaUser,
} from "@erpx/manage-erpx-server/adapters/beta-onboarding";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { nativeOwnerWrite } from "./native-owner-write";
import { nativeBetaInvitationAcceptedUser, nativeBetaInvitationByToken, nativeManageGuardAssertion, nativeManageOwnerReadRow } from "./native-owner-read";
import { executeWithNativeEffects, nativeWorkflowWrite } from "@erpx/workflow-server/public/native-workflow-evidence";

import type {SqlStatement} from '@erpx/platform-runtime-server/public/runtime/types';
import type {PoolClient} from 'pg';
import {BusinessRuleError} from '@erpx/platform-shared-server/index';
import {createBetaTeamApplication,type BetaTeamRepository,type BetaInvitationRepository} from '@erpx/manage-erpx-server/application/team';
import {invitationSchema} from '@erpx/manage-erpx-server/domain/team';
export {invitationSchema} from '@erpx/manage-erpx-server/domain/team';
import {betaInvitationSources as owner0} from '@erpx/organization-server/public/beta-invitation-sources';
import {betaInvitationSources as owner1} from '@erpx/people-payroll-server/public/beta-invitation-sources';
import {betaInvitationSources as owner2} from '@erpx/identity-access-server/public/beta-invitation-sources';
import {betaInvitationSources as owner3} from '@erpx/workflow-server/public/beta-invitation-sources';
async function inward<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof ApiError)throw new BusinessRuleError(error.status,error.code,error.message);throw error;}}
// Local mirror of the identity iam-store JSON-field parse (iam-service-reads):
// on the raw application db the reviewed-invitation `payload` arrives as a
// JSON string; every other accept-flow execution is a native kind whose
// relied columns are scalars, so no proxy decode is needed.
const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;
async function exposed<T>(action:()=>Promise<T>){try{return await action();}catch(error){if(error instanceof BusinessRuleError)throw new ApiError(error.status,error.code,error.message);throw error;}}
function invitation(db:SqlDatabase,c:PoolClient):BetaInvitationRepository{return {async capacity(companyId:string,now:number){return nativeManageOwnerReadRow<{ok:boolean}>('manage_rd_beta_team_capacity',[companyId,now],c);},
// Native axum owner write executes the invitation insert in Rust.
async insertInvitation(id:string,email:string,branchId:string,userId:string,value:string,value2:number,now:number,role:"employee" | "it_admin"){
      await nativeOwnerWrite('me_beta_invitation_insert',[id,email,branchId,userId,value,value2,now,role],`me-invite:${id}`,{now},db);
      void c;
    },...owner0(db,c),...owner1(db,c),...owner2(db),...owner3(db),validateGrant:async(actor,grant)=>{await inward(()=>validateIamGrant(c,actor,grant));},review:(...args)=>inward(()=>proposeIamReview(c,...args))};}
function repository(db:SqlDatabase):BetaTeamRepository<SqlStatement>{return {
// Native axum owner plans the byte-identical invitation point read; no TS SQL remains.
async invitation(value:string){return nativeBetaInvitationByToken(db,value);},
guardInvitation(key:string,value:"invite",id:string,value2:string,now:number){return nativeManageGuardAssertion(
        db,
        key,
        value,
        'manage_guard_invitation_open',
        [id, value2, now],
      );},
guardCapacity(key:string,value:"capacity",company_id:string,company_id2:string){return nativeManageGuardAssertion(
        db,
        key,
        value,
        'manage_guard_beta_member_capacity',
        [company_id, company_id2],
      );},
async prepareAcceptedInvitation(id:string,now:number,id2:string){return nativeOwnerWrite('me_beta_invitation_accept',[id,now,id2],`me-invite-accept:${id}`,{now},db);},
// Native axum owner plans the byte-identical accepted-user point read.
async acceptedUser(id:string){return nativeBetaInvitationAcceptedUser(db,id);},
guardBranchCapacity(key:string,value:"branch-capacity",companyId:string,companyId2:string){return nativeManageGuardAssertion(
        db,
        key,
        value,
        'manage_guard_beta_branch_capacity',
        [companyId, companyId2],
      );},...owner0(db),...owner1(db),...owner2(db),reviewedInvitation:async(company_id:string,id:string)=>{const row=await owner2(db).reviewedInvitation(company_id,id);return row?iamJsonField(row as unknown as Record<string,unknown>,'payload') as typeof row:null;},...owner3(db),prepareAcceptanceAudit(value:string,key:string,id:string,value2:string,id2:string,now:number){return nativeWorkflowWrite('wf_native_beta_invitation_sources_2',[value,key,id,value2,id2,now]);},async batch(effects){await executeWithNativeEffects(db,effects,{db,now:Date.now()});},commit:(...args)=>nativeManageCommit(db,...args),authorityGuard:(...args)=>authorityGuard(db,...args),memberStatements:(...args)=>memberStatements(db,...args),branchStatements:(...args)=>branchStatements(db,...args)};}
function application(db:SqlDatabase){return createBetaTeamApplication({parseGrant:input=>grantInput.parse(input),repository:repository(db),clock:{now:()=>Date.now()},identifiers:{next:()=>crypto.randomUUID()},hash:sha256,requireCompanyAuthority:(...args)=>inward(()=>requireCompanyAuthority(db,...args)),requireFreshMfa:(...args)=>inward(()=>requireFreshMfa(...args)),invitationCommand:(actor,key,operation,input,permission,action)=>inward(()=>iamCommand(db as PostgresDatabase,actor,key,operation,input,permission,c=>action(invitation(db,c))))});}
export async function inviteMember(db: SqlDatabase,actor: StaffActor,rawInput: z.input<typeof invitationSchema>,key: string,token: string){return exposed(()=>application(db).inviteMember(actor,rawInput,key,token));}
export async function acceptMember(db: SqlDatabase,user: BetaUser,token: string){return exposed(()=>application(db).acceptMember(user,token));}
export async function addBetaBranch(db: SqlDatabase,actor: StaffActor,name: string,key: string){return exposed(()=>application(db).addBetaBranch(actor,name,key));}

