import { nativePpGuard, nativePpLock, nativePpStatement } from '@erpx/people-payroll-server/adapters/native-people-payroll-command';
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';
import {activePayee} from './pp-read-tail-r53-native';
import { withPayrollPurchasedCommand, withPayrollPurchasedRead } from "@erpx/people-payroll-server/adapters/payroll-purchases";
import "server-only";
import { z } from "zod";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativePpCommit} from '@erpx/people-payroll-server/adapters/native-people-payroll-commit';
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import {snapshotMoney} from '@erpx/finance-server/public/company-money';
import { assertProductionModuleEnabled, productionFeatureGuard } from "@erpx/pms-server/public/feature-availability";
import { thaiEvidenceForEmployee, thaiEvidenceGuards, thaiPackForRun, type PayrollStatutoryRun } from "@erpx/people-payroll-server/adapters/payroll-statutory";
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { type Row, payrollAdjustmentCreateSchema, payrollAdjustmentEditSchema } from '@erpx/people-payroll-server/domain/payroll-adjustments';
import { createPayrollAdjustmentApplication, type PayrollAdjustmentRepository } from '@erpx/people-payroll-server/application/payroll-adjustments';
export {payrollAdjustmentCreateSchema, payrollAdjustmentEditSchema} from "@erpx/people-payroll-server/domain/payroll-adjustments";
function application(provided?: SqlDatabase) {
    let database = provided!;
    const repository: PayrollAdjustmentRepository<SqlStatement> = { readOriginalSourceRun(runId: string, companyId: string) {
            return nativePeoplePayrollReadAll<{ source: string }>('people_payroll_rd_adj_original_run', [runId, companyId], database).then(result => result.results[0] ?? null);
        },
        readOriginalSourceItem(itemId: string, runId: string) {
            return nativePeoplePayrollReadAll<{ source: string }>('people_payroll_rd_adj_original_item', [itemId, runId], database).then(result => result.results[0] ?? null);
        },
        readOriginalSourceSlips(runId: string, itemId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_original_slips', [runId, itemId], database); },
        readTimeSourcesEntries(engagement_id: unknown, company_id: unknown, ids: string[]) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_time_sources', [engagement_id, company_id, ids], database); },
        stageRevisionStatementsEffect(id: string, runId: string, revision: number, taxableArrearsMinor: number, nonTaxableArrearsMinor: number, socialSecurityWageMinor: number, value: string, reason: string, evidenceRef: string, userId: string, key: string, now: number) { return nativePpStatement('pp_payroll_adjustments_stmt_1').bind(id, runId, revision, taxableArrearsMinor, nonTaxableArrearsMinor, socialSecurityWageMinor, value, reason, evidenceRef, userId, key, now); },
        stageRevisionStatementsEffect2(runId: string, revision: number, timeId: string) { return nativePpStatement('pp_payroll_adjustments_stmt_2').bind(runId, revision, timeId); },
        stageCreatePayrollAdjustmentEffect(value: string) { return nativePpLock("pp_lock_advisory", [value]); },
        guard8(key: string, value: "adjustment-original", originalRunId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_adjustment_original_run", key, value, [originalRunId, companyId, expectedVersion]); },
        guard9(key: string, value: string, value2: string, companyId: string, value3: string, value4: number) { return nativePpGuard("pp_guard_adjustment_time_approved", key, value, [value2, companyId, value3, value4]); },
        stageCreatePayrollAdjustmentEffect2(id: string, companyId: string, pay_group_id: string, countryPackId: string, engagement_id: unknown, period_start: string, period_end: string, payDate: string, originalRunId: string, userId: string, now: number, now2: number) { return nativePpStatement('pp_payroll_adjustments_stmt_3').bind(id, companyId, pay_group_id, countryPackId, engagement_id, period_start, period_end, payDate, originalRunId, userId, now, now2); },
        stageCreatePayrollAdjustmentEffect3(id: string, companyId: string, originalRunId: string, originalItemId: string, engagement_id: unknown, sourceRef: string, source: string, value: string, userId: string, now: number) { return nativePpStatement('pp_payroll_adjustments_stmt_4').bind(id, companyId, originalRunId, originalItemId, engagement_id, sourceRef, source, value, userId, now); },
        readEditPayrollAdjustmentRow(runId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_edit_row', [runId, companyId], database).then(result => result.results[0] ?? null); },
        stageEditPayrollAdjustmentEffect(runId: string) { return nativePpLock("pp_lock_adjustment_by_run", [runId]); },
        guard14(key: string, value: "adjustment-edit-version", runId: string, companyId: string, expectedVersion: number) { return nativePpGuard("pp_guard_adjustment_edit_version", key, value, [runId, companyId, expectedVersion]); },
        stageEditPayrollAdjustmentEffect2(runId: string) { return nativePpStatement('pp_payroll_adjustments_stmt_5').bind(runId); },
        stageEditPayrollAdjustmentEffect3(runId: string) { return nativePpStatement('pp_payroll_adjustments_stmt_6').bind(runId); },
        stageEditPayrollAdjustmentEffect4(now: number, runId: string) { return nativePpStatement('pp_payroll_adjustments_stmt_7').bind(now, runId); },
        readPayrollAdjustmentInputsRow(id: string, company_id: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_inputs_row', [id, company_id], database).then(r => r.results[0] ?? null); },
        readPayrollAdjustmentInputsEngagement(engagement_id: unknown, company_id: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_inputs_engagement', [engagement_id, company_id], database).then(r => r.results[0] ?? null); },
        readPayrollAdjustmentInputsPayee(value: unknown, company_id: string) { return activePayee<Row>(database, value, company_id); },
        readPayrollAdjustmentInputsPriorAdjustments(original_item_id: unknown, id: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_prior_adjustments', [original_item_id, id], database); },
        stageCalculatePayrollAdjustmentRunEffect(id: string) { return nativePpLock("pp_lock_payroll_run_row", [id]); },
        guard23(key: string, value: "adjustment-run-version", id: string, companyId: string, version: number) { return nativePpGuard("pp_guard_adjustment_run_version", key, value, [id, companyId, version]); },
        stageCalculatePayrollAdjustmentRunEffect2(id: string) { return nativePpStatement('pp_payroll_adjustments_stmt_8').bind(id); },
        stageCalculatePayrollAdjustmentRunEffect3(value: string, digest: string, now: number, id: string) { return nativePpStatement('pp_payroll_adjustments_stmt_9').bind(value, digest, now, id); },
        stageCalculatePayrollAdjustmentRunEffect4(value: string, id: string, engagementId: string, value2: string, value3: string, gross: number, deductions: number, employer: number, net: number, now: number) { return nativePpStatement('pp_payroll_adjustments_stmt_10').bind(value, id, engagementId, value2, value3, gross, deductions, employer, net, now); },
        readPayrollAdjustmentSourceFreshRow(id: string) {
            return nativePeoplePayrollReadAll<{ input_snapshot_json: string }>('people_payroll_rd_adj_source_fresh_row', [id], database).then(r => r.results[0] ?? null);
        },
        readPayrollAdjustmentPanelRun(runId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_panel_run', [runId, companyId], database).then(result => result.results[0] ?? null); },
        readPayrollAdjustmentPanelAdjustments(runId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_panel_adjustments', [runId, companyId], database); },
        readPayrollAdjustmentPanelSource(runId: string, companyId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_panel_source', [runId, companyId], database).then(r => r.results[0] ?? null); },
        readPayrollAdjustmentPanelRevisions(runId: string) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_panel_revisions', [runId], database); },
        readPayrollAdjustmentPanelTimeOptions(runId: string, companyId: string, period_start: unknown, period_end: unknown) { return nativePeoplePayrollReadAll<Row>('people_payroll_rd_adj_panel_time_options', [runId, companyId, period_start, period_end], database); },
        stagePayrollAdjustmentGuardsEffect(id: string) { return nativePpLock("pp_lock_adjustment_by_run", [id]); },
        guard34(key: string, value: "adjustment-revision", id: string, company_id: string, sourceRevision: number, value2: string) { return nativePpGuard("pp_guard_adjustment_revision", key, value, [id, company_id, sourceRevision, value2]); },
        guard35(key: string, value: "adjustment-current-payee", value2: string, company_id: string, value3: number) { return nativePpGuard("pp_guard_adjustment_person", key, value, [value2, company_id, value3]); },
        guard36(key: string, value: "adjustment-current-engagement", value2: string, company_id: string, value3: number) { return nativePpGuard("pp_guard_adjustment_engagement", key, value, [value2, company_id, value3]); },
        guard37(key: string, value: "adjustment-prior-count", value2: string, id: string, length: number) { return nativePpGuard("pp_guard_adjustment_prior_count", key, value, [value2, id, length]); },
        stagePayrollAdjustmentGuardsEffect2(id: unknown) { return nativePpLock("pp_lock_time_entry_share", [id]); },
        guard39(key: string, value: string, value2: string, value3: number, id: string, sourceRevision: number) { return nativePpGuard("pp_guard_adjustment_time_claim", key, value, [value2, value3, id, sourceRevision]); } };
    return createPayrollAdjustmentApplication({ repository, clock: { now: Date.now }, hash: sha256, authorize: requirePermission, prepare: async (holding) => { database = provided ?? (await holdingResources(holding)).write; }, commands: { replay: (...args) => replayCommand(database, ...args), commit: (...args) => nativePpCommit(database, ...args) }, money: (actor, input) => snapshotMoney(database, actor, input), pack: run => thaiPackForRun(database, run), evidence: (run, id) => thaiEvidenceForEmployee(database, run, id), evidenceGuards: (...args) => thaiEvidenceGuards(database, ...args), moduleEnabled: (company, module) => assertProductionModuleEnabled(database, company, module), featureGuards: (...args) => productionFeatureGuard(database, ...args) });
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
export async function originalSource(db: SqlDatabase, companyId: string, runId: string, itemId: string) { return invoke(() => application(db).originalSource(companyId, runId, itemId)); }
export async function createPayrollAdjustment(actor: WorkContext, originalRunId: string, input: z.infer<typeof payrollAdjustmentCreateSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.adjustment.create", purpose: "settle-existing" }, tx => invoke(() => application(tx).createPayrollAdjustment(actor, originalRunId, input, key))); }
export async function editPayrollAdjustment(actor: WorkContext, runId: string, input: z.infer<typeof payrollAdjustmentEditSchema>, key: string) { return withPayrollPurchasedCommand(actor, { key: key, operation: "people.payroll.adjustment.edit", purpose: "settle-existing" }, tx => invoke(() => application(tx).editPayrollAdjustment(actor, runId, input, key))); }
export async function payrollAdjustmentInputs(db: SqlDatabase, run: PayrollStatutoryRun) { return invoke(() => application(db).payrollAdjustmentInputs(run)); }
async function calculatePayrollAdjustmentItem(db: SqlDatabase, run: PayrollStatutoryRun) { return invoke(() => application(db).calculatePayrollAdjustmentItem(run)); }
export async function calculatePayrollAdjustmentRun(db: SqlDatabase, actor: WorkContext, run: PayrollStatutoryRun & {
    version: number;
}, key: string) { return invoke(() => application(db).calculatePayrollAdjustmentRun(actor, run, key)); }
export async function payrollAdjustmentSourceFresh(db: SqlDatabase, run: PayrollStatutoryRun) { return invoke(() => application(db).payrollAdjustmentSourceFresh(run)); }
export async function payrollAdjustmentPanel(actor: WorkContext, runId: string) { return withPayrollPurchasedRead(actor, tx => invoke(() => application(tx).payrollAdjustmentPanel(actor, runId))); }
export async function payrollAdjustmentGuards(db: SqlDatabase, key: string, run: PayrollStatutoryRun, input: Awaited<ReturnType<typeof payrollAdjustmentInputs>>) { return invoke(() => application(db).payrollAdjustmentGuards(key, run, input)); }
