import { withFinancePurchasedCommand, withFinancePurchasedRead } from "@erpx/finance-server/adapters/purchase-boundary";
import { financeGroupEditions } from '@erpx/collaboration-server/public/native/native-finance-group-editions';
import { groupCompanyPurchases, groupEditionPurchases, requireGroupCompanyHistory, groupHistoryPredicate } from "@erpx/finance-server/adapters/group-purchase-sources";
import {groupReportingPersonNames} from '@erpx/people-payroll-server/public/finance-group-person-facts';
import { intercompanyPairSchema } from '@erpx/finance-server/public/finance-intercompany-pairs';
import { capturedFiscalClose } from "@erpx/finance-server/public/finance-fiscal-close-source";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { financeTransaction } from "@erpx/finance-server/public/finance-transactions";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {nativeFinanceGuard,nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { groupOwnershipWorkspace } from "@erpx/finance-server/public/finance-group-ownership";
import { intercompanyPairWorkspace } from "@erpx/finance-server/public/finance-intercompany-pairs";
import { intercompanyPairSource } from "@erpx/finance-server/public/finance-intercompany-pairs";
import { holdingResources as nativeHoldingResources } from '../../../../../platform/runtime/server/src/public/runtime';
import { replayCommand as nativeReplayCommand } from '@erpx/workflow-server/public/commands';
import {nativeFinanceCommandCommit} from '@erpx/finance-ui/public/native/native-finance-owner-envelope';
import { ApiError as NativeApiError } from '@erpx/platform-runtime-server/public/http';
import { type Row, groupReportEditionSchema, groupReportDecisionSchema } from '@erpx/finance-server/domain/finance-group-editions';
import { createFinanceGroupEditionsApplication, type FinanceGroupEditionsRepository, type FinanceGroupEditionsPorts } from '@erpx/finance-server/application/finance-group-editions';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
export { groupReportEditionSchema } from '@erpx/finance-server/domain/finance-group-editions';
export { groupReportDecisionSchema } from '@erpx/finance-server/domain/finance-group-editions';
function nativePorts(provided?: SqlDatabase, owned = false, inheritedHistory?: (company:string)=>string): FinanceGroupEditionsPorts<SqlStatement> {
    let database = provided!;
    let historySql: (company:string)=>string = inheritedHistory ?? (()=>"TRUE");
    const repository: FinanceGroupEditionsRepository<SqlStatement> = { async readSourceRegistration(holdingId: string, companyId: string, chartId: string) {
            await requireGroupCompanyHistory(database,companyId);
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_registration', [holdingId, companyId, chartId], database);
        },
        readSourcePeriods(companyId: string, periodIds: string[], entity: {
            companyId: string;
            chartId: string;
            periodIds: string[];
            method: "full" | "equity";
        }) {
            return nativeFinanceReadAll<Row>('finance_rd_group_edition_source_periods',[companyId, periodIds.join(',')],database);
        },
        readSourceLines(companyId: string, chartId: string, endDate: string) {
            return nativeFinanceReadAll<Row>('finance_rd_group_edition_source_lines',[companyId, chartId, endDate],database);
        },
        readSourcePair(id: string, holdingId: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_pair',[id, holdingId],database);
        },
        readSourceAcquisition(acquisitionId: string, holdingId: string, companyId: string, currency: string, endDate: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_acquisition',[acquisitionId, holdingId, companyId, currency, endDate],database);
        },
        readSourceOwnership(ownership_id: string | number, holdingId: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_ownership', [ownership_id, holdingId], database);
        },
        readSourceCalc(calculation_run_id: string | number | null, holdingId: string, companyId: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_calc', [calculation_run_id, holdingId, companyId], database);
        },
        readSourceCalc2(calculationRunId: string, holdingId: string, companyId: string, currency: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_calc_currency', [calculationRunId, holdingId, companyId, currency], database);
        },
        readSourceOwnership2(ownershipId: string, holdingId: string, startDate: string, endDate: string) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_ownership',[ownershipId,holdingId,startDate,endDate],database);
        },
        readSourceEffect(value: string, holdingId: string, investee_entity_id: string | number | null, endDate: string, currency: string, id: string | number | null) {
            return nativeFinanceReadFirst<Row>('finance_rd_group_edition_source_effect',[value, holdingId, investee_entity_id, endDate, currency, id],database);
        },
        readGetR(id: string, holdingId: string, companyId: string) {
            const kind = historySql("source->>'companyId'") === "TRUE" ? 'finance_rd_group_edition_point' : 'finance_rd_group_edition_point_enforced';
            return nativeFinanceReadFirst<Row>(kind, [id, holdingId, companyId], database);
        },
        stagePrepareGroupReportEditionEffect(id: string, holdingId: string, companyId: string, value: string | number | null, value2: string | number, value3: number, startDate: string, endDate: string, currency: string, value4: string, value5: string, value6: string, hash: string, csv: string, exportHash: string, userId: string, reason: string, now: number, now2: number) {
            return financeGroupEditions(database, companyId).prepare([id, holdingId, companyId, value, value2, value3, startDate, endDate, currency, value4, value5, value6, hash, csv, exportHash, userId, reason, now, now2]);
        },
        stageDecideGroupReportEditionEffect(now: number, id: string | number | null, holdingId: string) {
            return financeGroupEditions(database, holdingId).supersede([now, id]);
        },
        guard14(key: string, value: "group-edition-version", id: string, holdingId: string, expectedVersion: number) {
            return nativeFinanceGuard('finance_guard_group_edition_version', key, value, [id, holdingId, expectedVersion]);
        },
        stageDecideGroupReportEditionEffect2(value: "approved" | "rejected", userId: string, now: number, id: string, holdingId: string) {
            return financeGroupEditions(database, holdingId).decide([value, userId, now, id]);
        },
        readGroupReportEditionWorkspaceEffect(holdingId: string, companyId: string) {
            const kind = historySql("source->>'companyId'") === "TRUE" ? 'finance_rd_group_edition_list' : 'finance_rd_group_edition_list_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId, companyId], database);
        },
        readGroupExpansionWorkspaceEditionsownershippairschartsperiodsaccountsdocumentscalculations(holdingId: string) {
            const kind = historySql("c.company_id") === "TRUE" ? 'finance_rd_group_edition_charts' : 'finance_rd_group_edition_charts_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId], database);
        },
        readGroupExpansionWorkspaceEditionsownershippairschartsperiodsaccountsdocumentscalculations2(holdingId: string) {
            const kind = historySql("p.company_id") === "TRUE" ? 'finance_rd_group_edition_periods' : 'finance_rd_group_edition_periods_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId], database);
        },
        readGroupExpansionWorkspaceEditionsownershippairschartsperiodsaccountsdocumentscalculations3(holdingId: string) {
            const kind = historySql("a.company_id") === "TRUE" ? 'finance_rd_group_edition_accounts' : 'finance_rd_group_edition_accounts_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId], database);
        },
        readGroupExpansionWorkspaceEditionsownershippairschartsperiodsaccountsdocumentscalculations4(holdingId: string) {
            const kind = historySql("j.company_id") === "TRUE" ? 'finance_rd_group_edition_journals' : 'finance_rd_group_edition_journals_enforced';
            return nativeFinanceReadAll<Row>(kind, [holdingId], database);
        },
        readGroupExpansionWorkspaceEditionsownershippairschartsperiodsaccountsdocumentscalculations5(holdingId: string, companyId: string) {
            return nativeFinanceReadAll<Row>('finance_rd_group_edition_approved_runs',[holdingId,companyId],database);
        },
        readGroupRecordNamesPeople(companyId:string,ids:string[]){return groupReportingPersonNames(database,companyId,ids);},
        readGroupExpansionRecordRecord(holdingId: string, companyId: string, id: string, table: string) {
            const kind = table === "finance_group_report_editions"
                ? (historySql("source->>'companyId'") === "TRUE" ? 'finance_rd_group_edition_point' : 'finance_rd_group_edition_point_enforced')
                : table === "finance_ownership_interests"
                ? (historySql("ownership") === "TRUE" ? 'finance_rd_group_ownership_row' : 'finance_rd_group_ownership_row_enforced')
                : table === "finance_acquisitions"
                ? (historySql("acquisition") === "TRUE" ? 'finance_rd_group_acquisition_row' : 'finance_rd_group_acquisition_row_enforced')
                : (historySql("pair") === "TRUE" ? 'finance_rd_intercompany_pair_point' : 'finance_rd_intercompany_pair_point_enforced');
            return nativeFinanceReadFirst<Row>(kind, [id, holdingId, companyId], database);
        } };
    return { repository, parseIntercompanyPair: value => intercompanyPairSchema.parse(value), clock: { now: Date.now }, identifiers: { next: () => crypto.randomUUID() }, commands: { replay: (...args) => nativeReplayCommand(database, ...args), commit: (...args) => nativeFinanceCommandCommit(database, ...args) }, prepare: async (holding) => {
            historySql=await groupHistoryPredicate();
            if (!provided)
                database = (await nativeHoldingResources(holding)).write;
        }, batch: effects => database.batch(effects), transaction: run => owned && provided ? run(nativePorts(provided,true,historySql)) : financeTransaction(database, tx => run(nativePorts(tx,true,historySql))), digestBytes: bytes => crypto.subtle.digest('SHA-256', bytes), capturedFiscalClose: (...args) => fromNativeSync(() => capturedFiscalClose(...args)), requirePermission: (...args) => fromNativeSync(() => requirePermission(...args)), requireFinanceTool: (...args) => fromNative(() => requireFinanceTool(database, ...args)), requireFinanceMoneyScale: (...args) => fromNative(() => requireFinanceMoneyScale(database, ...args)), sha256: (...args) => fromNative(() => sha256(...args)), groupOwnershipWorkspace: (...args) => fromNative(() => groupOwnershipWorkspace(...args)), intercompanyPairWorkspace: (...args) => fromNative(() => intercompanyPairWorkspace(...args)), intercompanyPairSource: (...args) => fromNative(() => intercompanyPairSource(database, ...args)) };
}
function application(provided?: SqlDatabase, owned = false) { return createFinanceGroupEditionsApplication(nativePorts(provided,owned)); }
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
export async function prepareGroupReportEdition(actor: WorkContext, raw: z.input<typeof groupReportEditionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.group-edition.prepare",purpose:"settle-existing",capability:"finance.advanced",companyPurchases:()=>Promise.resolve(groupCompanyPurchases((raw.entities??[]).map(entity=>entity.companyId)))},tx=>invoke(()=>application(tx,true).prepareGroupReportEdition(actor,raw,key))); }
export async function decideGroupReportEdition(actor: WorkContext, id: string, raw: z.input<typeof groupReportDecisionSchema>, action: "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.group-edition.${action}`,purpose:"settle-existing",capability:"finance.advanced",companyPurchases:db=>groupEditionPurchases(db,actor,id)},tx=>invoke(()=>application(tx,true).decideGroupReportEdition(actor,id,raw,action,key))); }
export async function groupReportEditionExport(actor: WorkContext, id: string) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupReportEditionExport(actor, id)),"finance.advanced"); }
export async function groupEditionSourceJournal(actor: WorkContext, id: string, journalId: string) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupEditionSourceJournal(actor, id, journalId)),"finance.advanced"); }
export async function groupReportEditionWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupReportEditionWorkspace(actor)),"finance.advanced"); }
export async function groupExpansionWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupExpansionWorkspace(actor)),"finance.advanced"); }
export async function groupExpansionRecord(actor: WorkContext, kind: "finance_group_edition" | "finance_group_ownership" | "finance_group_acquisition" | "finance_group_pair", id: string) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupExpansionRecord(actor, kind, id)),"finance.advanced"); }
export async function groupEditionAccountSources(actor: WorkContext, id: string, accountCode: string, page: number) { return withFinancePurchasedRead(actor,db=>invoke(()=>application(db).groupEditionAccountSources(actor, id, accountCode, page)),"finance.advanced"); }
