import 'server-only';
import { executeNativeQuery } from "@erpx/platform-runtime-server/public/native-plan";
import { planIdentityControlRead } from "./native-control-read-plan";
import { nativeIdentityWrite } from '@erpx/identity-access-server/public/native-identity-write';
import {createHash} from 'node:crypto';
import type {PoolClient,QueryResult} from 'pg';
import type {PostgresDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {requireFreshMfa} from "@erpx/identity-access-server/public/iam-mfa";
import type {IamActor} from "@erpx/identity-access-server/domain/iam-actor";
import type {IamCommandDirectoryIdentity,IamCommandMember,IamCommandReceipt,IamCommandRolePolicy,IamCommandWorkContext} from "@erpx/identity-access-server/domain/command-policy";
import {createIamCommand} from "@erpx/identity-access-server/application/iam-command";
const iamJsonField = (row: Record<string, unknown>, key: string): Record<string, unknown> => typeof row[key] === "string" ? { ...row, [key]: JSON.parse(row[key] as string) } : row;
/** Owner extensions are registered only on this command's original client.
 * They run after the complete IAM decision, receipt and audit, before commit. */
const ownerChecks = new WeakMap<PoolClient, (() => Promise<void>)[]>();
export function assertIamOwnerTransaction(client: PoolClient) {
 if (!ownerChecks.has(client)) throw new ApiError(503, "IAM_OWNER_COMPOSITION_REQUIRED", "This operation requires its complete owned IAM transaction.");
}
export function deferIamOwnerCheck(client: PoolClient, check: () => Promise<void>) {
 assertIamOwnerTransaction(client); ownerChecks.get(client)!.push(check);
}
export type IamOwnerPreparation = (client: PoolClient) => Promise<(() => Promise<void>) | undefined>;
export async function iamCommand<T>(db:PostgresDatabase,actor:IamActor,key:string,operation:string,payload:unknown,permission:string,action:(client:PoolClient)=>Promise<T>,prepareOwner?:IamOwnerPreparation):Promise<T>{return createIamCommand<T>({error:(status,code,message)=>new ApiError(status,code,message),now:Date.now,digest:value=>createHash('sha256').update(value).digest('hex'),transaction:async(actor,run)=>{const client=await db.pool.connect();let rollback:Awaited<ReturnType<typeof planIdentityControlRead>>|undefined;try{const [begin,commit,rb]=await Promise.all([planIdentityControlRead("pc_begin_serializable",[]),planIdentityControlRead("pc_commit",[]),planIdentityControlRead("pc_rollback",[])]);rollback=rb;await executeNativeQuery<QueryResult<Record<string,unknown>>>(client,begin);ownerChecks.set(client,[]);const capture=await prepareOwner?.(client);const result=await run({assignment:async actor=>{const plan=await planIdentityControlRead(actor.platform?"pc_transaction_assignment_platform":"pc_transaction_assignment_company",actor.platform?[actor.assignmentId,actor.userId]:[actor.assignmentId,actor.userId,actor.companyId]);return (await executeNativeQuery<QueryResult<Record<string,unknown>>>(client,plan)).rows[0] as never;},active:async(assignmentId,now)=>{const plan=await planIdentityControlRead("pc_assignment_active_query",[assignmentId,now]);return Boolean((await executeNativeQuery<QueryResult<{ok:boolean}>>(client, plan)).rows[0]?.ok);},allowed:async(role,companyId,permission)=>{const plan=await planIdentityControlRead("pc_role_allows_ok",[role,companyId,permission]);return Boolean((await executeNativeQuery<QueryResult<{ok:boolean}>>(client, plan)).rows[0]?.ok);},rolePolicy:async(role,companyId)=>{const plan=await planIdentityControlRead("pc_role_policy_lock",[role,companyId]);const row=(await executeNativeQuery<QueryResult<IamCommandRolePolicy>>(client, plan)).rows[0] ?? null;return row?iamJsonField(row as unknown as Record<string,unknown>,"grantable_json") as unknown as IamCommandRolePolicy:null;},member:async actor=>{const plan=await planIdentityControlRead("pc_member_for_share",[actor.companyId,actor.userId]);return (await executeNativeQuery<QueryResult<IamCommandMember>>(client, plan)).rows[0] ?? null;},directoryIdentity:async(actor,member)=>{const plan=await planIdentityControlRead("pc_transaction_directory_identity",[member.identity_id,actor.userId,actor.companyId]);return (await executeNativeQuery<QueryResult<IamCommandDirectoryIdentity>>(client, plan)).rows[0];},revoked:async actor=>{const plan=await planIdentityControlRead("pc_revoked_session_query",[actor.sessionId,actor.companyId,actor.userId]);return Boolean((await executeNativeQuery<QueryResult<Record<string,unknown>>>(client, plan)).rowCount);},workContext:async actor=>{const plan=await planIdentityControlRead("pc_work_context_lock",[actor.sessionId,actor.companyId]);return (await executeNativeQuery<QueryResult<IamCommandWorkContext>>(client, plan)).rows[0] ?? null;},receipt:async key=>{const plan=await planIdentityControlRead("pc_transaction_receipt",[key]);const row=(await executeNativeQuery<QueryResult<IamCommandReceipt>>(client, plan)).rows[0];return row?iamJsonField(row as unknown as Record<string,unknown>,"result") as unknown as IamCommandReceipt:row;},recovery:async(actor,now)=>{const plan=await planIdentityControlRead(actor.platform?"pc_recovery_authority_platform":"pc_recovery_authority_company",[actor.companyId,actor.platform?"platform_admin":"holding_owner",now]);return Boolean((await executeNativeQuery<QueryResult<Record<string,unknown>>>(client,plan)).rowCount);},perform:async()=>{const result=await action(client);await capture?.();return result;},freshMfa:requireFreshMfa,recordReceipt:async(request,result,now)=>{const{actor,key,digest}=request;const plan=await planIdentityControlRead("pc_transaction_receipt_record",[key,actor.companyId,actor.userId,digest,JSON.stringify(result),now]);await executeNativeQuery(client,plan);},recordAudit:async(request,result,now)=>{const{actor,key,operation,payload}=request;await nativeIdentityWrite("w_4db5f896c556", [
        crypto.randomUUID(),
        actor.companyId,
        actor.userId,
        actor.assignmentId,
        operation,
        key,
        JSON.stringify({
          input: payload,
          result,
          role: actor.role,
          scope: actor.scopeKind,
          roleRevision: actor.iam?.roleRevision,
        }),
        now(),
      ], undefined, actor.companyId);}});for(const check of ownerChecks.get(client)!)await check();await executeNativeQuery<QueryResult<Record<string,unknown>>>(client,commit);return result;}catch(error){if(rollback)await executeNativeQuery<QueryResult<Record<string,unknown>>>(client,rollback);if(['40001','40P01','23505'].includes((error as{code?:string}).code??''))throw new ApiError(409,'IAM_CONFLICT','Access changed. Refresh and review before retrying.');throw error;}finally{ownerChecks.delete(client);client.release();}}})(actor,key,operation,payload,permission);}
