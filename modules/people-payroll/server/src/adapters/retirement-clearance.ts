import {clearanceAccessEnded, clearanceCaseRow, clearanceCaseTasks, clearanceCountryPacks, clearanceFinalPayOptions, clearanceFinalPays, clearanceTasks} from './pp-read-tail-r67-native';
import {withPeoplePurchasedRead} from "@erpx/people-payroll-server/adapters/people-purchases";
import {filterPeopleLifecycleWork} from "@erpx/people-payroll-server/adapters/record-purchases";
import "server-only";
import { type ClearanceKind, type ClearanceReference } from "@erpx/people-payroll-ui/lib/retirement";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { PreparationTask } from "@erpx/people-payroll-ui/lib/people-lifecycle";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requireFlowAccess } from "@erpx/workflow-server/public/flow-access";
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { retirementClearanceFacts } from '@erpx/identity-access-server/public/retirement-clearance-facts';
import { clearanceDocumentSource } from '@erpx/people-payroll-server/adapters/clearance-document-sources';
import { createRetirementClearanceApplication, type RetirementClearanceRepository } from '@erpx/people-payroll-server/application/retirement-clearance';

function application(database: SqlDatabase, cookie: string | null = null) {
    const repository: RetirementClearanceRepository = { eligibleOwner(...args) { return retirementClearanceFacts(database).eligibleOwner(...args); },
        tasks(companyId: string, branchId: string | null, branchId2: string | null, departmentId: string | null, departmentId2: string | null) {
            return clearanceTasks<PreparationTask & {
                legal_name: string;
                case_status: string;
            }>(database, companyId, branchId, branchId2, departmentId, departmentId2);
        },
        caseRow(id: string, companyId: string) {
            return clearanceCaseRow<{
                id: string;
                status: string;
                effective_at: number;
                definition: string;
                legal_name: string;
            }>(database, id, companyId);
        },
        caseTasks(id: string, companyId: string) { return clearanceCaseTasks<PreparationTask>(database, id, companyId); },
        finalPays(companyId: string, id: string) {
            return clearanceFinalPays<{
                task_id: string;
                preparation_id: string;
                run_id: string;
                status: string;
                version: number;
                pay_group_id: string;
                currency: string;
                period_start: string;
                period_end: string;
                pay_date: string;
                run_status: string;
                run_version: number;
            }>(database, companyId, id);
        },
        finalPayOptions(companyId: string, id: string) {
            return clearanceFinalPayOptions<{
                task_id: string;
                pay_group_id: string | null;
                currency: string;
                last_working_date: string | null;
            }>(database, companyId, id);
        },
        source: (companyId, id, kind) => clearanceDocumentSource(database, companyId, id, kind),
        accessEnded(companyId: string, id: string, now: number) { return clearanceAccessEnded(database, companyId, id, now); },
        directoryEvidence(...args) { return retirementClearanceFacts(database).directoryEvidence(...args); },
        countryPacks() {
            return clearanceCountryPacks<{
                id: string;
                version: string;
                effective_from: string;
                effective_to: string | null;
            }>(database);
        },
        owners(...args) { return retirementClearanceFacts(database).owners(...args); } };
    return createRetirementClearanceApplication({ repository, clock: { now: Date.now }, requireSourceAccess: async (actor, kind, id) => {
            try {
                return await requireFlowAccess(actor, kind, id, undefined, cookie);
            }
            catch (error) {
                if (error instanceof ApiError)
                    throw new BusinessRuleError(error.status, error.code, error.message);
                throw error;
            }
        } });
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function eligibleClearanceOwner(db: SqlDatabase, companyId: string, userId: string, kind: ClearanceKind) { return invoke(() => application(db).eligibleClearanceOwner(companyId, userId, kind)); }
export async function requireClearanceCompletion(db: SqlDatabase, actor: WorkContext, task: PreparationTask, input: {
    status?: string;
    reason?: string;
    references?: ClearanceReference[];
}, cookie: string | null = null) { return invoke(() => application(db, cookie).requireClearanceCompletion(actor, task, input)); }
export async function requireClearancePlan(db: SqlDatabase, actor: WorkContext, task: PreparationTask, assigneeId: string | null) { return invoke(() => application(db).requireClearancePlan(actor, task, assigneeId)); }
export async function retirementWork(db: SqlDatabase, actor: WorkContext) { return filterPeopleLifecycleWork(db,actor,await invoke(() => application(db).retirementWork(actor))); }
export async function clearanceCase(db: SqlDatabase, actor: WorkContext, id: string, cookie: string | null = null) { return withPeoplePurchasedRead(actor,"people.lifecycle",(tx,current)=>invoke(() => application(tx, cookie).clearanceCase(current,id)),undefined,db); }
export async function clearanceOwners(db: SqlDatabase, actor: WorkContext) { return invoke(() => application(db).clearanceOwners(actor)); }
