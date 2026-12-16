import {withFinancePurchasedCommand,withFinancePurchasedRead} from "@erpx/finance-server/adapters/purchase-boundary";
import { nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst } from './native-finance-read';
import { nativeFinanceOwnerWriteSystem } from './native-finance-owner-write';
import { recognitionRunSchema } from '@erpx/finance-server/domain/due-inputs';
import { billingRevisionSchema } from '@erpx/finance-server/domain/business-billing-revision';
import "server-only";
import { z } from "zod";
import { businessContractSchema, businessBillingSchema, type BusinessContractInput } from "@erpx/finance-server/public/rules/finance-contract-policy";
import { prepareOwnedJournalReversal } from "@erpx/finance-server/public/finance-owned-reversal";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import {assertion} from "@erpx/workflow-server/public/command-assertions";
import {nativeFinanceCommandCommit} from "@erpx/finance-ui/public/native/native-finance-owner-envelope";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import { financeTransaction, financeOwnedTransaction } from "@erpx/finance-server/public/finance-transactions";
import { requireFinanceTool } from "@erpx/finance-server/public/finance-company-tools";
import { requireFinanceMoneyScale } from "@erpx/finance-server/public/finance-money-policy";
import {createInvoice} from '@erpx/finance-server/public/finance';
import {prepareJournal} from '@erpx/finance-server/public/journal-planning';
import type { SqlStatement } from '@erpx/platform-runtime-server/public/runtime/types';
import { BusinessRuleError } from '@erpx/platform-shared-server/index';
import { financeBusinessContractEffects } from '@erpx/workflow-server/public/finance-business-contract-effects';
import { createBusinessContractApplication, type BusinessContractPorts, type BusinessContractRepository } from '@erpx/finance-server/application/business-contracts';
import { businessDecisionSchema, recognitionReversalSchema, type Row, type BillingRevision } from '@erpx/finance-server/domain/business-contracts';
export { businessDecisionSchema, recognitionReversalSchema } from '@erpx/finance-server/domain/business-contracts';
export { businessContractSchema, businessBillingSchema, recognitionRunSchema, billingRevisionSchema };
async function inward<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof ApiError)
            throw new BusinessRuleError(error.status, error.code, error.message);
        throw error;
    }
}
async function exposed<T>(action: () => Promise<T>) {
    try {
        return await action();
    }
    catch (error) {
        if (error instanceof BusinessRuleError)
            throw new ApiError(error.status, error.code, error.message);
        throw error;
    }
}
function bindPorts(read: () => SqlDatabase, base: () => SqlDatabase, owned: SqlDatabase | undefined, prepare: (holdingId: string) => Promise<void>): BusinessContractPorts<SqlStatement> {
    const repository: BusinessContractRepository<SqlStatement> = { async contract(id: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_point', [id, companyId], db);
        }, async configurationChart(chartId: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_chart_point', [chartId, companyId], db);
        }, async secondaryBook(companyId: string, chartId: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_secondary_rule', [companyId, chartId], db);
        }, async configurationAccounts(companyId: string, chartId: string, ids: string[]) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_configuration_accounts',[companyId,chartId,ids.join(',')],db);
        }, async customer(partyId: string, companyId: string, currency: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_customer', [partyId, companyId, currency], db);
        }, async dimensions(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_dimensions', [companyId], db);
        }, async dimensionValue(companyId: string, id: string | number | null, value: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_dimension_value', [companyId, id, value], db);
        }, async taxCode(companyId: string, taxCode: string | undefined, taxCode2: string | undefined, startDate: string, startDate2: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_tax_code', [companyId, taxCode, taxCode2, startDate, startDate2], db);
        }, async billedWindow(root_id: string | number | null, startDate: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_billed_window', [root_id, startDate], db);
        }, guardContractParent(key: string, value: "contract-parent", id: string | number | null, companyId: string, value2: number) {
            const db = read();
            return nativeFinanceGuard('finance_guard_business_contract_active_version',key,value,[id, companyId, value2]);
        }, async prepareContract(id: string, companyId: string, root: string, value: string | number | null, number: string, name: string, chartId: string, partyId: string, startDate: string, endDate: string, edition: number, value2: string, sourceHash: string, userId: string, reason: string, now: number, now2: number) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, companyId, 'prepare_contract', [id, companyId, root, value, number, name, chartId, partyId, startDate, endDate, edition, value2, sourceHash, userId, reason, now, now2]);
        }, async retainedBilledWindow(root_id: string | number | null, startDate: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_billed_window', [root_id, startDate], db);
        }, guardContractVersion(key: string, value: "contract-version", id: string, companyId: string, status: "draft" | "active", expectedVersion: number) {
            const db = read();
            return nativeFinanceGuard('finance_guard_business_contract_status_version', key, value, [id, companyId, status, expectedVersion]);
        }, async supersedeParent(now: number, id: string | number | null) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, 'system', 'supersede_contract', [now, id]);
        }, async decideContract(status: "active" | "rejected" | "cancelled", userId: string, version: number, now: number, id: string) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, 'system', 'decide_contract', [status, userId, version, now, id]);
        }, async postedOwnerCredit(postedCorrectionId: string, companyId: string, userId: string, id: string) { const db = read(); return nativeFinanceReadFirst<Row>('finance_rd_contract_posted_credit', [postedCorrectionId, companyId, userId, id], db); }, async parentBill(parentId: unknown, companyId: string, contractId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_billing_run', [parentId, companyId, contractId], db);
        }, async childBill(parentId: unknown) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_child_bill', [parentId], db);
        }, async recognitionExists(id: string | number | null) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_recognition_exists', [id], db);
        }, async billingExists(root_id: string | number | null, billingKey: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_billing_exists', [root_id, billingKey], db);
        }, guardBillParent(key: string, value: "billing-parent-version", id: string | number | null, companyId: string, version: string | number | null, id2: string | number | null) {
            const db = read();
            return nativeFinanceGuard('finance_guard_business_billing_run_version', key, value, [id, companyId, version, id2]);
        }, guardParentInvoice(key: string, value: "billing-parent-invoice", invoice_id: string | number, companyId: string, original_invoice_version: string | number | null) {
            const db = read();
            return nativeFinanceGuard('finance_guard_contract_invoice_draft_voided',key,value,[
                invoice_id,
                companyId,
                original_invoice_version,
            ]);
        }, async voidParentInvoice(now: number, invoice_id: string | number, companyId: string) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, companyId, 'void_contract_invoice', [now, invoice_id, companyId]);
        }, guardBillingContract(key: string, value: "contract-version", contractId: string, companyId: string, version: number, retainedEdition: boolean) {
            const db = read();
            return nativeFinanceGuard(retainedEdition ? 'finance_guard_business_contract_retained_version' : 'finance_guard_business_contract_active_version',key,value,[contractId, companyId, version]);
        }, async prepareBill(id: string, companyId: string, contractId: string, root_id: string | number | null, version: number, billingKey: string, serviceFrom: string, serviceTo: string, value: string, value2: string, sourceHash: string, value3: string | null, value4: number | null, value5: string | number, now: number, value6: "draft" | null, value7: string | number | null, value8: string | number | null, value9: number, value10: string | null, value11: string | null) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, companyId, 'prepare_bill', [id, companyId, contractId, root_id, version, billingKey, serviceFrom, serviceTo, value, value2, sourceHash, value3, value4, value5, now, value6, value7, value8, value9, value10, value11]);
        }, async billContractId(parentId: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<{
                contract_id: string;
            }>('finance_rd_contract_bill_contract_id', [parentId, companyId], db);
        }, async billSource(billingId: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_bill_source', [billingId, companyId], db);
        }, async postedCorrection(id: string | number | null) { const db = read(); return nativeFinanceReadFirst('finance_rd_contract_posted_correction', [id], db); }, async recognitionInvoice(invoice_id: string | number | null, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_recognition_invoice', [invoice_id, companyId], db);
        }, async openPeriod(periodId: unknown, companyId: string, entryDate: unknown, entryDate2: unknown) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_open_period', [periodId, companyId, entryDate, entryDate2], db);
        }, async recognitionExistsItem(billingRunId: unknown, itemKey: unknown) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_recognition_item_exists', [billingRunId, itemKey], db);
        }, async prepareRecognition(id: string, companyId: string, billingRunId: unknown, itemKey: unknown, date: string, entryDate: unknown, periodId: unknown, value: number, accountId: string, sourceHash: string, userId: string, reason: unknown, now: number, now2: number) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, companyId, 'prepare_recognition', [id, companyId, billingRunId, itemKey, date, entryDate, periodId, value, accountId, sourceHash, userId, reason, now, now2]);
        }, async recognition(id: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_recognition_row', [id, companyId], db);
        }, guardRecognitionDraft(key: string, value: "recognition-version", id: string, companyId: string, expectedVersion: number) {
            const db = read();
            return nativeFinanceGuard('finance_guard_recognition_draft_version',key,value,[id, companyId, expectedVersion]);
        }, async decideRecognition(status: "rejected" | "posted", version: number, userId: string, value: string | null, reason: string, now: number, id: string) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, 'system', 'decide_recognition', [status, version, userId, value, reason, now, id]);
        }, async postedRecognition(id: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_posted_recognition_row', [id, companyId], db);
        }, guardPostedRecognition(key: string, value: "recognition-version", id: string, companyId: string, expectedVersion: number) {
            const db = read();
            return nativeFinanceGuard('finance_guard_recognition_posted_version',key,value,[id, companyId, expectedVersion]);
        }, async reverseRecognition(reversalId: string, reason: string, now: number, id: string) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, 'system', 'reverse_recognition', [reversalId, reason, now, id]);
        }, async zeroBill(id: string, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_zero_bill_row', [id, companyId], db);
        }, async zeroChildBill(id: string) {
            const db = read();
            return nativeFinanceReadFirst('finance_rd_contract_child_bill', [id], db);
        }, async zeroParentBill(parent_run_id: string | number, companyId: string) {
            const db = read();
            return nativeFinanceReadFirst<Row>('finance_rd_contract_parent_bill_row', [parent_run_id, companyId], db);
        }, guardZeroBill(key: string, value: "zero-usage-version", id: string, companyId: string, expectedVersion: number, id2: string) {
            const db = read();
            return nativeFinanceGuard('finance_guard_business_billing_run_draft', key, value, [id, companyId, expectedVersion, id2]);
        }, async decideZeroBill(value: "rejected" | "approved", userId: string, reason: string, id: string) {
            const db = read();
            return await nativeFinanceOwnerWriteSystem(db, 'system', 'approve_no_charge', [value, userId, reason, id]);
        }, async workspaceContracts(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_contracts', [companyId], db);
        }, async workspaceBills(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_bills', [companyId], db);
        }, async workspaceRecognitions(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_recognitions', [companyId], db);
        }, async workspaceAccounts(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_accounts', [companyId], db);
        }, async workspaceCustomers(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_customers', [companyId], db);
        }, async workspaceCharts(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_charts', [companyId], db);
        }, async workspacePeriods(companyId: string) {
            const db = read();
            return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_periods', [companyId], db);
        }, async workspaceCorrections(companyId: string) { const db = read(); return nativeFinanceReadAll<Row>('finance_rd_contract_workspace_corrections', [companyId], db); }, contractDecisionEvidence(value: string, key: string, id: string, op: string, userId: string, assignmentId: string, expectedVersion: number, value2: string, now: number) { return financeBusinessContractEffects(read()).contractDecisionEvidence(value, key, id, op, userId, assignmentId, expectedVersion, value2, now); }, recognitionDecisionEvidence(value: string, key: string, id: string, op: string, userId: string, assignmentId: string, expectedVersion: number, value2: string, now: number) { return financeBusinessContractEffects(read()).recognitionDecisionEvidence(value, key, id, op, userId, assignmentId, expectedVersion, value2, now); } };
    return { repository, prepare, clock: { now: () => Date.now() }, identifiers: { next: () => crypto.randomUUID() }, hash: sha256, requirePermission: (actor, permission) => {
            try {
                return requirePermission(actor, permission);
            }
            catch (error) {
                if (error instanceof ApiError)
                    throw new BusinessRuleError(error.status, error.code, error.message);
                throw error;
            }
        }, requireMoneyScale: (...args) => inward(() => requireFinanceMoneyScale(read(), ...args)), requireTool: (...args) => inward(() => requireFinanceTool(read(), ...args)), transaction: work => inward(() => owned ? work(bindPorts(() => owned,base,owned,async () => {})) : financeTransaction(base(), db => work(bindPorts(() => db, base, db, async (holdingId) => { await holdingResources(holdingId); })))), ownedTransaction: (available, work) => inward(() => financeOwnedTransaction(base(), available ? owned : undefined, db => work(bindPorts(() => db, base, db, async (holdingId) => { await holdingResources(holdingId); })))), createInvoice: (actor, input, key) => inward(async () => await createInvoice(actor, input, key, undefined, read()) as {
            id: string;
            version: number;
        }), prepareJournal: (...args) => inward(() => prepareJournal(read(), ...args)), prepareReversal: (...args) => inward(() => prepareOwnedJournalReversal(read(), ...args)), commands: { replay: (...args) => inward(() => replayCommand(read(), ...args)), commit: (...args) => inward(() => nativeFinanceCommandCommit(read(), ...args)) } };
}
function application(owned?: SqlDatabase,readDatabase?:SqlDatabase) {
    let db: SqlDatabase | undefined=readDatabase;
    const read = () => {
        if (!db)
            throw Error('BUSINESS_CONTRACT_CONTEXT_REQUIRED');
        return db;
    };
    const ports = bindPorts(()=>owned??read(),read,owned,async holdingId=>{db=readDatabase??(await holdingResources(holdingId)).write;});
    return createBusinessContractApplication<SqlStatement>(ports);
}
export function prepareBusinessContract(actor: WorkContext, raw: z.input<typeof businessContractSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.business-contract.prepare",purpose:"new-work"},tx=>exposed(()=>application(tx).prepareBusinessContract(actor,raw,key))); }
export function decideBusinessContract(actor: WorkContext, id: string, raw: z.input<typeof businessDecisionSchema>, action: "approve" | "reject" | "cancel", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.business-contract.${action}`,purpose:"settle-existing"},tx=>exposed(()=>application(tx).decideBusinessContract(actor,id,raw,action,key))); }
/** Supplied owned transactions compose with the caller's purchase/final-effect boundary (due drafts or posted corrections). */
export function prepareBusinessBilling(actor: WorkContext, contractId: string, raw: z.input<typeof businessBillingSchema>, key: string, ownedTransaction?: SqlDatabase, revision?: BillingRevision, postedCorrectionId?: string) { if(ownedTransaction)return exposed(()=>application(ownedTransaction).prepareBusinessBilling(actor,contractId,raw,key,true,revision,postedCorrectionId));return withFinancePurchasedCommand(actor,{key,operation:revision?"finance.business-billing.revise":"finance.business-billing.prepare",purpose:"settle-existing"},tx=>exposed(()=>application(tx).prepareBusinessBilling(actor,contractId,raw,key,Boolean(tx),revision,postedCorrectionId)),ownedTransaction); }
export function prepareBusinessBillingRevision(actor: WorkContext, parentId: string, raw: z.input<typeof billingRevisionSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.business-billing.revise",purpose:"settle-existing"},tx=>exposed(()=>application(tx).prepareBusinessBillingRevision(actor,parentId,raw,key))); }
export function prepareRecognitionRun(actor: WorkContext, raw: z.input<typeof recognitionRunSchema>, key: string, ownedTransaction?: SqlDatabase) { if(ownedTransaction)return exposed(()=>application(ownedTransaction).prepareRecognitionRun(actor,raw,key,true));return withFinancePurchasedCommand(actor,{key,operation:"finance.recognition.prepare",purpose:"settle-existing"},tx=>exposed(()=>application(tx).prepareRecognitionRun(actor,raw,key,Boolean(tx))),ownedTransaction); }
export function decideRecognitionRun(actor: WorkContext, id: string, raw: z.input<typeof businessDecisionSchema>, action: "post" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.recognition.${action}`,purpose:"settle-existing"},tx=>exposed(()=>application(tx).decideRecognitionRun(actor,id,raw,action,key))); }
export function reverseRecognitionRun(actor: WorkContext, id: string, raw: z.input<typeof recognitionReversalSchema>, key: string) { return withFinancePurchasedCommand(actor,{key,operation:"finance.recognition.reverse",purpose:"settle-existing"},tx=>exposed(()=>application(tx).reverseRecognitionRun(actor,id,raw,key))); }
export function decideNoChargeBilling(actor: WorkContext, id: string, raw: z.input<typeof businessDecisionSchema>, action: "approve" | "reject", key: string) { return withFinancePurchasedCommand(actor,{key,operation:`finance.business-zero.${action}`,purpose:"settle-existing"},tx=>exposed(()=>application(tx).decideNoChargeBilling(actor,id,raw,action,key))); }
export function businessContractWorkspace(actor: WorkContext) { return withFinancePurchasedRead(actor,db=>exposed(()=>application(undefined,db).businessContractWorkspace(actor))); }
export function businessContractConfiguration(db: SqlDatabase, actor: WorkContext, input: BusinessContractInput) { return exposed(() => createBusinessContractApplication<SqlStatement>(bindPorts(() => db, () => db, db, async () => { })).businessContractConfiguration(actor, input)); }
