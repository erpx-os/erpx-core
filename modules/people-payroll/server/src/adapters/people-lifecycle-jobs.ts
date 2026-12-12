import { nativePpQuery, withPpCallerUnit } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { PP_LOCK_LIFECYCLE_CASE_CLAIM, PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW, PP_LOCK_LIFECYCLE_PERSON_ROW, PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM, PP_LOCK_LIFECYCLE_WORKER_TRY, lifecycleCaseSourceImage, lifecyclePayrollDate, ppLockRows } from './pp-read-tail-r67-native';
import {PP_LOCK_LIFECYCLE_JOB_CLAIM_OPEN,PP_LOCK_LIFECYCLE_JOB_CLAIM_ENFORCED} from './pp-lock-tail-r68-native';
import { lifecycleJobSaved, lifecycleCompensationExists, lifecyclePriorPolicy, lifecycleCaseActive } from './pp-read-tail-r66-native';
import {projectWorkerJobPreflight,projectWorkerJobSourceLocks,prepareProjectWorkerJob} from '@erpx/people-payroll-server/adapters/project-worker-startup-jobs';
import { drainOrganizationDrafts } from "@erpx/organization-server/public/organization-drafts";
import "server-only";
import type { PostgresDatabase } from "@erpx/platform-runtime-server/public/runtime/postgres";
import type { LifecycleCase } from "@erpx/people-payroll-ui/lib/people-lifecycle";
import type { PoolClient } from 'pg';
import { type LifecycleEngagementFacts } from '@erpx/people-payroll-server/domain/people-lifecycle-jobs';
import { createPeopleLifecycleWorker, type PeopleLifecycleWorkerRepository } from '@erpx/people-payroll-server/application/people-lifecycle-jobs';
import { lifecycleIdentityEffects } from '@erpx/identity-access-server/public/people-lifecycle-worker-effects';
import { lifecycleOperationsEffects } from '@erpx/operations-server/public/people-lifecycle-worker-effects';
import { lifecycleOrganizationFacts } from '@erpx/organization-server/public/people-lifecycle-worker-effects';
import { lifecycleOutboxEffects } from '@erpx/workflow-server/public/people-lifecycle-worker-effects';
import {transactionDatabase} from '@erpx/platform-runtime-server/public/runtime/postgres';
import {peoplePackageEnforcementMode,holdingPurchaseReadLocks,purchaseCommandBoundary,runPurchaseBoundary,checkPurchasedCapability,purchaseCommandFailure,companyPurchaseReadLocks} from '@erpx/commercial-server/public/purchase-command-boundary';
import {purchasedCapabilityPredicate} from '@erpx/commercial-server/public/purchased-capability-sql';
import {flushFinanceDeferredEffects} from '@erpx/finance-server/public/finance-transactions';
import {clearWorkflowCommandAssertions} from "@erpx/workflow-server/public/command-assertion-effects";
import {PP_TX_COMMIT, PP_TX_ROLLBACK, PP_TX_SERIALIZABLE_BEGIN} from './pp-lock-tail-r68-native';
/** Raw pg clients return JSONB columns as text; parse the two lifecycle
 * case fields the worker consumes as objects (definition, review_snapshot). */
function parseJsonField(row: Record<string, unknown>, key: string) { const value = row[key]; if (typeof value === 'string') row[key] = JSON.parse(value); }
function parseLifecycleCases<T extends { definition?: unknown; review_snapshot?: unknown }>(rows: T[]): T[] { for (const row of rows) { parseJsonField(row, 'definition'); parseJsonField(row, 'review_snapshot'); } return rows; }
function repository(client: PoolClient): PeopleLifecycleWorkerRepository {
    const database = transactionDatabase(client);
    return { readAvailable() { return ppLockRows<{
            available: boolean;
        }>(PP_LOCK_LIFECYCLE_WORKER_TRY, [], database); },
        readRow(now: number) { return ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_SCHEDULED_CLAIM, [now, now], database).then(result => ({ rows: parseLifecycleCases(result.rows), rowCount: result.rowCount })); },
        readPeople(person_id: string, company_id: string) { return ppLockRows<{
            status: string;
        }>(PP_LOCK_LIFECYCLE_PERSON_ROW, [person_id, company_id], database, company_id); },
        readEngagement(engagement_id: string, person_id: string, company_id: string) { return ppLockRows<LifecycleEngagementFacts>(PP_LOCK_LIFECYCLE_ENGAGEMENT_ROW, [engagement_id, person_id, company_id], database, company_id); },
        applyEffect(...args) { return lifecycleIdentityEffects(client).applyEffect(...args); },
        applyEffect2(...args) { return lifecycleIdentityEffects(client).applyEffect2(...args); },
        applyEffect3(engagement_id: string, value: "ended" | "suspended", lastWorkingDate: string | null, now: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_1', [engagement_id, value, lastWorkingDate, now]); },
        applyEffect4(...args) { return lifecycleOperationsEffects(client).applyEffect4(...args); },
        applyEffect5(id: string, now: number) { return lifecycleCaseActive<{ ok: boolean }>(database, id, now).then(result => ({ rows: result.results, rowCount: result.results.length })); },
        readValid(...args) { return lifecycleIdentityEffects(client).readValid(...args); },
        readSaved(id: string) { return lifecycleJobSaved<{ review_snapshot: unknown }>(database, id).then(result => { result.results.forEach(row => parseJsonField(row, 'review_snapshot')); return { rows: result.results, rowCount: result.results.length }; }); },
        readPosition(...args) { return lifecycleOrganizationFacts(client).readPosition(...args); },
        applyEffect6(...args) { return lifecycleOrganizationFacts(client).applyEffect6(...args); },
        applyEffect7(...args) { return lifecycleIdentityEffects(client).applyEffect7(...args); },
        applyEffect8(...args) { return lifecycleIdentityEffects(client).applyEffect8(...args); },
        applyEffect9(company_id: string, person_id: string, effective_at: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_2', [company_id, person_id, effective_at]); },
        applyEffect10(company_id: string, person_id: string, effective_at: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_3', [company_id, person_id, effective_at]); },
        applyEffect11(...args) { return lifecycleIdentityEffects(client).applyEffect11(...args); },
        applyEffect12(id: string) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_4', [id]); },
        applyEffect13(value: string) { return lifecyclePayrollDate(database, value).then(result => ({ rows: result.results, rowCount: result.results.length })); },
        applyEffect14(engagement_id: string, id: unknown, value: unknown, value2: unknown, level_id: unknown, manager: string | null, title: unknown, now: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_5', [engagement_id, id, value, value2, level_id, manager, title, now]); },
        readPay(...args) { return lifecycleOrganizationFacts(client).readPay(...args); },
        readExisting(engagement_id: string) { return lifecycleCompensationExists<Record<string, unknown>>(database, engagement_id).then(result => ({ rows: result.results, rowCount: result.results.length })); },
        applyEffect15(engagement_id: string, pay_group_id: unknown) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_6', [engagement_id, pay_group_id]); },
        applyEffect16(value: string, engagement_id: string, value2: string, monthly_amount_minor: unknown, currency: unknown, created_by: string, now: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_7', [value, engagement_id, value2, monthly_amount_minor, currency, created_by, now]); },
        readPolicy(...args) { return lifecycleOrganizationFacts(client).readPolicy(...args); },
        readPrior(company_id: string, engagement_id: string, date: string) { return lifecyclePriorPolicy<{
            id: string;
            effective_from: string;
            effective_to: string | null;
            policy_key: string;
        }>(database, company_id, engagement_id, date).then(result => ({ rows: result.results, rowCount: result.results.length })); },
        applyEffect17(until: string, id: unknown) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_8', [until, id]); },
        applyEffect18(value: string, company_id: string, engagement_id: string, policy_version_id: unknown, effective: unknown, created_by: string, now: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_9', [value, company_id, engagement_id, policy_version_id, effective, created_by, now]); },
        applyEffect19(...args) { return lifecycleOperationsEffects(client).applyEffect19(...args); },
        applyEffect20(...args) { return lifecycleOperationsEffects(client).applyEffect20(...args); },
        applyEffect21(id: string, now: number) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_10', [id, now]); },
        applyEffect22(...args) { return lifecycleIdentityEffects(client).applyEffect22(...args); },
        applyEffect23(...args) { return lifecycleOutboxEffects(client).applyEffect23(...args); },
        applyEffect24(currentId: string, now: number, code: string) { return nativePpQuery<Record<string, unknown>>('pp_people_lifecycle_jobs_stmt_11', [currentId, now, code]); } };
}
export async function drainPeopleLifecycle(raw: PostgresDatabase, now = Date.now()) { const mode=await peoplePackageEnforcementMode();return createPeopleLifecycleWorker({ withSession: async (run) => { const client = await raw.pool.connect(); try {
        return await run({ repository: repository(client), transaction: async (run) => { const projectTarget=await projectWorkerJobPreflight(transactionDatabase(client),now);await ppLockRows(PP_TX_SERIALIZABLE_BEGIN, [], transactionDatabase(client)); try {
                const database=transactionDatabase(client),original=repository(client);
                let projectJob:Awaited<ReturnType<typeof prepareProjectWorkerJob>>|undefined;
                if(projectTarget){await projectWorkerJobSourceLocks(database);await database.batch(companyPurchaseReadLocks(database,projectTarget.company_id).slice(1));}
                let selected:Pick<LifecycleCase,'id'|'company_id'|'person_id'|'engagement_id'|'kind'>|undefined,boundary:ReturnType<typeof purchaseCommandBoundary>,boundaryKey:string|undefined,queuedAuthority:string|undefined,sourceImage:string|null=null;
                if(!projectTarget&&mode!=="disabled")await database.batch(holdingPurchaseReadLocks(database));
                const guarded={...original,readPeople:async(personId:string,companyId:string)=>{if(projectTarget&&!projectJob)projectJob=await prepareProjectWorkerJob(database,projectTarget);return original.readPeople(personId,companyId);},readRow:async(time:number)=>{
                    if(projectTarget){const rows=await ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_CASE_CLAIM,[projectTarget.id,projectTarget.company_id,time,time],database);return { rows: parseLifecycleCases(rows.rows), rowCount: rows.rowCount };}
                    const rows=mode!=="enforced"?await ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_JOB_CLAIM_OPEN,[time,time],database):await ppLockRows<LifecycleCase>(PP_LOCK_LIFECYCLE_JOB_CLAIM_ENFORCED,[time,time],database);
                    parseLifecycleCases(rows.rows);const row=rows.rows[0];if(mode!=="disabled"&&row){selected={id:row.id,company_id:row.company_id,person_id:row.person_id,engagement_id:row.engagement_id,kind:row.kind};sourceImage=await lifecycleCaseSourceImage(database, row.id);if(row.workflow==="placement")queuedAuthority=(row as LifecycleCase&{authorizing_assignment_id?:string}).authorizing_assignment_id;const scope={companyId:row.company_id,capability:"people.lifecycle",purpose:["offboarding","suspend"].includes(row.kind)?"settle-existing" as const:"new-work" as const};await checkPurchasedCapability(database,mode,scope);boundaryKey=`people-lifecycle-job:${crypto.randomUUID()}`;boundary=purchaseCommandBoundary(database,mode,boundaryKey,scope);await runPurchaseBoundary(database, boundary!.before);}
                    return rows;
                }};
                const result = await withPpCallerUnit(database,false,()=>run({ repository: guarded }));
                if(projectJob)await projectJob.finish();
                else if(selected){await flushFinanceDeferredEffects(database);if(queuedAuthority&&!(await original.readValid(queuedAuthority,Date.now())).rowCount)throw Error("LIFECYCLE_AUTHORITY_CHANGED");const current=await lifecycleCaseSourceImage(database, selected.id);if(!sourceImage||sourceImage!==current)throw Error("LIFECYCLE_PURCHASE_SOURCE_CHANGED");const observed=await runPurchaseBoundary(database, [...boundary!.after,clearWorkflowCommandAssertions(database, boundaryKey!)]);boundary!.observe?.(observed);}
                await ppLockRows(PP_TX_COMMIT, [], database);
                return result;
            }
            catch (error) {
                await ppLockRows(PP_TX_ROLLBACK, [], transactionDatabase(client));
                throw purchaseCommandFailure(error)??error;
            } } });
    }
    finally {
        client.release();
    } }, drainOrganizationDrafts: time => drainOrganizationDrafts(raw, time) }).drainPeopleLifecycle(now); }
