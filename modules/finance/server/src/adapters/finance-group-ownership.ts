import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceOwnerWriteSystem } from './native-finance-owner-write';
import { groupCompanyPurchases, groupRecordPurchases, groupHistoryPredicate } from "@erpx/finance-server/adapters/group-purchase-sources";
import "server-only";
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { replayCommand as nativeReplayCommand } from '@erpx/workflow-server/public/commands';
import {nativeFinanceCommandCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type Row, ownershipEditionSchema, acquisitionEditionSchema, groupEvidenceDecisionSchema } from '@erpx/finance-server/domain/finance-group-ownership';
import { createFinanceGroupOwnershipApplication, type FinanceGroupOwnershipRepository, type FinanceGroupOwnershipPorts } from '@erpx/finance-server/application/finance-group-ownership';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
export { ownershipEditionSchema } from '@erpx/finance-server/domain/finance-group-ownership';
export { acquisitionEditionSchema } from '@erpx/finance-server/domain/finance-group-ownership';
export { groupEvidenceDecisionSchema } from '@erpx/finance-server/domain/finance-group-ownership';
function nativePorts(provided?: SqlDatabase, owned = false, inheritedHistory?: (company:string)=>string): FinanceGroupOwnershipPorts<SqlStatement> {
    let database = provided!;
    let historySql: (company:string)=>string = inheritedHistory ?? (()=>"TRUE");
    const repository: FinanceGroupOwnershipRepository<SqlStatement> = { readGetRow(id: string, holdingId: string, companyId: string, table: "finance_ownership_interests" | "finance_acquisitions") {
            const kind = table === "finance_ownership_interests"
                ? (historySql("ownership") === "TRUE" ? 'finance_rd_group_ownership_row' : 'finance_rd_group_ownership_row_enforced')
                : (historySql("acquisition") === "TRUE" ? 'finance_rd_group_acquisition_row' : 'finance_rd_group_acquisition_row_enforced');
            return nativeFinanceReadFirst<Row>(kind, [id, holdingId, companyId], database);
        },
        readOwnershipSourceEntities(holdingId: string, investorCompanyId: string, investeeCompanyId: string) {
            return nativeFinanceReadAll<Row>('finance_rd_group_entities_pair',[holdingId, investorCompanyId, investeeCompanyId],database);
        },
        readOwnershipSourceOverlap(holdingId: string, id: string | number | null, id2: string | number | null, value: string | number, value2: string, effectiveFrom: string) {
            return nativeFinanceReadFirst('finance_rd_group_ownership_source_overlap', [holdingId, id, id2, value, value2, effectiveFrom], database);
        },
        async stagePrepareOwnershipEditionEffect(id: string, holdingId: string, companyId: string, value: string | null, id2: string | number | null, id3: string | number | null, method: "subsidiary" | "equity" | "cost" | "excluded", ownershipBps: number, votingBps: number, controlAssessment: string, effectiveFrom: string, value2: string | null, userId: string, now: number, now2: number, hash: string, value3: string, reason: string) {
            return await nativeFinanceOwnerWriteSystem(database, companyId, 'ownership_interest_insert', [id, holdingId, companyId, value, id2, id3, method, ownershipBps, votingBps, controlAssessment, effectiveFrom, value2, userId, now, now2, hash, value3, reason]);
        },
        async stageDecideOwnershipEditionEffect(end: string, now: number, id: string | number | null, version: string | number | null) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'ownership_interest_retire', [end, now, id, version]);
        },
        guard6(key: string, value: "ownership-version", id: string, holdingId: string, companyId: string, expectedVersion: number) {
            return nativeFinanceGuard('finance_guard_group_ownership_draft_version', key, value, [id, holdingId, companyId, expectedVersion]);
        },
        async stageDecideOwnershipEditionEffect2(value: "approved" | "rejected", userId: string, now: number, id: string) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'ownership_interest_decide', [value, userId, now, id]);
        },
        readAcquisitionSourceEffect(companyId: string, ownershipId: string, acquisitionDate: string, currency: string, value: string | number, currentId: string) {
            return nativeFinanceReadFirst('finance_rd_acquisition_source_effect',[companyId, ownershipId, acquisitionDate, currency, value, currentId],database);
        },
        async stagePrepareAcquisitionEditionEffect(calcId: string, companyId: string, holdingId: string, currency: string, calcHash: string, value: string, value2: string, value3: string, userId: string, now: number, now2: number) {
            return await nativeFinanceOwnerWriteSystem(database, companyId, 'group_calc_run_insert', [calcId, companyId, holdingId, currency, calcHash, value, value2, value3, userId, now, now2]);
        },
        async stagePrepareAcquisitionEditionEffect2(value: string, calcId: string, userId: string, reason: string, value2: string, now: number) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'group_calc_event_prepare', [value, calcId, userId, reason, value2, now]);
        },
        async stagePrepareAcquisitionEditionEffect3(id: string, holdingId: string, companyId: string, ownershipId: string, investee_entity_id: string | number | null, acquisitionDate: string, currency: string, value: string, value2: string, nciMeasurement: "fair_value" | "proportionate", value3: string, value4: string, value5: string, value6: string, value7: string, cguReference: string, calcId: string, userId: string, now: number, now2: number, hash: string, value8: string, reason: string, value9: string | null, value10: number | null) {
            return await nativeFinanceOwnerWriteSystem(database, companyId, 'acquisition_insert', [id, holdingId, companyId, ownershipId, investee_entity_id, acquisitionDate, currency, value, value2, nciMeasurement, value3, value4, value5, value6, value7, cguReference, calcId, userId, now, now2, hash, value8, reason, value9, value10]);
        },
        readDecideAcquisitionEditionCalc(calculation_run_id: string | number | null, companyId: string, holdingId: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_calc_run_prepared',[calculation_run_id, companyId, holdingId],database);
        },
        guard13(key: string, value: "acquisition-parent", id: string | number | null, companyId: string, holdingId: string, value2: number) {
            return nativeFinanceGuard('finance_guard_acquisition_approved_version',key,value,[id, companyId, holdingId, value2]);
        },
        async stageDecideAcquisitionEditionEffect(now: number, id: string | number | null) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'acquisition_supersede', [now, id]);
        },
        guard15(key: string, value: "acquisition-version", id: string, companyId: string, holdingId: string, expectedVersion: number) {
            return nativeFinanceGuard('finance_guard_acquisition_draft_version',key,value,[id, companyId, holdingId, expectedVersion]);
        },
        async stageDecideAcquisitionEditionEffect2(status: "approved" | "rejected", userId: string, now: number, id: string) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'acquisition_decide', [status, userId, now, id]);
        },
        async stageDecideAcquisitionEditionEffect3(status: "approved" | "rejected", userId: string, userId2: string, now: number, calculation_run_id: string | number | null, companyId: string) {
            return await nativeFinanceOwnerWriteSystem(database, companyId, 'group_calc_run_decide', [status, userId, userId2, now, calculation_run_id, companyId]);
        },
        async stageDecideAcquisitionEditionEffect4(value: string, calculation_run_id: string | number | null, action: "approve" | "reject", userId: string, reason: string, value2: string, now: number) {
            return await nativeFinanceOwnerWriteSystem(database, 'system', 'group_calc_event_decide', [value, calculation_run_id, action, userId, reason, value2, now]);
        },
        readGroupOwnershipWorkspaceOwnershipacquisitionsentities(holdingId: string, companyId: string) {
            const kind = historySql("ownership") === "TRUE" ? 'finance_rd_group_ownership_list' : 'finance_rd_group_ownership_list_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId, companyId], database);
        },
        readGroupOwnershipWorkspaceOwnershipacquisitionsentities2(holdingId: string, companyId: string) {
            const kind = historySql("acquisition") === "TRUE" ? 'finance_rd_group_acquisition_list' : 'finance_rd_group_acquisition_list_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId, companyId], database);
        },
        readGroupOwnershipWorkspaceOwnershipacquisitionsentities3(holdingId: string) {
            return nativeFinanceReadAll<Row>('finance_rd_group_entities_active',[holdingId],database);
        } };
    return { repository, clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, commands: { replay: (...args) => nativeReplayCommand(database, ...args), commit: (...args) => nativeFinanceCommandCommit(database, ...args) }, prepare: async (holding) => {
            historySql=await groupHistoryPredicate();
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, batch: effects => database.batch(effects), transaction: run => owned && provided ? run(nativePorts(provided,true,historySql)) : financeTransaction(database, tx => run(nativePorts(tx,true,historySql))), digestBytes: bytes => crypto.subtle.digest('SHA-256', bytes), requirePermission: (...args) => fromNativeSync(() => requirePermission(...args)), requireFinanceTool: (...args) => fromNative(() => requireFinanceTool(database, ...args)), requireFinanceMoneyScale: (...args) => fromNative(() => requireFinanceMoneyScale(database, ...args)), sha256: (...args) => fromNative(() => sha256(...args)) };
}
function application(provided?: SqlDatabase, owned = false) { return createFinanceGroupOwnershipApplication(nativePorts(provided,owned)); }
async function fromNative<Result>(run: () => Promise<Result> | Result): Promise<Result> {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
function fromNativeSync<Result>(run: () => Result): Result {
    try {
        return run();
    }
    catch (error) {
        if (error instanceof NativeApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function invoke<Result>(run: () => Promise<Result>) {
    try {
        return await run();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new NativeApiError(error.status, error.code, error.message);
        throw error;
    }
}
export async function prepareOwnershipEdition(actor: WorkContext, raw: z.input<typeof ownershipEditionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.ownership.prepare",purpose:"new-work",capability:"finance.advanced",companyPurchases:()=>Promise.resolve(groupCompanyPurchases([raw.investorCompanyId,raw.investeeCompanyId]))},tx=>invoke(()=>application(tx,true).prepareOwnershipEdition(actor,raw,key))); }
export async function decideOwnershipEdition(actor: WorkContext, id: string, raw: z.input<typeof groupEvidenceDecisionSchema>, action: "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.ownership.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>groupRecordPurchases(db,actor,"ownership",id)},tx=>invoke(()=>application(tx,true).decideOwnershipEdition(actor,id,raw,action,key))); }
export async function prepareAcquisitionEdition(actor: WorkContext, raw: z.input<typeof acquisitionEditionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.acquisition.prepare",purpose:"new-work",capability:"finance.advanced",companyPurchases:db=>groupRecordPurchases(db,actor,"ownership",raw.ownershipId)},tx=>invoke(()=>application(tx,true).prepareAcquisitionEdition(actor,raw,key))); }
export async function decideAcquisitionEdition(actor: WorkContext, id: string, raw: z.input<typeof groupEvidenceDecisionSchema>, action: "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.acquisition.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>groupRecordPurchases(db,actor,"acquisition",id)},tx=>invoke(()=>application(tx,true).decideAcquisitionEdition(actor,id,raw,action,key))); }
export async function groupOwnershipWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupOwnershipWorkspace(actor)),"finance.advanced"); }
